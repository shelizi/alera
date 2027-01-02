use super::*;
use crate::{
    api_models::ProviderKind, oauth::ProviderIdentity, signing::LocalEd25519Signer,
    test_support::FakeOAuthProvider,
};
use axum::http::header;
use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::time::Duration;
use tokio::{
    net::TcpListener,
    task::JoinHandle,
    time::{sleep, timeout, Instant},
};
use tokio_tungstenite::{
    connect_async,
    tungstenite::{client::IntoClientRequest, Error, Message},
};
#[path = "private_account_admin_scenarios.rs"]
#[allow(clippy::duplicate_mod)] // Shared by both storage engines.
mod account_admin_scenarios;
#[path = "private_bots_configuration_scenarios.rs"]
#[allow(clippy::duplicate_mod)] // Shared by both storage engines.
mod bots;
#[path = "private_device_scenarios.rs"]
#[allow(clippy::duplicate_mod)] // Shared by both storage engines.
mod devices;
#[path = "private_peer_scenarios.rs"]
#[allow(clippy::duplicate_mod)] // Shared by both storage engines.
mod peers;
type Auth = SqliteAuth;
#[path = "private_relay_fault_fixture.rs"]
mod fault_fixture;

struct Fixture {
    _dir: tempfile::TempDir,
    store: SqliteStore,
    tokens: TokenService,
    oauth: OAuthProviderRegistry,
    account: Uuid,
    base: String,
    client: reqwest::Client,
    server: JoinHandle<()>,
    fault: Option<fault_fixture::FaultProxy>,
    monitor: RelayMonitor,
}
impl Drop for Fixture {
    fn drop(&mut self) {
        self.server.abort();
    }
}
impl Fixture {
    async fn start() -> Self {
        Self::start_with_limits(PrivateAdmission::new(), 64).await
    }
    async fn start_with_limits(admission: PrivateAdmission, socket_limit: usize) -> Self {
        Self::start_with_transport(admission, socket_limit, false).await
    }
    async fn start_with_transport(
        admission: PrivateAdmission,
        socket_limit: usize,
        interruptible: bool,
    ) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = SqliteStore::open(&dir.path().join("private.sqlite"))
            .await
            .unwrap();
        let account = Uuid::new_v4();
        store
            .create_account(account, "owner@example.test")
            .await
            .unwrap();
        store
            .link_identity(account, "google", "owner-subject")
            .await
            .unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let upstream = listener.local_addr().unwrap();
        let fault = if interruptible {
            Some(fault_fixture::FaultProxy::start(upstream).await)
        } else {
            None
        };
        let address = fault.as_ref().map_or(upstream, |proxy| proxy.address);
        let tokens = TokenService::new(
            Arc::new(
                LocalEd25519Signer::from_seed_b64url(
                    "fixture".into(),
                    &URL_SAFE_NO_PAD.encode([9; 32]),
                )
                .unwrap(),
            ),
            format!("http://{address}"),
            "alera-cloud".into(),
        );
        let oauth = OAuthProviderRegistry::new(vec![Arc::new(FakeOAuthProvider::new(
            ProviderKind::Google,
            ProviderIdentity {
                provider: ProviderKind::Google,
                provider_user_id: "owner-subject".into(),
                email: "owner@example.test".into(),
                email_verified: true,
            },
        ))]);
        let monitor = RelayMonitor::new(socket_limit);
        let app = router_with_limits(
            store.clone(),
            tokens.clone(),
            oauth.clone(),
            Url::parse(&format!("ws://{address}/v1/relay")).unwrap(),
            admission,
            monitor.clone(),
            None,
        )
        .unwrap();
        let server = tokio::spawn(async move {
            let listener = crate::private_listener::BoundedListener::new(
                listener,
                crate::private_listener::TCP_LIMIT,
            );
            axum::serve(
                listener,
                app.into_make_service_with_connect_info::<crate::private_listener::PrivatePeer>(),
            )
            .await
            .unwrap();
        });
        Self {
            _dir: dir,
            store,
            tokens,
            oauth,
            account,
            base: format!("http://{address}"),
            client: reqwest::Client::new(),
            server,
            fault,
            monitor,
        }
    }
    fn post(&self, path: &str, body: Value, token: Option<&str>) -> reqwest::RequestBuilder {
        let request = self.client.post(format!("{}{path}", self.base)).json(&body);
        match token {
            Some(t) => request.bearer_auth(t),
            None => request,
        }
    }
    async fn login(&self, id: &str, kind: &str) -> Value {
        let verifier = "a".repeat(43);
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        let response = self
            .post(
                "/v1/auth/transactions",
                json!({"provider":"google","redirectUri":"http://127.0.0.1:43121/callback/google",
            "codeChallenge":challenge,"clientId":id,"clientKind":kind,"deviceName":id}),
                None,
            )
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 200);
        assert_eq!(response.headers()["cache-control"], "no-store");
        let transaction: Value = response.json().await.unwrap();
        let exchange = json!({"transactionId":transaction["transactionId"],"state":transaction["state"],"code":"fixture-authorization-code","codeVerifier":verifier});
        let response = self
            .post("/v1/auth/exchange", exchange.clone(), None)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 200);
        let tokens: Value = response.json().await.unwrap();
        assert_eq!(tokens["tokenType"], "Bearer");
        assert_eq!(tokens["account"]["id"], self.account.to_string());
        assert_eq!(tokens["client"]["id"], id);
        assert_eq!(tokens["client"]["kind"], kind);
        assert_eq!(
            self.post("/v1/auth/exchange", exchange, None)
                .send()
                .await
                .unwrap()
                .status(),
            400
        );
        tokens
    }
    async fn key(&self, t: &str, key: [u8; 32], version: i32) -> reqwest::Response {
        self.post(
            "/v1/relay/identity",
            json!({"publicKey":URL_SAFE_NO_PAD.encode(key),"keyVersion":version}),
            Some(t),
        )
        .send()
        .await
        .unwrap()
    }
    async fn grant(&self, t: &str, runtime: &str) -> reqwest::Response {
        self.post("/v1/relay/grants", json!({"runtimeId":runtime}), Some(t))
            .send()
            .await
            .unwrap()
    }
    async fn discover(&self, t: &str) -> Value {
        self.client
            .get(format!("{}/v1/mobile/runtimes", self.base))
            .bearer_auth(t)
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .json()
            .await
            .unwrap()
    }
}
fn access(tokens: &Value) -> &str {
    tokens["accessToken"].as_str().unwrap()
}
fn refresh_token(tokens: &Value) -> &str {
    tokens["refreshToken"].as_str().unwrap()
}

