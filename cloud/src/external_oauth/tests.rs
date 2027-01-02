//! The whole flow over HTTP, on both storage engines.
use super::store::{Approval, PendingRequest, Redemption};
use super::*;
use crate::{
    auth::{hash_secret, McpToolAccess},
    local_credentials::LOGIN_FIXTURE_LOCK,
    mcp_relay::McpAccess,
    sqlite_store::SqliteStore,
};
use axum::http::header;
use std::sync::Mutex;

#[path = "tests_consent.rs"]
mod consent;
#[path = "tests_fixture.rs"]
mod fixture;
#[path = "tests_hardening.rs"]
mod hardening;
#[path = "tests_mcp.rs"]
mod mcp;
#[path = "tests_storage.rs"]
mod storage;
use fixture::{query, Fixture, LOGIN, PASSWORD, REDIRECT, VERIFIER};
use storage::TestStore;

#[derive(Default)]
struct Recorded(Mutex<Vec<Uuid>>);
impl RevocationSink for Recorded {
    fn revoke_grant(&self, _account: Uuid, _runtime: &str, grant: Uuid) -> bool {
        self.0.lock().unwrap().push(grant);
        // The first offer goes unconfirmed.
        self.0.lock().unwrap().len() > 1
    }
}

async fn metadata_and_refusals<S: TestStore>(f: &Fixture<S>) {
    let mut documents = Vec::new();
    for path in ["", "/mcp"] {
        let url = format!("{}/.well-known/oauth-protected-resource{path}", f.base);
        let response = f.http.get(url).send().await.unwrap();
        documents.push(response.json::<serde_json::Value>().await.unwrap());
    }
    assert_eq!(documents[0], documents[1]);
    assert_eq!(documents[0]["resource"], format!("{}/mcp", f.base));
    assert!(f
        .server
        .challenge(Denied::Unauthenticated)
        .contains("resource_metadata="));

    for changes in [
        [("client_id", Some("unknown"))],
        [("redirect_uri", Some("https://chatgpt.com/other"))],
    ] {
        let response = f.http.get(f.authorize_url(&changes)).send().await.unwrap();
        assert_eq!(response.status(), 400);
        assert!(!response.headers().contains_key(header::LOCATION));
    }
    for (changes, error) in [
        (("code_challenge", None), "invalid_request"),
        (("code_challenge_method", Some("plain")), "invalid_request"),
        (
            ("resource", Some("https://other.test/mcp")),
            "invalid_target",
        ),
        (("scope", Some("admin")), "invalid_scope"),
    ] {
        let response = f
            .http
            .get(f.authorize_url(&[changes]))
            .send()
            .await
            .unwrap();
        let answer = query(response.headers()[header::LOCATION].to_str().unwrap());
        assert_eq!(answer["error"], error);
        assert_eq!(answer["iss"], f.base);
    }

    let (cookie, ticket, csrf) = f.start_request().await;
    let deny = [
        ("request", ticket.as_str()),
        ("csrf", &csrf),
        ("action", "deny"),
    ];
    assert_eq!(f.form(&cookie, None, &deny).await.status(), 403);
    assert_eq!(
        f.form(&cookie, Some("https://evil.test"), &deny)
            .await
            .status(),
        403
    );
    assert_eq!(f.form("", Some(&f.base), &deny).await.status(), 403);
    let forged = [
        ("request", ticket.as_str()),
        ("csrf", "aoc_wrong"),
        ("action", "deny"),
    ];
    assert_eq!(f.form(&cookie, Some(&f.base), &forged).await.status(), 403);
    // Approving before signing in is impossible.
    let early = [
        ("request", ticket.as_str()),
        ("csrf", &csrf),
        ("action", "approve"),
        ("runtime", "pc"),
        ("access", "read"),
    ];
    assert_eq!(f.form(&cookie, Some(&f.base), &early).await.status(), 409);

    let _lock = LOGIN_FIXTURE_LOCK.lock().await;
    let mut pages = Vec::new();
    for login in [LOGIN, "nobody@example.test"] {
        let response = f
            .form(
                &cookie,
                Some(&f.base),
                &[
                    ("request", &ticket),
                    ("csrf", &csrf),
                    ("action", "login"),
                    ("login", login),
                    ("password", "a wrong password of length"),
                ],
            )
            .await;
        assert_eq!(response.status(), 401);
        pages.push(response.text().await.unwrap());
    }
    assert_eq!(pages[0], pages[1]);
}

