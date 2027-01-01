//! A private server with one account, one computer and one client.
use super::storage::TestStore;
use super::*;
use crate::{
    auth::McpToolAccess,
    local_credentials::{self, LOGIN_FIXTURE_LOCK},
    mcp_relay::McpAccess,
    signing::LocalEd25519Signer,
};
use axum::http::{header, HeaderMap, HeaderValue};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use tokio::{net::TcpListener, task::JoinHandle};
use url::Url;

pub(super) const REDIRECT: &str = "https://chatgpt.com/connector_platform_oauth_redirect";
pub(super) const PASSWORD: &str = "correct horse battery staple";
pub(super) const LOGIN: &str = "owner@example.test";
pub(super) const VERIFIER: &str = "a-code-verifier-that-is-long-enough-for-pkce-0123";

pub(super) struct Fixture<S: TestStore> {
    pub(super) store: S,
    pub(super) server: ExternalOAuth,
    pub(super) account: Uuid,
    pub(super) client_id: String,
    pub(super) secret: String,
    pub(super) base: String,
    pub(super) http: reqwest::Client,
    task: JoinHandle<()>,
}
impl<S: TestStore> Drop for Fixture<S> {
    fn drop(&mut self) {
        self.task.abort();
    }
}

pub(super) fn settings() -> ExternalSettings {
    ExternalSettings {
        providers: OAuthProviderRegistry::new(vec![]),
        google: false,
        github: false,
    }
}

pub(super) fn hidden(page: &str, name: &str) -> String {
    let marker = format!("name=\"{name}\" value=\"");
    let start = page.find(&marker).unwrap() + marker.len();
    let end = start + page[start..].find('"').unwrap();
    page[start..end].to_owned()
}

pub(super) fn query(location: &str) -> HashMap<String, String> {
    Url::parse(location)
        .unwrap()
        .query_pairs()
        .into_owned()
        .collect()
}

impl<S: TestStore> Fixture<S> {
    pub(super) async fn new(store: S, enabled: bool) -> Self {
        Self::mounted(store, enabled.then(settings)).await
    }

    pub(super) async fn mounted(store: S, external: Option<ExternalSettings>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let base = format!("http://{address}");
        let tokens = TokenService::new(
            Arc::new(
                LocalEd25519Signer::from_seed_b64url(
                    "fixture".into(),
                    &URL_SAFE_NO_PAD.encode([9; 32]),
                )
                .unwrap(),
            ),
            base.clone(),
            "alera-cloud".into(),
        );
        let account = {
            let _lock = LOGIN_FIXTURE_LOCK.lock().await;
            local_credentials::add(&store, LOGIN, PASSWORD.into())
                .await
                .unwrap()
        };
        store.device(account, "pc", McpAccess::Full).await;
        let (client_id, secret) = add_client(&store, "ChatGPT", &[REDIRECT.to_owned()])
            .await
            .unwrap();
        let app = store.app(
            tokens.clone(),
            Url::parse(&format!("ws://{address}/v1/relay")).unwrap(),
            external,
        );
        let task = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        Self {
            server: ExternalOAuth::new(
                Arc::new(store.clone()),
                tokens.clone(),
                settings(),
                crate::mcp_relay::McpRelay::new(tokens),
            ),
            store,
            account,
            client_id,
            secret,
            base,
            http: reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .unwrap(),
            task,
        }
    }