// No fixture endpoint is installed in a production router. Approval is
// performed directly against the temporary SQLite store by this test.
#[tokio::test]
#[ignore = "run tool/testing/private_relay_integration.mjs"]
async fn private_cloud_server_interop_fixture() {
    use std::path::{Path, PathBuf};
    fn write_marker(dir: &Path, name: &str, value: &Value) {
        let temp = dir.join(format!("{name}.tmp"));
        std::fs::write(&temp, serde_json::to_vec(value).unwrap()).unwrap();
        std::fs::rename(temp, dir.join(name)).unwrap();
    }
    async fn wait_marker(dir: &Path, name: &str, seconds: u64) {
        timeout(Duration::from_secs(seconds), async {
            while !dir.join(name).is_file() {
                sleep(Duration::from_millis(100)).await;
            }
        })
        .await
        .expect("interop fixture marker deadline");
    }
    let dir = PathBuf::from(
        std::env::var_os("ALERA_PRIVATE_RELAY_FIXTURE_DIR").expect("fixture directory"),
    );
    let runtime_id =
        Uuid::parse_str(&std::env::var("ALERA_PRIVATE_RELAY_FIXTURE_RUNTIME_ID").unwrap())
            .unwrap()
            .to_string();
    let f = Fixture::start_with_transport(PrivateAdmission::new(), 64, true).await;
    write_marker(
        &dir,
        "cloud.json",
        &json!({"origin":f.base,"accountId":f.account,"runtimeId":runtime_id}),
    );
    wait_marker(&dir, "runtime-pending.json", 60).await;
    let enabled:bool=sqlx::query_scalar("SELECT relay_enabled FROM relay_devices WHERE account_id=? AND kind='runtime' AND id=? AND public_key IS NOT NULL")
        .bind(f.account.to_string()).bind(&runtime_id).fetch_one(f.store.pool()).await.unwrap();
    assert!(enabled, "the first desktop of an account needs nobody");
    write_marker(&dir, "runtime-approved.json", &json!({}));
    // The desktop approves the phone through the public API.
    wait_marker(&dir, "mobile-approved.json", 65).await;
    let enabled:bool=sqlx::query_scalar("SELECT relay_enabled FROM relay_devices WHERE account_id=? AND kind='mobile' AND id='cloud-phone' AND public_key IS NOT NULL")
        .bind(f.account.to_string()).fetch_one(f.store.pool()).await.unwrap();
    assert!(enabled);
    wait_marker(&dir, "mobile-drop-request.json", 215).await;
    let fault = f.fault.as_ref().unwrap();
    fault.set_available(false);
    // Actual TCP loss on both clients; no lifecycle events, replacement
    // grants or manual reconnect are injected by the test harness.
    sleep(Duration::from_secs(3)).await;
    fault.set_available(true);
    write_marker(&dir, "network-restored.json", &json!({}));
    wait_marker(&dir, "host-done.json", 65).await;
    let totals = f.monitor.observe().unwrap().transport.unwrap().totals;
    assert!(totals.admitted_runtimes >= 2);
    assert!(totals.admitted_mobiles >= 4);
    let renewal_seconds = std::env::var("ALERA_PRIVATE_RELAY_RENEWAL_SECONDS")
        .unwrap_or_default()
        .parse::<u64>()
        .unwrap_or(0);
    if renewal_seconds >= 121 {
        assert!(totals.renewal_acknowledged >= 2);
        assert_eq!(totals.renewal_failed, 0);
    }
    println!("PRIVATE_RELAY_CLOUD_TRANSPORT_OK: {} runtime admissions, {} mobile admissions, {} renewed leases",
        totals.admitted_runtimes, totals.admitted_mobiles, totals.renewal_acknowledged);
    let revisions:Vec<(i64,String)>=sqlx::query_as(
        "SELECT revision,document FROM configuration_revisions WHERE account_id=? ORDER BY revision"
    ).bind(f.account.to_string()).fetch_all(f.store.pool()).await.unwrap();
    assert_eq!(
        revisions.iter().map(|(n, _)| *n).collect::<Vec<_>>(),
        vec![1, 2, 3]
    );
    let head: Value = serde_json::from_str(&revisions[2].1).unwrap();
    assert_eq!(head["desktop"]["settings"]["terminal"]["fontSize"], 20);
    assert_eq!(head["mobile"]["dictation"]["language"], "ja");
    assert!(head["shared"].as_object().unwrap().is_empty());
    assert!(head["mobile"]["dictation"].get("localModelId").is_none());
    assert!(head["mobile"]["dictation"]
        .get("remoteAudioConsentVersion")
        .is_none());
    println!("PRIVATE_PREFERENCES_CLOUD_OK: three persisted revisions, no excluded fields");
    let forbidden: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM relay_devices WHERE mcp_access != 'off'")
            .fetch_one(f.store.pool())
            .await
            .unwrap();
    assert_eq!(forbidden, 0);
    println!("PRIVATE_CLOUD_OK: real SQLite authority, both explicit approvals, MCP remains off");
}
async fn ws(
    grant: &Value,
) -> Result<
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>,
    Error,