async fn codes_and_rotation<S: TestStore>(f: &Fixture<S>) {
    let code = f.code("write").await;
    let (status, body) = f.redeem(&code, &"b".repeat(48)).await;
    assert_eq!(
        (status, body["error"].as_str()),
        (400, Some("invalid_grant"))
    );
    // The wrong verifier burned it.
    assert_eq!(f.redeem(&code, VERIFIER).await.0, 400);

    let code = f.code("write").await;
    let (status, body) = f.redeem(&code, VERIFIER).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["scope"], "alera.read alera.write");
    assert_eq!(body["expires_in"], 900);
    let access = body["access_token"].as_str().unwrap().to_owned();
    assert_eq!(f.call(&access, McpToolAccess::Execute).await, Ok(true));
    assert_eq!(f.redeem(&code, VERIFIER).await.0, 400);
    assert_eq!(
        f.call(&access, McpToolAccess::Read).await,
        Err(Denied::Unauthenticated)
    );

    let (_, first) = f.grant("read").await;
    let (status, body) = f.refresh(&first).await;
    assert_eq!(status, 200, "{body}");
    let second = body["refresh_token"].as_str().unwrap().to_owned();
    let access = body["access_token"].as_str().unwrap().to_owned();
    assert_ne!(first, second);
    assert_eq!(
        f.call(&access, McpToolAccess::Execute).await,
        Err(Denied::InsufficientScope)
    );
    assert_eq!(f.refresh(&first).await.0, 400);
    assert_eq!(f.refresh(&second).await.0, 400);
    assert_eq!(
        f.call(&access, McpToolAccess::Read).await,
        Err(Denied::Unauthenticated)
    );

    let response = f
        .http
        .post(format!("{}/oauth/token", f.base))
        .basic_auth(&f.client_id, Some("wrong"))
        .form(&[("grant_type", "refresh_token")])
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 401);
}

async fn audiences_and_revocation<S: TestStore>(f: &Fixture<S>) {
    let (access, refresh) = f.grant("read").await;
    let account_api = f
        .http
        .get(format!("{}/v1/account", f.base))
        .bearer_auth(&access)
        .send()
        .await
        .unwrap();
    assert_eq!(account_api.status(), 401);
    let login: serde_json::Value = {
        let _lock = LOGIN_FIXTURE_LOCK.lock().await;
        f.http
            .post(format!("{}/v1/auth/local/login", f.base))
            .json(&serde_json::json!({"login":LOGIN,"password":PASSWORD,"clientId":"phone","clientKind":"mobile","deviceName":"Phone"}))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap()
    };
    let account_token = login["accessToken"].as_str().unwrap();
    assert_eq!(
        f.call(account_token, McpToolAccess::Read).await,
        Err(Denied::Unauthenticated)
    );

    // The client revokes its own grant.
    let response = f
        .http
        .post(format!("{}/oauth/revoke", f.base))
        .basic_auth(&f.client_id, Some(&f.secret))
        .form(&[("token", refresh.as_str())])
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    assert!(f.call(&access, McpToolAccess::Read).await.is_err());

    // The computer stops allowing writes, then all access, then is revoked.
    let (access, _) = f.grant("write").await;
    f.store.device(f.account, "pc", McpAccess::Read).await;
    assert_eq!(
        f.call(&access, McpToolAccess::Execute).await,
        Err(Denied::Forbidden)
    );
    assert_eq!(f.call(&access, McpToolAccess::Read).await, Ok(false));
    f.store.device(f.account, "pc", McpAccess::Off).await;
    assert_eq!(
        f.call(&access, McpToolAccess::Read).await,
        Err(Denied::Forbidden)
    );
    f.store.device(f.account, "pc", McpAccess::Full).await;

    let (second, refresh) = f.grant("read").await;
    assert!(f.store.revoke_client(&f.client_id, 1).await.unwrap());
    assert!(f.call(&second, McpToolAccess::Read).await.is_err());
    assert_eq!(f.refresh(&refresh).await.0, 401);
    f.store.remove_device(f.account, "pc").await;
    assert!(f.call(&access, McpToolAccess::Read).await.is_err());
}

