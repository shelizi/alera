use super::*;
use crate::{mobile_relay::Role, sqlite_store::SqliteStore};
use axum::{
    body::{to_bytes, Body},
    http::{Method, Request},
};
use tower::ServiceExt;
use uuid::Uuid;

#[tokio::test]
async fn web_account_create_reset_revoke_and_audit() {
    let _fixture = crate::local_credentials::LOGIN_FIXTURE_LOCK.lock().await;
    let (_dir, store, _, app) = fixture().await;
    let cookie = login(&app).await;
    let post = |path: String, body: Value| {
        let app = app.clone();
        let cookie = cookie.clone();
        async move {
            request(
                &app,
                Method::POST,
                &path,
                HOST,
                Some(ORIGIN),
                true,
                Some(&cookie),
                Some(body),
            )
            .await
        }
    };
    let response = post(
        "/api/accounts".into(),
        json!({"email":"new-user@example.test","password":"fixture password 123"}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let new_id = json_body(response).await["accountId"]
        .as_str()
        .unwrap()
        .to_owned();
    let id = Uuid::parse_str(&new_id).unwrap();
    assert!(crate::local_credentials::authenticate(
        &store,
        "new-user@example.test",
        "fixture password 123".into()
    )
    .await
    .is_ok());
    store
        .enroll(id, Role::Runtime, "reset-pc", "PC", &[4; 32], 1)
        .await
        .unwrap();
    let now = chrono::Utc::now().timestamp();
    sqlx::query("INSERT INTO refresh_token_families(id,account_id,client_kind,client_id,authenticated_at,created_at,last_used_at,absolute_expires_at) VALUES(?,?,?,?,?,?,?,?)").bind("reset-family").bind(&new_id).bind("runtime").bind("reset-pc").bind(now).bind(now).bind(now).bind(now+300).execute(store.pool()).await.unwrap();
    sqlx::query("INSERT INTO refresh_tokens(id,family_id,token_hash,issued_at,inactivity_expires_at) VALUES('reset-token','reset-family',zeroblob(32),?,?)").bind(now).bind(now+300).execute(store.pool()).await.unwrap();
    let path = format!("/api/accounts/{id}/password");
    let response = post(
        path.clone(),
        json!({"password":"new fixture password 456","confirmation":"bad"}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let response = post(
        path,
        json!({"password":"new fixture password 456","confirmation":"RESET"}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(crate::local_credentials::authenticate(
        &store,
        "new-user@example.test",
        "fixture password 123".into()
    )
    .await
    .is_err());
    assert!(crate::local_credentials::authenticate(
        &store,
        "new-user@example.test",
        "new fixture password 456".into()
    )
    .await
    .is_ok());
    let revoked: Option<i64> =
        sqlx::query_scalar("SELECT revoked_at FROM refresh_token_families WHERE id='reset-family'")
            .fetch_one(store.pool())
            .await
            .unwrap();
    assert!(revoked.is_some());
    let response = post(
        format!("/api/accounts/{id}/device-revoke"),
        json!({"kind":"runtime","deviceId":"reset-pc","confirmation":"REVOKE DEVICE"}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(store.devices(id).await.unwrap()[0].7.is_some());
    let response = post(
        format!("/api/accounts/{id}/revoke"),
        json!({"confirmation":"REVOKE ACCOUNT"}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(crate::local_credentials::authenticate(
        &store,
        "new-user@example.test",
        "new fixture password 456".into()
    )
    .await
    .is_err());
    let response = request(
        &app,
        Method::GET,
        "/api/audit",
        HOST,
        None,
        true,
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let report = json_body(response).await;
    let entries = report["entries"].as_array().unwrap();
    assert!(entries
        .iter()
        .any(|e| e["action"] == "password_reset" && e["phase"] == "result" && e["status"] == 200));
    assert!(entries
        .iter()
        .any(|e| e["action"] == "account_revoke" && e["phase"] == "attempt"));
    assert!(!report.to_string().contains("fixture password"));
    store.close().await;
}

#[tokio::test]
async fn web_settings_persist_reject_unknown_and_stale_revision() {
    let (dir, store, _, _) = fixture().await;
    let state = crate::private::test_directory::private_tempdir();
    let ops = Arc::new(
        Operations::new(
            Some(state.path().to_path_buf()),
            Some(dir.path().join("relay.sqlite")),
        )
        .unwrap(),
    );
    let app = router_with_ops(
        store.clone(),
        Arc::new(Auth::new(ORIGIN, KEY).unwrap()),
        DatabaseAdmin::new(store.driver(), None).unwrap(),
        ops.clone(),
    );
    let cookie = login(&app).await;
    let post = |body: Value| {
        let app = app.clone();
        let cookie = cookie.clone();
        async move {
            request(
                &app,
                Method::POST,
                "/api/settings",
                HOST,
                Some(ORIGIN),
                true,
                Some(&cookie),
                Some(body),
            )
            .await
        }
    };
    let response =
        post(json!({"expectedRevision":null,"values":{"DATABASE_URL":1},"confirmation":"SAVE"}))
            .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let response=post(json!({"expectedRevision":null,"values":{"ALERA_PRIVATE_TCP_LIMIT":16,"ALERA_PRIVATE_SOCKET_LIMIT":64},"confirmation":"SAVE"})).await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let body = json!({"expectedRevision":null,"values":{"ALERA_PRIVATE_TCP_LIMIT":160,"ALERA_PRIVATE_SOCKET_LIMIT":80,"ALERA_PRIVATE_ACCESS_TOKEN_SECONDS":300,"ALERA_SQLITE_BACKUP_KEEP":12},"confirmation":"SAVE"});
    assert_eq!(post(body.clone()).await.status(), StatusCode::OK);
    assert_eq!(post(body).await.status(), StatusCode::CONFLICT);
    let response = request(
        &app,
        Method::GET,
        "/api/settings",
        HOST,
        None,
        true,
        Some(&cookie),
        None,
    )
    .await;
    let report = json_body(response).await;
    assert_eq!(report["values"]["ALERA_PRIVATE_SOCKET_LIMIT"], 80);
    assert_eq!(report["values"]["ALERA_PRIVATE_ACCESS_TOKEN_SECONDS"], 300);
    assert_eq!(report["pendingRestart"], true);
    assert!(report["revision"].is_string());
    drop(app);
    drop(ops);
    let ops = Arc::new(
        Operations::new(
            Some(state.path().to_path_buf()),
            Some(dir.path().join("relay.sqlite")),
        )
        .unwrap(),
    );
    let app = router_with_ops(
        store.clone(),
        Arc::new(Auth::new(ORIGIN, KEY).unwrap()),
        DatabaseAdmin::new(store.driver(), None).unwrap(),
        ops,
    );
    let cookie = login(&app).await;
    let response = request(
        &app,
        Method::GET,
        "/api/audit",
        HOST,
        None,
        true,
        Some(&cookie),
        None,
    )
    .await;
    let report = json_body(response).await;
    assert_eq!(report["persistent"], true);
    assert!(report["entries"]
        .as_array()
        .unwrap()
        .iter()
        .any(|e| e["action"] == "settings_save" && e["status"] == 200));
    store.close().await;
}

#[tokio::test]
async fn web_backup_verify_restore_new_candidate_preserves_live_database() {
    let (dir, store, account, _) = fixture().await;
    let state = crate::private::test_directory::private_tempdir();
    store
        .set_policy(
            account,
            Role::Runtime,
            "desktop",
            true,
            crate::mcp_relay::McpAccess::Read,
        )
        .await
        .unwrap();
    let ops = Arc::new(
        Operations::new(
            Some(state.path().to_path_buf()),
            Some(dir.path().join("relay.sqlite")),
        )
        .unwrap(),
    );
    let app = router_with_ops(
        store.clone(),
        Arc::new(Auth::new(ORIGIN, KEY).unwrap()),
        DatabaseAdmin::new(store.driver(), None).unwrap(),
        ops,
    );
    let cookie = login(&app).await;
    let post = |body: Value| {
        let app = app.clone();
        let cookie = cookie.clone();
        async move {
            request(
                &app,
                Method::POST,
                "/api/backups/action",
                HOST,
                Some(ORIGIN),
                true,
                Some(&cookie),
                Some(body),
            )
            .await
        }
    };
    let response = post(json!({"action":"create","confirmation":"BACKUP"})).await;
    assert_eq!(response.status(), StatusCode::OK);
    let id = json_body(response).await["id"].as_str().unwrap().to_owned();
    let response = request(
        &app,
        Method::GET,
        "/api/backups",
        HOST,
        None,
        true,
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let report = json_body(response).await;
    assert_eq!(report["manual"][0]["id"], id);
    assert_eq!(
        post(json!({"action":"verify","id":id,"confirmation":"VERIFY"}))
            .await
            .status(),
        StatusCode::OK
    );
    assert_ne!(
        post(
            json!({"action":"restore","id":"manual:../relay.sqlite","confirmation":"RESTORE NEW"})
        )
        .await
        .status(),
        StatusCode::OK
    );
    let response = post(json!({"action":"restore","id":id,"confirmation":"RESTORE NEW"})).await;
    assert_eq!(response.status(), StatusCode::OK);
    let report = json_body(response).await;
    assert_eq!(report["activeDatabaseUnchanged"], true);
    let candidate = state.path().join("restore-candidates").join(format!(
        "restore-{}.sqlite",
        report["candidateId"].as_str().unwrap()
    ));
    let restored = SqliteStore::open(&candidate).await.unwrap();
    assert!(store
        .devices(account)
        .await
        .unwrap()
        .iter()
        .any(|row| row.1 == "desktop" && row.5 && row.6 == "read"));
    assert!(restored
        .devices(account)
        .await
        .unwrap()
        .iter()
        .all(|row| !row.5 && row.6 == "off"));
    restored.close().await;
    store.close().await;
}

const ORIGIN: &str = "https://admin.example.test";
const HOST: &str = "admin.example.test";
const KEY: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

async fn fixture() -> (tempfile::TempDir, SqliteStore, Uuid, Router) {
    let dir = crate::private::test_directory::private_tempdir();
    let store = SqliteStore::open(&dir.path().join("relay.sqlite"))
        .await
        .unwrap();
    let account = Uuid::new_v4();
    store
        .create_account(account, "operator-fixture@example.test")
        .await
        .unwrap();
    store
        .enroll(
            account,
            Role::Runtime,
            "desktop",
            "Fixture desktop",
            &[2; 32],
            1,
        )
        .await
        .unwrap();
    store
        .enroll(account, Role::Mobile, "phone", "Fixture phone", &[3; 32], 1)
        .await
        .unwrap();
    let app = router(
        store.clone(),
        Arc::new(Auth::new(ORIGIN, KEY).unwrap()),
        DatabaseAdmin::new(store.driver(), None).unwrap(),
    );
    (dir, store, account, app)
}

#[allow(clippy::too_many_arguments)] // One value per part of the request under test.
async fn request(
    app: &Router,
    method: Method,
    path: &str,
    host: &str,
    origin: Option<&str>,
    api_header: bool,
    cookie: Option<&str>,
    body: Option<Value>,
) -> axum::response::Response {
    let mut req = Request::builder()
        .method(method)
        .uri(path)
        .header("host", host);
    if let Some(origin) = origin {
        req = req.header("origin", origin);
    }
    if api_header {
        req = req.header("x-alera-admin", "1");
    }
    if let Some(cookie) = cookie {
        req = req.header("cookie", cookie);
    }
    let body = if let Some(body) = body {
        req = req.header("content-type", "application/json");
        Body::from(body.to_string())
    } else {
        Body::empty()
    };
    app.clone().oneshot(req.body(body).unwrap()).await.unwrap()
}

async fn login(app: &Router) -> String {
    let response = request(
        app,
        Method::POST,
        "/api/login",
        HOST,
        Some(ORIGIN),
        true,
        None,
        Some(json!({"key":KEY})),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let cookie = response.headers()["set-cookie"].to_str().unwrap();
    assert!(cookie.contains("HttpOnly"));
    assert!(cookie.contains("SameSite=Strict"));
    assert!(cookie.contains("Secure"));
    assert!(cookie.contains("Max-Age=1800"));
    assert!(cookie.starts_with("__Host-alera_admin="));
    assert!(!cookie.contains(KEY));
    cookie.split(';').next().unwrap().to_owned()
}

async fn json_body(response: axum::response::Response) -> Value {
    serde_json::from_slice(
        &to_bytes(response.into_body(), 2 * 1024 * 1024)
            .await
            .unwrap(),
    )
    .unwrap()
}

#[tokio::test]
async fn assets_are_installable_and_never_cache_management_data() {
    let (_dir, store, _, app) = fixture().await;
    for path in [
        "/",
        "/app.css",
        "/app.js",
        "/sw.js",
        "/manifest.webmanifest",
        "/icon.svg",
        "/icon-192.png",
        "/icon-512.png",
    ] {
        let response = request(&app, Method::GET, path, HOST, None, false, None, None).await;
        assert_eq!(response.status(), StatusCode::OK, "{path}");
        assert_eq!(response.headers()["cache-control"], "no-store");
        assert_eq!(response.headers()["x-frame-options"], "DENY");
        assert!(response.headers()["content-security-policy"]
            .to_str()
            .unwrap()
            .contains("frame-ancestors 'none'"));
        let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
        if path.ends_with(".png") {
            assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
        }
        if path.ends_with("webmanifest") {
            let manifest: Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(manifest["display"], "standalone");
            assert_eq!(manifest["icons"][0]["sizes"], "192x192");
            assert_eq!(manifest["icons"][1]["sizes"], "512x512");
        }
        if path == "/sw.js" {
            let script = std::str::from_utf8(&bytes).unwrap();
            assert!(!script.contains("caches.open"));
            assert!(!script.contains("indexedDB"));
        }
    }
    store.close().await;
}

#[tokio::test]
async fn migration_preflight_is_authenticated_read_only_and_rejects_client_connection_locations() {
    let (_dir, store, _, app) = fixture().await;
    let path = "/api/database/preflight";
    let request_body = json!({"targetDriver":"postgres"});
    let r = request(
        &app,
        Method::GET,
        "/api/database",
        HOST,
        None,
        true,
        None,
        None,
    )
    .await;
    assert_eq!(r.status(), StatusCode::UNAUTHORIZED);
    let r = request(
        &app,
        Method::POST,
        path,
        HOST,
        Some(ORIGIN),
        true,
        None,
        Some(request_body.clone()),
    )
    .await;
    assert_eq!(r.status(), StatusCode::UNAUTHORIZED);
    let cookie = login(&app).await;
    let r = request(
        &app,
        Method::GET,
        "/api/database",
        HOST,
        None,
        true,
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(r.status(), StatusCode::OK);
    let description = json_body(r).await;
    assert_eq!(description["currentDriver"], "sqlite");
    assert_eq!(description["targetDriver"], "postgres");
    assert_eq!(description["targetConfigured"], false);
    for body in [
        json!({"targetDriver":"sqlite"}),
        json!({"targetDriver":"unknown"}),
    ] {
        let r = request(
            &app,
            Method::POST,
            path,
            HOST,
            Some(ORIGIN),
            true,
            Some(&cookie),
            Some(body),
        )
        .await;
        assert_eq!(r.status(), StatusCode::BAD_REQUEST);
    }
    let r = request(
        &app,
        Method::POST,
        path,
        HOST,
        Some(ORIGIN),
        true,
        Some(&cookie),
        Some(json!({"targetDriver":"postgres","url":"invalid-client-provided-location"})),
    )
    .await;
    assert_eq!(r.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let r = request(
        &app,
        Method::POST,
        path,
        HOST,
        Some("https://evil.test"),
        true,
        Some(&cookie),
        Some(request_body.clone()),
    )
    .await;
    assert_eq!(r.status(), StatusCode::FORBIDDEN);
    let r = request(
        &app,
        Method::POST,
        path,
        HOST,
        Some(ORIGIN),
        true,
        Some(&cookie),
        Some(request_body),
    )
    .await;
    assert_eq!(r.status(), StatusCode::OK);
    assert_eq!(r.headers()["cache-control"], "no-store");
    let report = json_body(r).await;
    assert_eq!(report["sourceState"], "ready");
    assert_eq!(report["targetState"], "notConfigured");
    assert_eq!(report["sourceInventory"]["rows"]["accounts"], 1);
    assert_eq!(report["sourceInventory"]["rows"]["relay_devices"], 2);
    assert_eq!(report["preflightPassed"], false);
    assert_eq!(report["readOnly"], true);
    assert_eq!(report["requiresOfflineMigration"], true);
    assert_eq!(report["requiresSignIn"], true);
    assert_eq!(report["webExecutionSupported"], false);
    assert!(!report.to_string().contains("operator-fixture@example.test"));
    store.close().await;
}

#[tokio::test]
async fn authentication_origin_host_and_logout_are_enforced() {
    let (_dir, store, _, app) = fixture().await;
    let r = request(
        &app,
        Method::GET,
        "/api/accounts",
        HOST,
        None,
        true,
        None,
        None,
    )
    .await;
    assert_eq!(r.status(), StatusCode::UNAUTHORIZED);
    let r = request(
        &app,
        Method::POST,
        "/api/login",
        HOST,
        Some("https://evil.test"),
        true,
        None,
        Some(json!({"key":KEY})),
    )
    .await;
    assert_eq!(r.status(), StatusCode::FORBIDDEN);
    let r = request(
        &app,
        Method::POST,
        "/api/login",
        "evil.test",
        Some(ORIGIN),
        true,
        None,
        Some(json!({"key":KEY})),
    )
    .await;
    assert_eq!(r.status(), StatusCode::FORBIDDEN);
    let r = request(
        &app,
        Method::POST,
        "/api/login",
        HOST,
        Some(ORIGIN),
        true,
        None,
        Some(json!({"key":"bad"})),
    )
    .await;
    assert_eq!(r.status(), StatusCode::UNAUTHORIZED);
    let cookie = login(&app).await;
    let r = request(
        &app,
        Method::GET,
        "/api/accounts",
        HOST,
        None,
        false,
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(r.status(), StatusCode::FORBIDDEN);
    let r = request(
        &app,
        Method::GET,
        "/api/accounts",
        HOST,
        None,
        true,
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(r.status(), StatusCode::OK);
    assert_eq!(r.headers()["cache-control"], "no-store");
    assert_eq!(
        json_body(r).await[0]["email"],
        "operator-fixture@example.test"
    );
    let r = request(
        &app,
        Method::POST,
        "/api/logout",
        HOST,
        Some(ORIGIN),
        true,
        Some(&cookie),
        Some(json!({})),
    )
    .await;
    assert_eq!(r.status(), StatusCode::OK);
    assert!(r.headers()["set-cookie"]
        .to_str()
        .unwrap()
        .contains("Max-Age=0"));
    let r = request(
        &app,
        Method::GET,
        "/api/accounts",
        HOST,
        None,
        true,
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(r.status(), StatusCode::UNAUTHORIZED);
    store.close().await;
}

#[tokio::test]
async fn web_admin_turns_off_reviewed_devices_and_resets_but_never_approves() {
    let (_dir, store, account, app) = fixture().await;
    let read = crate::mcp_relay::McpAccess::Read;
    store
        .set_policy(account, Role::Runtime, "desktop", true, read)
        .await
        .unwrap();
    let cookie = login(&app).await;
    let path = format!("/api/accounts/{account}/devices");
    let response = request(
        &app,
        Method::GET,
        &path,
        HOST,
        None,
        true,
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let rows = json_body(response).await;
    let device = rows
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == "desktop")
        .unwrap();
    let mobile = rows
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == "phone")
        .unwrap();
    let reviewed = |row: &Value, policy: &str, confirmation: &str| {
        json!({
            "kind":row["kind"],"deviceId":row["id"],"keyFingerprintSha256":row["keyFingerprintSha256"],
            "keyVersion":row["keyVersion"],"relayEnabled":row["relayEnabled"],"mcpAccess":row["mcpAccess"],
            "policy":policy,"confirmation":confirmation
        })
    };
    let path = format!("/api/accounts/{account}/policy");
    for (origin, body, expected) in [
        (
            "https://evil.test",
            reviewed(device, "off", "APPLY"),
            StatusCode::FORBIDDEN,
        ),
        (
            ORIGIN,
            reviewed(device, "relay", "APPLY"),
            StatusCode::BAD_REQUEST,
        ),
        (
            ORIGIN,
            reviewed(mobile, "relay", "APPLY"),
            StatusCode::BAD_REQUEST,
        ),
    ] {
        let r = request(
            &app,
            Method::POST,
            &path,
            HOST,
            Some(origin),
            true,
            Some(&cookie),
            Some(body),
        )
        .await;
        assert_eq!(r.status(), expected);
    }
    let body = reviewed(device, "off", "APPLY");
    let r = request(
        &app,
        Method::POST,
        &path,
        HOST,
        Some(ORIGIN),
        true,
        Some(&cookie),
        Some(body.clone()),
    )
    .await;
    assert_eq!(r.status(), StatusCode::OK);
    let r = request(
        &app,
        Method::POST,
        &path,
        HOST,
        Some(ORIGIN),
        true,
        Some(&cookie),
        Some(body),
    )
    .await;
    assert_eq!(r.status(), StatusCode::CONFLICT);
    let rows = store.devices(account).await.unwrap();
    let row = rows.iter().find(|row| row.1 == "desktop").unwrap();
    assert!(!row.5);
    assert_eq!(row.6, "off");
    let path = format!("/api/accounts/{account}/devices");
    for (confirmation, expected) in [
        ("APPLY", StatusCode::BAD_REQUEST),
        ("RESET DEVICES", StatusCode::OK),
    ] {
        let r = request(
            &app,
            Method::POST,
            &path,
            HOST,
            Some(ORIGIN),
            true,
            Some(&cookie),
            Some(json!({"confirmation":confirmation})),
        )
        .await;
        assert_eq!(r.status(), expected);
    }
    let rows = store.devices(account).await.unwrap();
    assert!(rows.iter().all(|row| row.3.is_none() && !row.5));
    store.close().await;
}

#[test]
fn operator_can_sign_in_with_a_chosen_password() {
    const PASSWORD: &str = "Chosen@Pass1";
    let auth = Auth::new(ORIGIN, PASSWORD).unwrap();
    let headers = axum::http::HeaderMap::new();
    assert!(auth.login(&headers, PASSWORD).is_ok());
    for wrong in ["", "chosen@pass1", "Chosen@Pass", "Chosen@Pass1 ", KEY] {
        assert_eq!(
            auth.login(&headers, wrong).unwrap_err(),
            StatusCode::UNAUTHORIZED
        );
    }
    assert!(Auth::new(ORIGIN, "Chosen@Pass").is_err());
    assert!(Auth::new(ORIGIN, &"a".repeat(1025)).is_err());
    assert!(Auth::new(ORIGIN, "Chosen\tPass12").is_err());
}

#[tokio::test]
async fn bad_login_is_rate_limited_and_http_requires_loopback() {
    assert!(Auth::new("http://example.test", KEY).is_err());
    assert!(Auth::new("https://example.test/admin", KEY).is_err());
    assert!(Auth::new("http://127.0.0.1:6770", KEY).is_ok());
    assert!(Auth::new(ORIGIN, "short").is_err());
    let (_dir, store, _, app) = fixture().await;
    for _ in 0..10 {
        let r = request(
            &app,
            Method::POST,
            "/api/login",
            HOST,
            Some(ORIGIN),
            true,
            None,
            Some(json!({"key":"wrong"})),
        )
        .await;
        assert_eq!(r.status(), StatusCode::UNAUTHORIZED);
    }
    let r = request(
        &app,
        Method::POST,
        "/api/login",
        HOST,
        Some(ORIGIN),
        true,
        None,
        Some(json!({"key":KEY})),
    )
    .await;
    assert_eq!(r.status(), StatusCode::TOO_MANY_REQUESTS);
    store.close().await;
}