> {
    let mut request = grant["relayUrl"]
        .as_str()
        .unwrap()
        .into_client_request()
        .unwrap();
    request.headers_mut().insert(
        "authorization",
        format!("Bearer {}", grant["grant"].as_str().unwrap())
            .parse()
            .unwrap(),
    );
    connect_async(request).await.map(|(ws, _)| ws)
}
fn frame(client: &str, payload: &[u8]) -> Vec<u8> {
    let mut bytes = (client.len() as u16).to_be_bytes().to_vec();
    bytes.extend_from_slice(client.as_bytes());
    bytes.extend_from_slice(payload);
    bytes
}

#[tokio::test]
async fn private_api_trusted_proxy_limits_real_sources_over_tcp() {
    let f = Fixture::start_with_limits(PrivateAdmission::new().trust_local_proxy(true), 64).await;
    let send = |source: Option<&str>, attempt: usize| {
        let request = f
            .client
            .post(format!("{}/v1/auth/transactions", f.base))
            .header("content-type", "application/json")
            .header("x-forwarded-for", format!("203.0.113.{attempt}"))
            .body("{");
        let request = if let Some(source) = source {
            request.header("x-alera-client-ip", source)
        } else {
            request
        };
        async move { request.send().await.unwrap() }
    };
    let missing = send(None, 1).await;
    assert_eq!(missing.status(), 400);
    assert_eq!(
        missing.json::<Value>().await.unwrap()["error"]["code"],
        "invalid_proxy_source"
    );
    let malformed = send(Some("192.0.2.1, 192.0.2.2"), 1).await;
    assert_eq!(malformed.status(), 400);
    for n in 0..8 {
        assert_eq!(send(Some("192.0.2.1"), n).await.status(), 400);
    }
    let limited = send(Some("192.0.2.1"), 9).await;
    assert_eq!(limited.status(), 429);
    assert_eq!(
        limited.json::<Value>().await.unwrap()["error"]["code"],
        "private_source_limited"
    );
    assert_eq!(send(Some("192.0.2.2"), 10).await.status(), 400);
    assert_eq!(
        f.client
            .get(format!("{}/health", f.base))
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
}

#[tokio::test]
async fn private_api_rate_limits_before_parse_and_ignores_spoofed_forwarding_headers() {
    use crate::private_admission::Lane;
    let f = Fixture::start_with_limits(PrivateAdmission::fixture(Lane::Start, 2, 1, 2), 64).await;
    for n in 0..2 {
        let r = f
            .client
            .post(format!("{}/v1/auth/transactions?attempt={n}", f.base))
            .header("x-forwarded-for", format!("192.0.2.{n}"))
            .header("content-type", "application/json")
            .body("{")
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 400);
    }
    let r = f
        .client
        .post(format!("{}/v1/auth/transactions?attempt=3", f.base))
        .header("x-forwarded-for", "198.51.100.1")
        .header("content-type", "application/json")
        .body("{")
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 429);
    assert_eq!(r.headers()["cache-control"], "no-store");
    assert!(
        r.headers()["retry-after"]
            .to_str()
            .unwrap()
            .parse::<u64>()
            .unwrap()
            > 0
    );
    assert_eq!(
        r.json::<Value>().await.unwrap()["error"]["code"],
        "private_rate_limited"
    );
    let refresh = f
        .post("/v1/auth/refresh", json!({"refreshToken":"invalid"}), None)
        .send()
        .await
        .unwrap();
    assert_eq!(refresh.status(), 401);
    let revoke = f
        .post(
            "/v1/auth/revoke",
            json!({"refreshToken":format!("art_{}", URL_SAFE_NO_PAD.encode([7;32]))}),
            None,
        )
        .send()
        .await
        .unwrap();
    assert_eq!(revoke.status(), 204);
    assert_eq!(f.grant("invalid", "runtime").await.status(), 401);
}

