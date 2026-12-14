use super::*;
use crate::{mcp_relay::McpAccess, mobile_relay::Role, sqlite_store::SqliteStore};
use std::io::Cursor;

async fn fixture() -> (tempfile::TempDir, SqliteStore, Uuid) {
    let directory = tempfile::tempdir().unwrap();
    let store = SqliteStore::open(&directory.path().join("fixture.sqlite"))
        .await
        .unwrap();
    let account = Uuid::new_v4();
    store
        .create_account(account, "fixture@example.test")
        .await
        .unwrap();
    store
        .enroll(account, Role::Runtime, "runtime", "Runtime", &[2; 32], 1)
        .await
        .unwrap();
    store
        .enroll(account, Role::Mobile, "mobile", "Mobile", &[3; 32], 1)
        .await
        .unwrap();
    (directory, store, account)
}

async fn interact(store: &SqliteStore, input: &str) -> String {
    let mut output = Vec::new();
    console(store, &mut Cursor::new(input.as_bytes()), &mut output)
        .await
        .unwrap();
    String::from_utf8(output).unwrap()
}

#[tokio::test]
async fn overview_reports_authorization_state_and_not_socket_count() {
    let (_directory, store, account) = fixture().await;
    store
        .set_policy(account, Role::Runtime, "runtime", true, McpAccess::Read)
        .await
        .unwrap();
    sqlx::query("INSERT INTO refresh_token_families(id,account_id,client_kind,client_id,authenticated_at,created_at,last_used_at,absolute_expires_at) VALUES('family',?,'runtime','runtime',1,1,1,200)")
        .bind(account.to_string()).execute(store.pool()).await.unwrap();
    sqlx::query("INSERT INTO refresh_tokens(id,family_id,token_hash,issued_at,inactivity_expires_at) VALUES('token','family',zeroblob(32),1,150)")
        .execute(store.pool()).await.unwrap();
    let overview = store.overview(100).await.unwrap();
    assert_eq!(overview.accounts, 1);
    assert_eq!(overview.active_accounts, 1);
    assert_eq!(overview.runtimes, 1);
    assert_eq!(overview.mobiles, 1);
    assert_eq!(overview.relay_enabled_devices, 1);
    assert_eq!(overview.devices_awaiting_approval_or_disabled, 1);
    assert_eq!(overview.mcp_read_runtimes, 1);
    assert_eq!(overview.live_login_families, 1);
    assert_eq!(store.overview(151).await.unwrap().live_login_families, 0);
    let serialized = serde_json::to_value(overview).unwrap();
    assert!(serialized.get("liveWebSocketCount").is_none());
    assert!(!serialized.to_string().contains("fixture@example.test"));
    store.revoke_account(account).await.unwrap();
    let overview = store.overview(100).await.unwrap();
    assert_eq!(overview.active_accounts, 0);
    assert_eq!(overview.revoked_devices, 2);
    assert_eq!(overview.relay_enabled_devices, 0);
    assert_eq!(overview.live_login_families, 0);
    store.close().await;
}

#[tokio::test]
async fn reviewed_policy_rejects_stale_key_and_policy_and_revoked_account() {
    let (_directory, store, account) = fixture().await;
    let reviewed = store.devices(account).await.unwrap().remove(1);
    assert_eq!(reviewed.0, "runtime");
    store
        .set_reviewed_policy(account, &reviewed, true, McpAccess::Read)
        .await
        .unwrap();
    assert!(store
        .set_reviewed_policy(account, &reviewed, true, McpAccess::Full)
        .await
        .is_err());
    let refreshed = store.devices(account).await.unwrap().remove(1);
    sqlx::query("UPDATE relay_devices SET public_key=?,key_version=2,relay_enabled=0,mcp_access='off' WHERE account_id=? AND kind='runtime' AND id='runtime'")
        .bind(vec![4u8; 32]).bind(account.to_string()).execute(store.pool()).await.unwrap();
    assert!(store
        .set_reviewed_policy(account, &refreshed, true, McpAccess::Full)
        .await
        .is_err());
    let refreshed = store.devices(account).await.unwrap().remove(1);
    assert!(!refreshed.5);
    assert_eq!(refreshed.6, "off");
    store.revoke_account(account).await.unwrap();
    assert!(store
        .set_reviewed_policy(account, &refreshed, true, McpAccess::Read)
        .await
        .is_err());
    store.close().await;
}

#[tokio::test]
async fn console_requires_exact_confirmation_and_rejects_mobile_mcp() {
    let (_directory, store, account) = fixture().await;
    let cancelled = interact(&store, "2\n1\n2\nfull\nAPPLY\n0\n").await;
    assert!(cancelled.contains("APPROVE FULL"));
    assert!(!store.devices(account).await.unwrap()[1].5);
    let eof = interact(&store, "2\n1\n2\nrelay\n").await;
    assert!(eof.contains("Type APPLY"));
    assert!(!store.devices(account).await.unwrap()[1].5);
    let mobile = interact(&store, "2\n1\n1\nfull\n0\n").await;
    assert!(mobile.contains("Mobile devices cannot receive MCP policy"));
    assert!(!store.devices(account).await.unwrap()[0].5);
    let approved = interact(&store, "2\n1\n2\nfull\nAPPROVE FULL\n0\n").await;
    assert!(approved.contains("Updated"));
    let devices = store.devices(account).await.unwrap();
    assert!(devices[1].5);
    assert_eq!(devices[1].6, "full");
    assert!(!devices[0].5);
    store.close().await;
}

#[tokio::test]
async fn console_revocation_is_confirmed_and_irreversible() {
    let (_directory, store, account) = fixture().await;
    interact(&store, "2\n1\n2\nr\nno\n0\n").await;
    assert!(store.devices(account).await.unwrap()[1].7.is_none());
    interact(&store, "2\n1\n2\nr\nREVOKE DEVICE\n0\n").await;
    assert!(store.devices(account).await.unwrap()[1].7.is_some());
    interact(&store, "2\n1\nr\nREVOKE ACCOUNT\n0\n").await;
    assert!(store.accounts().await.unwrap()[0].2.is_some());
    let view = interact(&store, "2\n1\n0\n").await;
    assert!(view.contains("Account revoked; read-only view"));
    store.close().await;
}

#[tokio::test]
async fn health_probe_only_accepts_expected_loopback_response() {
    use axum::{routing::get, Json, Router};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let app = Router::new().route(
        "/health",
        get(|| async { Json(json!({"status":"ok","storage":"sqlite"})) }),
    );
    let task = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    assert_eq!(
        health_probe(address, DatabaseDriver::Sqlite).await,
        "healthyEndpoint"
    );
    assert_eq!(
        health_probe(address, DatabaseDriver::Postgres).await,
        "unexpectedResponse"
    );
    assert_eq!(
        health_probe("192.0.2.1:6769".parse().unwrap(), DatabaseDriver::Sqlite).await,
        "invalidLoopbackBind"
    );
    task.abort();
    let _ = task.await;
}

#[test]
fn prompt_and_selection_reject_invalid_or_oversized_input() {
    assert_eq!(selected_index("0", 2), None);
    assert_eq!(selected_index("3", 2), None);
    assert_eq!(selected_index("2", 2), Some(1));
    let input = "a".repeat(1026);
    assert!(prompt(&mut Cursor::new(input.as_bytes()), &mut Vec::new(), "").is_err());
}