/// Without a mounted server, so that no background sender takes the entry.
async fn revocations_are_sent_once<S: TestStore>(store: S) {
    let f = Fixture::new(store, false).await;
    let now = chrono::Utc::now().timestamp();
    let grant = Uuid::new_v4();
    let (ticket, code) = (hash_secret("ticket"), hash_secret("code"));
    f.store
        .insert_request(&PendingRequest {
            ticket_hash: ticket.clone(),
            browser_hash: hash_secret("browser"),
            csrf_hash: hash_secret("csrf"),
            client_id: f.client_id.clone(),
            redirect_uri: REDIRECT.into(),
            client_state: None,
            code_challenge: "challenge".into(),
            write_requested: 0,
            account_id: None,
            provider: None,
            provider_nonce: None,
            created_at: now,
            expires_at: now + 60,
        })
        .await
        .unwrap();
    assert!(f
        .store
        .bind_account(&ticket, &f.account.to_string(), &hash_secret("next"))
        .await
        .unwrap());
    assert!(f
        .store
        .approve(Approval {
            ticket_hash: &ticket,
            runtime_id: "pc",
            write: false,
            code_hash: &code,
            now,
        })
        .await
        .unwrap());
    assert!(f
        .store
        .redeem_code(Redemption {
            code_hash: &code,
            client_id: &f.client_id,
            redirect_uri: REDIRECT,
            code_challenge: "challenge",
            grant_id: grant,
            refresh_hash: &hash_secret("refresh"),
            now,
        })
        .await
        .unwrap()
        .is_some());
    assert!(f
        .store
        .revoke_external_grant(&grant.to_string(), None, None, "operator", now)
        .await
        .unwrap());
    let sink = Recorded::default();
    for _ in 0..3 {
        deliver_revocations(&f.store, &sink).await.unwrap();
    }
    // Offered again until it is confirmed, then never.
    assert_eq!(*sink.0.lock().unwrap(), vec![grant, grant]);
}

async fn sqlite() -> (tempfile::TempDir, SqliteStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = SqliteStore::open(&dir.path().join("private.sqlite"))
        .await
        .unwrap();
    (dir, store)
}

// Each test starts its own server, so one does not spend the rate limit
// of another.
#[tokio::test]
async fn sqlite_metadata_and_refused_requests() {
    let (_dir, store) = sqlite().await;
    metadata_and_refusals(&Fixture::new(store, true).await).await;
}

#[tokio::test]
async fn sqlite_codes_and_refresh_rotation() {
    let (_dir, store) = sqlite().await;
    codes_and_rotation(&Fixture::new(store, true).await).await;
}

#[tokio::test]
async fn sqlite_audiences_and_revocation() {
    let (_dir, store) = sqlite().await;
    audiences_and_revocation(&Fixture::new(store, true).await).await;
}

#[tokio::test]
async fn sqlite_sends_a_revocation_once() {
    let (_dir, store) = sqlite().await;
    revocations_are_sent_once(store).await;
}

#[tokio::test]
async fn disabled_by_default_mounts_no_route() {
    let (_dir, store) = sqlite().await;
    let f = Fixture::new(store, false).await;
    for path in [
        "/.well-known/oauth-protected-resource",
        "/.well-known/oauth-authorization-server",
        "/oauth/authorize",
    ] {
        let response = f
            .http
            .get(format!("{}{path}", f.base))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 404, "{path}");
    }
}

#[tokio::test]
async fn an_expired_code_and_a_revoked_account_are_refused() {
    let (_dir, store) = sqlite().await;
    let f = Fixture::new(store, true).await;
    let code = f.code("read").await;
    sqlx::query("UPDATE external_oauth_codes SET expires_at=0")
        .execute(f.store.pool())
        .await
        .unwrap();
    assert_eq!(f.redeem(&code, VERIFIER).await.0, 400);
    let (access, refresh) = f.grant("read").await;
    f.store.revoke_account(f.account).await.unwrap();
    assert!(f.call(&access, McpToolAccess::Read).await.is_err());
    assert_eq!(f.refresh(&refresh).await.0, 400);
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL cluster with dedicated empty fixture databases"]
async fn postgres_metadata_and_refused_requests() {
    let store = storage::postgres("alera_private_oauth_requests").await;
    metadata_and_refusals(&Fixture::new(store, true).await).await;
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL cluster with dedicated empty fixture databases"]
async fn postgres_codes_and_refresh_rotation() {
    let store = storage::postgres("alera_private_oauth_codes").await;
    codes_and_rotation(&Fixture::new(store, true).await).await;
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL cluster with dedicated empty fixture databases"]
async fn postgres_audiences_and_revocation() {
    let store = storage::postgres("alera_private_oauth_grants").await;
    audiences_and_revocation(&Fixture::new(store, true).await).await;
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL cluster with dedicated empty fixture databases"]
async fn postgres_sends_a_revocation_once() {
    let store = storage::postgres("alera_private_oauth_sender").await;
    revocations_are_sent_once(store).await;
}

#[tokio::test]
async fn an_external_client_cannot_manage_accounts() {
    use crate::account_admin::{AccountAdminRepository, AdminAction};
    let (_dir, store) = sqlite().await;
    let f = Fixture::new(store, true).await;
    f.store
        .change_account(None, f.account, AdminAction::GrantAdmin)
        .await
        .unwrap();
    let (access, _) = f.grant("read").await;
    let response = f
        .http
        .get(format!("{}/v1/account/admin/accounts", f.base))
        .bearer_auth(&access)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 401);
}