#[tokio::test]
async fn private_api_handshake_rate_is_shared_across_runtime_paths() {
    use crate::private_admission::Lane;
    let f =
        Fixture::start_with_limits(PrivateAdmission::fixture(Lane::Handshake, 2, 1, 2), 64).await;
    for (id, expected) in [("one", 401), ("two", 401), ("three", 429)] {
        let mut request = format!("{}/v1/relay/{id}", f.base.replace("http://", "ws://"))
            .into_client_request()
            .unwrap();
        request
            .headers_mut()
            .insert(header::AUTHORIZATION, "Bearer invalid".parse().unwrap());
        request.headers_mut().insert(
            "x-forwarded-for",
            format!("192.0.2.{}", if id == "one" { 1 } else { 2 })
                .parse()
                .unwrap(),
        );
        match connect_async(request).await {
            Err(Error::Http(response)) => assert_eq!(response.status().as_u16(), expected),
            _ => panic!("unexpected upgrade"),
        }
    }
    assert_eq!(
        f.client
            .get(format!("{}/health", f.base))
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
}

#[tokio::test]
async fn private_api_socket_capacity_is_held_until_disconnect_without_consuming_rejected_grant() {
    let f = Fixture::start_with_limits(PrivateAdmission::new(), 1).await;
    let tokens = f.login("runtime", "runtime").await;
    assert_eq!(f.key(access(&tokens), [2; 32], 1).await.status(), 200);
    f.store
        .set_policy(f.account, Role::Runtime, "runtime", true, McpAccess::Off)
        .await
        .unwrap();
    let first: Value = f
        .grant(access(&tokens), "runtime")
        .await
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let mut socket = ws(&first).await.unwrap();
    let replacement: Value = f
        .grant(access(&tokens), "runtime")
        .await
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    match ws(&replacement).await {
        Err(Error::Http(response)) => {
            assert_eq!(response.status(), 503);
            assert_eq!(response.headers()["retry-after"], "1");
        }
        _ => panic!("second socket was admitted over the cap"),
    }
    let jti = f
        .tokens
        .verify_relay_peer(replacement["grant"].as_str().unwrap())
        .unwrap()
        .claims()
        .jti
        .clone();
    let consumed: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM relay_used_grants WHERE jti=?)")
            .bind(jti)
            .fetch_one(f.store.pool())
            .await
            .unwrap();
    assert!(!consumed);
    let _ = socket.close(None).await;
    drop(socket);
    let mut new = timeout(Duration::from_secs(5), async {
        loop {
            match ws(&replacement).await {
                Ok(socket) => break socket,
                Err(Error::Http(response)) if response.status() == 503 => {
                    sleep(Duration::from_millis(25)).await
                }
                _ => panic!("rejected lease could not be reused"),
            }
        }
    })
    .await
    .unwrap();
    let _ = new.close(None).await;
}

#[test]
fn private_api_relay_url_is_operator_bound_and_safe() {
    for url in [
        "https://example.test/v1/relay",
        "ws://example.test/v1/relay",
        "wss://user@example.test/v1/relay",
        "wss://example.test/v1/relay?token=x",
        "wss://example.test/other",
        "wss://example.test/v1/relay#x",
    ] {
        assert!(
            validate_relay_base(&Url::parse(url).unwrap()).is_err(),
            "{url}"
        );
    }
    let base = Url::parse("wss://relay.example.test/v1/relay/").unwrap();
    assert!(validate_relay_base(&base).is_ok());
    assert_eq!(
        relay_url(&base, "runtime_1").unwrap(),
        "wss://relay.example.test/v1/relay/runtime_1"
    );
    for id in [
        "",
        "..",
        ".",
        "../../admin",
        "runtime?x=1",
        "~mcp",
        "runtime%2fother",
        "with space",
    ] {
        assert!(relay_url(&base, id).is_err(), "{id}");
    }
}

