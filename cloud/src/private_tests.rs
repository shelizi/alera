use super::*;
use crate::{mcp_relay::RuntimeIdentity, mcp_websocket::RuntimeAuthorizer};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};

#[test]
fn private_secret_sources_fail_closed_and_allow_unconfigured_providers() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("secret");
    std::fs::write(&path, "fixture-secret\r\n").unwrap();
    assert_eq!(
        secret_from_sources("FIXTURE", None, Some(&path))
            .unwrap()
            .as_deref(),
        Some("fixture-secret")
    );
    assert_eq!(
        secret_from_sources("FIXTURE", Some("legacy-secret".into()), None)
            .unwrap()
            .as_deref(),
        Some("legacy-secret")
    );
    assert_eq!(
        secret_from_sources("FIXTURE", Some(String::new()), Some(Path::new(""))).unwrap(),
        None
    );
    let error = secret_from_sources("FIXTURE", Some("conflicting-secret".into()), Some(&path))
        .unwrap_err()
        .to_string();
    assert!(error.contains("not both"));
    assert!(!error.contains("conflicting-secret"));
    assert!(!error.contains("fixture-secret"));
    assert!(secret_from_sources("FIXTURE", None, Some(dir.path())).is_err());
    assert!(secret_from_sources("FIXTURE", None, Some(&dir.path().join("missing"))).is_err());
    for contents in ["", "  ", "two\nlines", "nul\0byte"] {
        std::fs::write(&path, contents).unwrap();
        assert!(secret_from_sources("FIXTURE", None, Some(&path)).is_err());
    }
    std::fs::write(&path, vec![b'x'; 8193]).unwrap();
    assert!(secret_from_sources("FIXTURE", None, Some(&path)).is_err());
    std::fs::write(&path, [0xff]).unwrap();
    assert!(secret_from_sources("FIXTURE", None, Some(&path)).is_err());
}

#[test]
fn private_origin_requires_https_except_loopback_and_derives_relay() {
    let (issuer, relay) = public_urls("https://private.example.test:8443").unwrap();
    assert_eq!(issuer, "https://private.example.test:8443");
    assert_eq!(relay.as_str(), "wss://private.example.test:8443/v1/relay");
    for url in [
        "http://127.0.0.1:6769",
        "http://[::1]:6769",
        "http://localhost:6769",
    ] {
        assert_eq!(public_urls(url).unwrap().1.scheme(), "ws");
    }
    for url in [
        "http://192.168.1.10:6769",
        "http://example.test",
        "https://example.test/api",
        "https://user@example.test",
        "https://example.test/?token=x",
        "https://example.test/#x",
    ] {
        assert!(public_urls(url).is_err(), "{url}");
    }
}

#[tokio::test]
async fn private_init_refuses_existing_file_and_unrelated_database() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("private.sqlite");
    assert!(existing_store(&path).await.is_err());
    init(&path).await.unwrap();
    let store = existing_store(&path).await.unwrap();
    store.close().await;
    assert!(init(&path).await.is_err());
    let other = dir.path().join("other.sqlite");
    let mut conn = SqliteConnection::connect_with(
        &SqliteConnectOptions::new()
            .filename(&other)
            .create_if_missing(true),
    )
    .await
    .unwrap();
    sqlx::query("CREATE TABLE unrelated(id INTEGER PRIMARY KEY)")
        .execute(&mut conn)
        .await
        .unwrap();
    conn.close().await.unwrap();
    assert!(existing_store(&other).await.is_err());
    assert!(init(&other).await.is_err());
    let mut conn = SqliteConnection::connect_with(&SqliteConnectOptions::new().filename(&other))
        .await
        .unwrap();
    let tables: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sqlite_master WHERE type='table'")
        .fetch_one(&mut conn)
        .await
        .unwrap();
    assert_eq!(tables, 1);
}

fn args(values: &[&str]) -> Vec<String> {
    values.iter().map(|s| s.to_string()).collect()
}

#[tokio::test]
async fn private_admin_atomic_identity_policy_and_revocation() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("private.sqlite");
    init(&path).await.unwrap();
    let store = existing_store(&path).await.unwrap();
    let added = admin(
        &store,
        &args(&["account-add", "owner@example.test", "github", "123456"]),
    )
    .await
    .unwrap();
    let id = added["accountId"].as_str().unwrap();
    assert!(admin(
        &store,
        &args(&["account-add", "duplicate@example.test", "github", "123456"])
    )
    .await
    .is_err());
    let accounts = admin(&store, &args(&["accounts"])).await.unwrap();
    assert_eq!(accounts.as_array().unwrap().len(), 1);
    assert!(admin(
        &store,
        &args(&["account-link", id, "google", "owner-subject"])
    )
    .await
    .is_ok());
    let account = account_id(id).unwrap();
    store
        .enroll(account, Role::Runtime, "runtime", "Runtime", &[2; 32], 1)
        .await
        .unwrap();
    store
        .enroll(account, Role::Mobile, "mobile", "Mobile", &[3; 32], 1)
        .await
        .unwrap();
    let devices = admin(&store, &args(&["devices", id])).await.unwrap();
    assert_eq!(devices.as_array().unwrap().len(), 2);
    assert_eq!(
        devices[1]["keyFingerprintSha256"],
        hex::encode(Sha256::digest([2; 32]))
    );
    assert_eq!(devices[1]["relayEnabled"], false);
    assert!(admin(
        &store,
        &args(&["device-policy", id, "mobile", "mobile", "full"])
    )
    .await
    .is_err());
    assert!(admin(
        &store,
        &args(&["device-policy", id, "runtime", "runtime", "read"])
    )
    .await
    .is_ok());
    let identity = RuntimeIdentity {
        account,
        runtime: "runtime".into(),
        key_version: 1,
        public_key: URL_SAFE_NO_PAD.encode([2; 32]),
        expires: chrono::Utc::now().timestamp() + 120,
    };
    assert_eq!(
        store.authorize(&identity).await.unwrap(),
        Some(McpAccess::Read)
    );
    assert!(
        admin(&store, &args(&["device-revoke", id, "runtime", "runtime"]))
            .await
            .is_ok()
    );
    assert_eq!(store.authorize(&identity).await.unwrap(), None);
    assert!(admin(
        &store,
        &args(&["device-policy", id, "runtime", "runtime", "read"])
    )
    .await
    .is_err());
    assert!(admin(&store, &args(&["account-revoke", id])).await.is_ok());
    assert!(
        admin(&store, &args(&["account-link", id, "github", "other"]))
            .await
            .is_err()
    );
    store.close().await;
}