    pub(super) fn authorize_url(&self, changes: &[(&str, Option<&str>)]) -> String {
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(VERIFIER));
        let resource = format!("{}/mcp", self.base);
        let mut values = vec![
            ("response_type", "code"),
            ("client_id", self.client_id.as_str()),
            ("redirect_uri", REDIRECT),
            ("scope", "alera.read alera.write"),
            ("state", "client-state"),
            ("code_challenge", challenge.as_str()),
            ("code_challenge_method", "S256"),
            ("resource", resource.as_str()),
        ];
        for (name, value) in changes {
            values.retain(|(key, _)| key != name);
            if let Some(value) = value {
                values.push((*name, *value));
            }
        }
        let mut url = Url::parse(&format!("{}/oauth/authorize", self.base)).unwrap();
        url.query_pairs_mut().extend_pairs(values);
        url.into()
    }

    pub(super) async fn form(
        &self,
        cookie: &str,
        origin: Option<&str>,
        values: &[(&str, &str)],
    ) -> reqwest::Response {
        let mut request = self
            .http
            .post(format!("{}/oauth/consent", self.base))
            .header(header::COOKIE, cookie)
            .form(values);
        if let Some(origin) = origin {
            request = request.header(header::ORIGIN, origin);
        }
        request.send().await.unwrap()
    }

    /// The cookie and the fields of the sign-in page.
    pub(super) async fn start_request(&self) -> (String, String, String) {
        self.start_request_with(&[]).await
    }

    pub(super) async fn start_request_with(
        &self,
        changes: &[(&str, Option<&str>)],
    ) -> (String, String, String) {
        let url = self.authorize_url(changes);
        let response = self.http.get(url).send().await.unwrap();
        assert_eq!(response.status(), 200);
        let headers = response.headers().clone();
        assert_eq!(headers[header::X_FRAME_OPTIONS], "DENY");
        assert!(headers[header::CONTENT_SECURITY_POLICY]
            .to_str()
            .unwrap()
            .contains("frame-ancestors 'none'"));
        let cookie = headers[header::SET_COOKIE].to_str().unwrap();
        assert!(cookie.contains("HttpOnly") && cookie.contains("SameSite=Lax"));
        let cookie = cookie.split(';').next().unwrap().to_owned();
        let page = response.text().await.unwrap();
        (cookie, hidden(&page, "request"), hidden(&page, "csrf"))
    }

    pub(super) async fn code(&self, access: &str) -> String {
        let _lock = LOGIN_FIXTURE_LOCK.lock().await;
        let (cookie, ticket, csrf) = self.start_request().await;
        let response = self
            .form(
                &cookie,
                Some(&self.base),
                &[
                    ("request", &ticket),
                    ("csrf", &csrf),
                    ("action", "login"),
                    ("login", LOGIN),
                    ("password", PASSWORD),
                ],
            )
            .await;
        assert_eq!(response.status(), 200);
        let page = response.text().await.unwrap();
        let csrf = hidden(&page, "csrf");
        let response = self
            .form(
                &cookie,
                Some(&self.base),
                &[
                    ("request", &ticket),
                    ("csrf", &csrf),
                    ("action", "approve"),
                    ("runtime", "pc"),
                    ("access", access),
                ],
            )
            .await;
        assert_eq!(response.status(), 303);
        let answer = query(response.headers()[header::LOCATION].to_str().unwrap());
        assert_eq!(answer["state"], "client-state");
        assert_eq!(answer["iss"], self.base);
        answer["code"].clone()
    }

    pub(super) async fn token(&self, values: &[(&str, &str)]) -> (u16, serde_json::Value) {
        let mut form = vec![
            ("client_id", self.client_id.as_str()),
            ("client_secret", self.secret.as_str()),
        ];
        form.extend_from_slice(values);
        let response = self
            .http
            .post(format!("{}/oauth/token", self.base))
            .form(&form)
            .send()
            .await
            .unwrap();
        (response.status().as_u16(), response.json().await.unwrap())
    }

    pub(super) async fn redeem(&self, code: &str, verifier: &str) -> (u16, serde_json::Value) {
        self.token(&[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", REDIRECT),
            ("code_verifier", verifier),
        ])
        .await
    }

    pub(super) async fn refresh(&self, token: &str) -> (u16, serde_json::Value) {
        self.token(&[("grant_type", "refresh_token"), ("refresh_token", token)])
            .await
    }

    pub(super) async fn grant(&self, access: &str) -> (String, String) {
        let code = self.code(access).await;
        let (status, body) = self.redeem(&code, VERIFIER).await;
        assert_eq!(status, 200, "{body}");
        (
            body["access_token"].as_str().unwrap().to_owned(),
            body["refresh_token"].as_str().unwrap().to_owned(),
        )
    }

    pub(super) async fn call(&self, token: &str, access: McpToolAccess) -> Result<bool, Denied> {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::AUTHORIZATION,
            HeaderValue::from_str(&format!("Bearer {token}")).unwrap(),
        );
        self.server
            .authorize_call(&headers, access)
            .await
            .map(|call| call.can_write)
    }
}