#[tokio::test]
async fn private_api_auth_registration_account_and_key_reapproval() {
    let f = Fixture::start().await;
    let health: Value = f
        .client
        .get(format!("{}/health", f.base))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(health["storage"], "sqlite");
    let jwks: Value = f
        .client
        .get(format!("{}/.well-known/jwks.json", f.base))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(jwks["keys"][0]["kid"], "fixture");
    assert_eq!(f.grant("invalid", "runtime").await.status(), 401);
    let rt = f.login("runtime", "runtime").await;
    let t = access(&rt);
    let computer = devices::private(2);
    let public = devices::public(&computer);
    let response = f.key(t, public, 1).await;
    assert_eq!(response.status(), 200);
    let identity: Value = response.json().await.unwrap();
    assert_eq!(identity["clientId"], "runtime");
    assert_eq!(identity["publicKey"], URL_SAFE_NO_PAD.encode(public));
    assert_eq!(f.grant(t, "runtime").await.status(), 200);
    f.store
        .set_policy(f.account, Role::Runtime, "runtime", true, McpAccess::Read)
        .await
        .unwrap();
    assert_eq!(f.key(t, [3; 32], 1).await.status(), 409);
    assert_eq!(f.key(t, public, 1).await.status(), 200);
    assert_eq!(f.grant(t, "runtime").await.status(), 403);
    let proof = f
        .relay_proof((t, "runtime", &computer), "runtime", "runtime")
        .await;
    let (status, grant) = f.grant_with(t, "runtime", &proof).await;
    assert_eq!(status, 200);
    assert_eq!(grant["clientKind"], "runtime");
    assert_eq!(grant["clientKeyVersion"], 1);
    assert!(grant.get("runtimePublicKey").is_none());
    assert!(grant["relayUrl"]
        .as_str()
        .unwrap()
        .starts_with("ws://127.0.0.1:"));
    assert_eq!(f.grant(t, "another-runtime").await.status(), 403);
    assert_eq!(f.grant(t, "../runtime").await.status(), 400);
    let account: Value = f
        .client
        .get(format!("{}/v1/account", f.base))
        .bearer_auth(t)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(account["id"], f.account.to_string());
    assert_eq!(account["runtimes"][0]["id"], "runtime");
    assert_eq!(account["quota"]["dailyLimit"], 0);
    assert_eq!(f.key(t, [3; 32], 2).await.status(), 200);
    assert_eq!(f.grant(t, "runtime").await.status(), 404);
    f.store
        .set_policy(f.account, Role::Runtime, "runtime", true, McpAccess::Off)
        .await
        .unwrap();
    let grant: Value = f
        .grant(t, "runtime")
        .await
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(grant["clientPublicKey"], URL_SAFE_NO_PAD.encode([3; 32]));
    let replacement: Value = f
        .post(
            "/v1/auth/refresh",
            json!({"refreshToken":refresh_token(&rt)}),
            None,
        )
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_ne!(refresh_token(&rt), refresh_token(&replacement));
    let replay = f
        .post(
            "/v1/auth/refresh",
            json!({"refreshToken":refresh_token(&rt)}),
            None,
        )
        .send()
        .await
        .unwrap();
    assert_eq!(replay.status(), 401);
    let body: Value = replay.json().await.unwrap();
    assert_eq!(body["error"]["code"], "refresh_token_reuse");
    assert_eq!(f.grant(access(&replacement), "runtime").await.status(), 401);
    assert!(ws(&grant).await.is_err());
}

#[tokio::test]
async fn private_api_live_discovery_and_session_bound_websocket_revocation() {
    let f = Fixture::start().await;
    let runtime = f.login("runtime", "runtime").await;
    let mobile = f.login("mobile", "mobile").await;
    assert_eq!(f.key(access(&runtime), [2; 32], 1).await.status(), 200);
    assert_eq!(f.key(access(&mobile), [3; 32], 1).await.status(), 200);
    f.store
        .set_policy(f.account, Role::Runtime, "runtime", true, McpAccess::Off)
        .await
        .unwrap();
    f.store
        .set_policy(f.account, Role::Mobile, "mobile", true, McpAccess::Off)
        .await
        .unwrap();
    assert_eq!(f.discover(access(&mobile)).await["runtimes"], json!([]));
    // A different account cannot discover or request this runtime.
    let other = Uuid::new_v4();
    f.store
        .create_account(other, "other@example.test")
        .await
        .unwrap();
    f.store
        .enroll(other, Role::Mobile, "other-mobile", "Other", &[4; 32], 1)
        .await
        .unwrap();
    f.store
        .set_policy(other, Role::Mobile, "other-mobile", true, McpAccess::Off)
        .await
        .unwrap();
    let auth = SqliteAuth::new(f.store.clone(), f.tokens.clone(), f.oauth.clone());
    let other = auth
        .create_session(other, "other-mobile", ClientKind::Mobile)
        .await
        .unwrap();
    assert_eq!(f.grant(&other.access_token, "runtime").await.status(), 404);
    let runtime_grant: Value = f
        .grant(access(&runtime), "runtime")
        .await
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    // A valid signer-generated lease not issued by this API is rejected.
    let key = URL_SAFE_NO_PAD.encode([2; 32]);
    let unrecorded = f
        .tokens
        .issue_relay_grant(RelayGrantInput {
            account_id: f.account,
            runtime_id: "runtime",
            client_id: "runtime",
            role: "runtime",
            key_version: 1,
            client_public_key: &key,
            runtime_public_key: &key,
        })
        .await
        .unwrap();
    let mut forged = runtime_grant.clone();
    forged["grant"] = json!(unrecorded);
    assert!(ws(&forged).await.is_err());
    let mut rt = ws(&runtime_grant).await.unwrap();
    let start = Instant::now();
    loop {
        let rows = f.discover(access(&mobile)).await;
        if rows["runtimes"].as_array().unwrap().len() == 1 {
            assert_eq!(rows["runtimes"][0]["id"], "runtime");
            assert_eq!(rows["runtimes"][0]["relayPublicKey"], key);
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(3));
        sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(f.discover(&other.access_token).await["runtimes"], json!([]));
    let mobile_grant: Value = f
        .grant(access(&mobile), "runtime")
        .await
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(mobile_grant["runtimePublicKey"], key);
    let mut phone = ws(&mobile_grant).await.unwrap();
    let bytes = frame("mobile", &[1, 0, 255, 42]);
    phone
        .send(Message::Binary(bytes.clone().into()))
        .await
        .unwrap();
    let message = timeout(Duration::from_secs(3), rt.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(message, Message::Binary(bytes.clone().into()));
    rt.send(Message::Binary(bytes.clone().into()))
        .await
        .unwrap();
    assert_eq!(
        timeout(Duration::from_secs(3), phone.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap(),
        Message::Binary(bytes.into())
    );
    assert_eq!(
        f.post(
            "/v1/auth/revoke",
            json!({"refreshToken":refresh_token(&mobile)}),
            None
        )
        .send()
        .await
        .unwrap()
        .status(),
        204
    );
    let closed = timeout(Duration::from_secs(8), phone.next()).await.unwrap();
    assert!(matches!(
        closed,
        Some(Ok(Message::Close(_))) | Some(Err(_)) | None
    ));
    assert!(ws(&mobile_grant).await.is_err());
    assert_eq!(f.grant(access(&mobile), "runtime").await.status(), 401);
    // Mobile retirement notifies runtime, then runtime sign-out closes it.
    let message = timeout(Duration::from_secs(3), rt.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(message, Message::Binary(frame("mobile", &[]).into()));
    assert_eq!(
        f.post(
            "/v1/auth/revoke",
            json!({"refreshToken":refresh_token(&runtime)}),
            None
        )
        .send()
        .await
        .unwrap()
        .status(),
        204
    );
    let closed = timeout(Duration::from_secs(8), rt.next()).await.unwrap();
    assert!(matches!(
        closed,
        Some(Ok(Message::Close(_))) | Some(Err(_)) | None
    ));
}

#[tokio::test]
async fn private_api_mobile_pairing_one_use_pending_approval_and_issuer_revocation() {
    let f = Fixture::start().await;
    let runtime = f.login("runtime", "runtime").await;
    let t = access(&runtime);
    let request =
        json!({"runtimeId":"runtime","deviceId":"paired-mobile","deviceName":"Paired Phone"});
    let create = || f.post("/v1/mobile/enrollments", request.clone(), Some(t));
    assert_eq!(create().send().await.unwrap().status(), 403);
    // Registering its key approves the first desktop, which may then pair.
    assert_eq!(f.key(t, [2; 32], 1).await.status(), 200);
    let enrollment: Value = create()
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(enrollment["runtimeId"], "runtime");
    assert_eq!(enrollment["accountId"], f.account.to_string());
    let code = enrollment["code"].as_str().unwrap();
    assert!(code.starts_with("ame_"));
    let hash: Vec<u8> = sqlx::query_scalar("SELECT code_hash FROM mobile_enrollments")
        .fetch_one(f.store.pool())
        .await
        .unwrap();
    assert_eq!(hash, Sha256::digest(code.as_bytes()).to_vec());
    let redeem = |id: &str| {
        f.post(
            "/v1/mobile/enrollments/redeem",
            json!({"code":code,"deviceId":id,"deviceName":"Paired Phone"}),
            None,
        )
    };
    assert_eq!(redeem("wrong-device").send().await.unwrap().status(), 403);
    let (a, b) = tokio::join!(
        redeem("paired-mobile").send(),
        redeem("paired-mobile").send()
    );
    let (a, b) = (a.unwrap(), b.unwrap());
    let paired: Value = match (a.status().as_u16(), b.status().as_u16()) {
        (200, 400) => a.json().await.unwrap(),
        (400, 200) => b.json().await.unwrap(),
        other => panic!("expected one successful pairing: {other:?}"),
    };
    assert_eq!(paired["runtimeId"], "runtime");
    assert_eq!(paired["client"]["id"], "paired-mobile");
    assert_eq!(paired["client"]["kind"], "mobile");
    assert_eq!(f.key(access(&paired), [3; 32], 1).await.status(), 200);
    assert_eq!(f.grant(access(&paired), "runtime").await.status(), 404);
    f.store
        .set_policy(
            f.account,
            Role::Mobile,
            "paired-mobile",
            true,
            McpAccess::Off,
        )
        .await
        .unwrap();
    assert_eq!(f.grant(access(&paired), "runtime").await.status(), 200);
    let next: Value = create()
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    f.store
        .revoke_device(f.account, Role::Mobile, "paired-mobile")
        .await
        .unwrap();
    let body = json!({"code":next["code"],"deviceId":"paired-mobile","deviceName":"Paired Phone"});
    assert_eq!(
        f.post("/v1/mobile/enrollments/redeem", body, None)
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
    let request =
        json!({"runtimeId":"runtime","deviceId":"other-mobile","deviceName":"Other Phone"});
    let next: Value = f
        .post("/v1/mobile/enrollments", request, Some(t))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let body = json!({"code":next["code"],"deviceId":"other-mobile","deviceName":"Other Phone"});
    assert_eq!(
        f.post(
            "/v1/auth/revoke",
            json!({"refreshToken":refresh_token(&runtime)}),
            None
        )
        .send()
        .await
        .unwrap()
        .status(),
        204
    );
    assert_eq!(
        f.post("/v1/mobile/enrollments/redeem", body, None)
            .send()
            .await
            .unwrap()
            .status(),
        400
    );
}

#[tokio::test]
async fn private_local_login_endpoint_issues_tokens_and_has_separate_rate_budget() {
    let _fixture = crate::local_credentials::LOGIN_FIXTURE_LOCK.lock().await;
    let f = Fixture::start_with_limits(
        PrivateAdmission::fixture(private_admission::Lane::LocalLogin, 1, 1, 1),
        64,
    )
    .await;
    let account = crate::local_credentials::add(
        &f.store,
        "local@example.test",
        "long fixture password 2026".into(),
    )
    .await
    .unwrap();
    let body = json!({"login":"local@example.test","password":"long fixture password 2026","clientId":"local-runtime","clientKind":"runtime","deviceName":"Local runtime"});
    let reply = f
        .post("/v1/auth/local/login", body.clone(), None)
        .send()
        .await
        .unwrap();
    assert_eq!(reply.status(), 200);
    assert_eq!(reply.headers()["cache-control"], "no-store");
    let tokens: Value = reply.json().await.unwrap();
    assert_eq!(tokens["account"]["id"], account.to_string());
    let limited = f
        .post("/v1/auth/local/login", body, None)
        .send()
        .await
        .unwrap();
    assert_eq!(limited.status(), 429);
    assert!(limited.headers().contains_key("retry-after"));
    // OAuth and token refresh keep their own budgets.
    assert_eq!(
        f.post(
            "/v1/auth/refresh",
            json!({"refreshToken":tokens["refreshToken"]}),
            None
        )
        .send()
        .await
        .unwrap()
        .status(),
        200
    );
}

#[tokio::test]
async fn private_configuration_sync_is_account_scoped_and_compare_and_set() {
    let f = Fixture::start_with_limits(
        PrivateAdmission::fixture(private_admission::Lane::Configuration, 64, 600, 2),
        64,
    )
    .await;
    let first = f.login("config-runtime", "runtime").await;
    let token = access(&first);
    f.approve(f.account, token, "config-runtime", 1).await;
    let url = format!("{}/v1/configuration", f.base);
    assert_eq!(f.client.get(&url).send().await.unwrap().status(), 401);
    let initial: Value = f
        .client
        .get(&url)
        .bearer_auth(token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(initial["head"].is_null());
    let operation = Uuid::new_v4();
    let body = json!({"operationId":operation,"expectedRevision":null,"document":{"schemaVersion":1,"shared":{},"desktop":{"settings":{"editor":{"themeName":"fixture"},"general":{"fixture":"a".repeat(70 * 1024)}}},"mobile":{}},"deviceName":"Fixture","summary":"First configuration"});
    let response = f
        .post("/v1/configuration", body.clone(), Some(token))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    let revision: Value = response.json().await.unwrap();
    assert_eq!(revision["revision"], 1);
    assert_eq!(revision["document"], body["document"]);
    let retry: Value = f
        .post("/v1/configuration", body.clone(), Some(token))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(retry, revision);
    let mut conflicting = body.clone();
    conflicting["summary"] = json!("different content");
    assert_eq!(
        f.post("/v1/configuration", conflicting, Some(token))
            .send()
            .await
            .unwrap()
            .status(),
        409
    );
    let mut stale = body.clone();
    stale["operationId"] = json!(Uuid::new_v4());
    assert_eq!(
        f.post("/v1/configuration", stale, Some(token))
            .send()
            .await
            .unwrap()
            .status(),
        409
    );
    let history: Value = f
        .client
        .get(format!("{url}/history"))
        .bearer_auth(token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(history["revisions"].as_array().unwrap().len(), 1);
    assert!(history["revisions"][0].get("document").is_none());
    let old: Value = f
        .client
        .get(format!("{url}/revisions/1"))
        .bearer_auth(token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(old, revision);
}

#[tokio::test]
async fn private_configuration_sync_isolates_accounts_and_revoked_sessions() {
    let _fixture = crate::local_credentials::LOGIN_FIXTURE_LOCK.lock().await;
    let f = Fixture::start().await;
    let first = f.login("config-runtime", "runtime").await;
    let token = access(&first);
    f.approve(f.account, token, "config-runtime", 1).await;
    let url = format!("{}/v1/configuration", f.base);
    let body = json!({
        "operationId":Uuid::new_v4(),"expectedRevision":null,
        "document":{"schemaVersion":1,"shared":{},"desktop":{},"mobile":{}},
        "deviceName":"Fixture","summary":"Private configuration"
    });
    assert_eq!(
        f.post("/v1/configuration", body, Some(token))
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    let other = crate::local_credentials::add(
        &f.store,
        "second@example.test",
        "second fixture password".into(),
    )
    .await
    .unwrap();
    let auth = SqliteAuth::new(
        f.store.clone(),
        f.tokens.clone(),
        OAuthProviderRegistry::new(vec![]),
    );
    let second = auth
        .local_login(
            "second@example.test",
            "second fixture password".into(),
            "other-config-runtime".into(),
            ClientKind::Runtime,
            "Other",
        )
        .await
        .unwrap();
    assert_eq!(second.account.id, other);
    f.approve(other, &second.access_token, "other-config-runtime", 2)
        .await;
    let other_head: Value = f
        .client
        .get(&url)
        .bearer_auth(&second.access_token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(other_head["head"].is_null());
    assert_eq!(
        f.client
            .get(format!("{url}/revisions/1"))
            .bearer_auth(&second.access_token)
            .send()
            .await
            .unwrap()
            .status(),
        404
    );
    f.store.revoke_account(f.account).await.unwrap();
    assert_eq!(
        f.client
            .get(&url)
            .bearer_auth(token)
            .send()
            .await
            .unwrap()
            .status(),
        401
    );
}

#[tokio::test]
async fn private_router_never_exposes_hosted_only_routes() {
    let fixture = Fixture::start().await;
    let health = fixture
        .client
        .get(format!("{}/health", fixture.base))
        .send()
        .await
        .unwrap();
    assert_eq!(health.headers()["cache-control"], "no-store");
    let health: Value = health.json().await.unwrap();
    assert_eq!(health["storage"], "sqlite");
    for path in [
        "/v1/account/link",
        "/v1/runtime/transfer",
        "/v1/runtime/events",
        "/v1/mobile/push-token",
        "/admin",
        "/v1/admin/status",
        "/v1/admin/devices",
        "/v1/admin/backups",
    ] {
        let result = fixture.post(path, json!({}), None).send().await.unwrap();
        assert_eq!(result.status(), 404, "{path}");
    }
    let delete = fixture
        .client
        .delete(format!("{}/v1/account", fixture.base))
        .send()
        .await
        .unwrap();
    assert_eq!(delete.status(), 405);
}

#[tokio::test]
async fn private_owner_reviews_renames_disables_and_removes_devices() {
    let f = Fixture::start().await;
    devices::owner_reviews_renames_disables_and_removes(f).await;
}

#[tokio::test]
async fn private_device_changes_need_the_approved_key_and_not_just_a_session() {
    let f = Fixture::start().await;
    devices::changes_need_the_approved_key_and_not_just_a_session(f).await;
}

#[tokio::test]
async fn private_password_alone_reaches_no_configuration_or_device_id() {
    let f = Fixture::start().await;
    devices::a_password_alone_reaches_no_configuration_or_device_id(f).await;
}

#[tokio::test]
async fn private_bots_have_revisions_of_their_own() {
    let f = Fixture::start().await;
    bots::bots_have_revisions_of_their_own(f).await;
}

#[tokio::test]
async fn private_bots_are_checked_and_belong_to_one_account() {
    let f = Fixture::start().await;
    bots::bots_are_checked_and_belong_to_one_account(f).await;
}

#[tokio::test]
async fn private_hosts_of_an_account_reach_each_other_only_with_a_peer_grant() {
    let f = Fixture::start().await;
    peers::hosts_of_an_account_reach_each_other_only_with_a_peer_grant(f).await;
}

#[tokio::test]
async fn private_a_disabled_host_loses_its_connections_to_other_hosts() {
    let f = Fixture::start().await;
    peers::a_disabled_host_loses_its_connections_to_other_hosts(f).await;
}

#[tokio::test]
async fn private_a_phone_cannot_take_the_route_of_a_host() {
    let f = Fixture::start().await;
    peers::a_phone_cannot_take_the_route_of_a_host(f).await;
}

#[tokio::test]
async fn private_external_computer_must_prove_its_key() {
    let f = Fixture::start().await;
    devices::an_external_computer_must_prove_its_key(f).await;
}

#[tokio::test]
async fn private_older_computer_connects_without_a_proof() {
    let f = Fixture::start().await;
    devices::an_older_computer_connects_without_a_proof(f).await;
}

#[tokio::test]
async fn administrators_are_named_by_the_operator_and_lose_it_at_once() {
    account_admin_scenarios::administrators_are_named_by_the_operator_and_lose_it_at_once(
        Fixture::start().await,
    )
    .await;
}

#[tokio::test]
async fn an_administrator_removes_another_account() {
    account_admin_scenarios::an_administrator_removes_another_account(Fixture::start().await).await;
}

#[tokio::test]
async fn two_changes_cannot_leave_no_administrator() {
    account_admin_scenarios::two_changes_cannot_leave_no_administrator(Fixture::start().await)
        .await;
}

#[tokio::test]
async fn a_password_account_repeats_its_password() {
    account_admin_scenarios::a_password_account_repeats_its_password(Fixture::start().await).await;
}
