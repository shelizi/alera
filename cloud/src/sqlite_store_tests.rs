use super::*;
use crate::{
    auth::{RelayGrantInput, TokenService},
    mcp_relay::McpRelay,
    mcp_websocket,
    signing::LocalEd25519Signer,
};
use futures_util::StreamExt;
use std::sync::Arc;
use tokio::net::TcpListener;
use tokio_tungstenite::{
    connect_async,
    tungstenite::{client::IntoClientRequest, Message},
};

async fn provision(store: &SqliteStore) -> Uuid {
    let account = Uuid::new_v4();
    store
        .create_account(account, "fixture@example.test")
        .await
        .unwrap();
    store
        .link_identity(account, "github", "verified-subject")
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
    account
}
fn peer(account: Uuid, role: Role) -> PeerIdentity {
    let runtime_key = URL_SAFE_NO_PAD.encode([2; 32]);
    PeerIdentity {
        account,
        runtime: "runtime".into(),
        client: if role == Role::Runtime {
            "runtime"
        } else {
            "mobile"
        }
        .into(),
        role,
        proven: false,
        key_version: 1,
        client_key: if role == Role::Runtime {
            runtime_key.clone()
        } else {
            URL_SAFE_NO_PAD.encode([3; 32])
        },
        runtime_key,
        jti: Uuid::new_v4().to_string(),
        expires: Utc::now().timestamp() + 120,
    }
}
fn runtime(p: &PeerIdentity) -> RuntimeIdentity {
    RuntimeIdentity {
        account: p.account,
        runtime: p.runtime.clone(),
        key_version: p.key_version,
        public_key: p.client_key.clone(),
        expires: p.expires,
    }
}
async fn enable(store: &SqliteStore, account: Uuid) {
    store
        .set_policy(account, Role::Runtime, "runtime", true, McpAccess::Read)
        .await
        .unwrap();
    store
        .set_policy(account, Role::Mobile, "mobile", true, McpAccess::Off)
        .await
        .unwrap();
}

#[tokio::test]
async fn sqlite_policy_foreign_keys_identity_and_rotation() {
    let temp = tempfile::tempdir().unwrap();
    let store = SqliteStore::open(&temp.path().join("private.sqlite"))
        .await
        .unwrap();
    let account = provision(&store).await;
    let runtime_peer = peer(account, Role::Runtime);
    let mobile_peer = peer(account, Role::Mobile);
    let mode: String = sqlx::query_scalar("PRAGMA journal_mode")
        .fetch_one(&store.pool)
        .await
        .unwrap();
    let sync: i32 = sqlx::query_scalar("PRAGMA synchronous")
        .fetch_one(&store.pool)
        .await
        .unwrap();
    let fk: i32 = sqlx::query_scalar("PRAGMA foreign_keys")
        .fetch_one(&store.pool)
        .await
        .unwrap();
    assert_eq!(mode, "wal");
    assert_eq!(sync, 2);
    assert_eq!(fk, 1);
    assert_eq!(
        store.authorize(&runtime(&runtime_peer)).await.unwrap(),
        None
    );
    assert!(!store.authorize_client(&mobile_peer).await.unwrap());
    assert!(!store
        .admit_lease(&runtime_peer, McpAccess::Read)
        .await
        .unwrap());
    enable(&store, account).await;
    assert_eq!(
        store.authorize(&runtime(&runtime_peer)).await.unwrap(),
        Some(McpAccess::Read)
    );
    assert!(store.authorize_client(&mobile_peer).await.unwrap());
    let other = Uuid::new_v4();
    store
        .create_account(other, "other@example.test")
        .await
        .unwrap();
    assert!(store
        .link_identity(other, "github", "verified-subject")
        .await
        .is_err());
    assert!(store
        .enroll(other, Role::Runtime, "runtime", "Other", &[2; 32], 1)
        .await
        .is_err());
    assert!(store
        .enroll(
            Uuid::new_v4(),
            Role::Mobile,
            "missing",
            "Missing",
            &[3; 32],
            1
        )
        .await
        .is_err());
    assert!(store
        .enroll(account, Role::Mobile, "mobile", "Duplicate", &[4; 32], 2)
        .await
        .is_err());
    assert!(store
        .enroll(account, Role::Mobile, "~mcp", "Reserved", &[4; 32], 2)
        .await
        .is_err());
    assert!(!store
        .authorize_client(&peer(other, Role::Mobile))
        .await
        .unwrap());
    let mut forged = mobile_peer.clone();
    forged.runtime_key = URL_SAFE_NO_PAD.encode([9; 32]);
    assert!(!store.authorize_client(&forged).await.unwrap());
    assert!(matches!(
        store
            .rotate_key(account, Role::Runtime, "runtime", &[9; 32], 1)
            .await,
        Err(StoreError::KeyConflict)
    ));
    store
        .rotate_key(account, Role::Runtime, "runtime", &[2; 32], 1)
        .await
        .unwrap();
    store
        .rotate_key(account, Role::Runtime, "runtime", &[9; 32], 2)
        .await
        .unwrap();
    assert_eq!(
        store.authorize(&runtime(&runtime_peer)).await.unwrap(),
        None
    );
    assert!(!store.authorize_client(&mobile_peer).await.unwrap());
    assert!(matches!(
        store
            .rotate_key(account, Role::Runtime, "runtime", &[2; 32], 1)
            .await,
        Err(StoreError::KeyConflict)
    ));
    let mut newer = runtime_peer.clone();
    newer.client_key = URL_SAFE_NO_PAD.encode([9; 32]);
    newer.runtime_key = newer.client_key.clone();
    newer.key_version = 2;
    assert_eq!(
        store.authorize(&runtime(&newer)).await.unwrap(),
        Some(McpAccess::Read)
    );
    let mut mobile = mobile_peer;
    mobile.runtime_key = newer.runtime_key.clone();
    assert!(store.authorize_client(&mobile).await.unwrap());
    store
        .revoke_device(account, Role::Mobile, "mobile")
        .await
        .unwrap();
    assert!(!store.authorize_client(&mobile).await.unwrap());
    assert!(store
        .rotate_key(account, Role::Mobile, "mobile", &[3; 32], 2)
        .await
        .is_err());
    assert!(store
        .set_policy(account, Role::Mobile, "mobile", true, McpAccess::Off)
        .await
        .is_err());
    store.revoke_account(account).await.unwrap();
    assert_eq!(store.authorize(&runtime(&newer)).await.unwrap(), None);
    assert!(store
        .enroll(account, Role::Mobile, "another", "Another", &[3; 32], 1)
        .await
        .is_err());
    store.close().await;
}

#[tokio::test]
async fn sqlite_concurrent_replay_and_revocation_survive_reopening() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("private.sqlite");
    let a = SqliteStore::open(&path).await.unwrap();
    let account = provision(&a).await;
    enable(&a, account).await;
    let b = SqliteStore::open(&path).await.unwrap();
    let p = peer(account, Role::Runtime);
    let (first, second) = tokio::join!(
        a.admit_lease(&p, McpAccess::Read),
        b.admit_lease(&p, McpAccess::Read)
    );
    assert_ne!(first.unwrap(), second.unwrap());
    let mobile = peer(account, Role::Mobile);
    assert!(a.admit_lease(&mobile, McpAccess::Off).await.unwrap());
    a.revoke_device(account, Role::Mobile, "mobile")
        .await
        .unwrap();
    a.close().await;
    b.close().await;
    let reopened = SqliteStore::open(&path).await.unwrap();
    assert_eq!(
        reopened.authorize(&runtime(&p)).await.unwrap(),
        Some(McpAccess::Read)
    );
    assert!(!reopened.admit_lease(&p, McpAccess::Read).await.unwrap());
    assert!(!reopened.authorize_client(&mobile).await.unwrap());
    let mut new = p.clone();
    new.jti = Uuid::new_v4().to_string();
    assert!(reopened.admit_lease(&new, McpAccess::Read).await.unwrap());
    // A denied policy check does not consume the grant.
    let mut fresh = new;
    fresh.jti = Uuid::new_v4().to_string();
    assert!(!reopened.admit_lease(&fresh, McpAccess::Full).await.unwrap());
    assert!(reopened.admit_lease(&fresh, McpAccess::Read).await.unwrap());
    reopened.close().await;
}

#[tokio::test]
async fn sqlite_websocket_admission_uses_live_policy_and_persistent_replay() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("private.sqlite");
    let store = SqliteStore::open(&path).await.unwrap();
    let account = provision(&store).await;
    enable(&store, account).await;
    let tokens = TokenService::new(
        Arc::new(
            LocalEd25519Signer::from_seed_b64url(
                "fixture".into(),
                &URL_SAFE_NO_PAD.encode([9; 32]),
            )
            .unwrap(),
        ),
        "https://issuer.example".into(),
        "alera-cloud".into(),
    );
    let key = URL_SAFE_NO_PAD.encode([2; 32]);
    // MCP clients may reach this computer, so it has to have proven its key.
    let token = tokens
        .issue_proven_relay_grant(RelayGrantInput {
            account_id: account,
            runtime_id: "runtime",
            client_id: "runtime",
            role: "runtime",
            key_version: 1,
            client_public_key: &key,
            runtime_public_key: &key,
        })
        .await
        .unwrap();
    let start = |store: SqliteStore, tokens: TokenService| async move {
        let relay = McpRelay::new(tokens);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("ws://{}/v1/relay/runtime", listener.local_addr().unwrap());
        let app = mcp_websocket::router(relay.clone(), Arc::new(store));
        let task = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        (relay, origin, task)
    };
    let connect = |origin: String, token: String| async move {
        let mut req = origin.into_client_request().unwrap();
        req.headers_mut()
            .insert("authorization", format!("Bearer {token}").parse().unwrap());
        connect_async(req).await
    };
    let (relay, origin, task) = start(store.clone(), tokens.clone()).await;
    let (mut ws, _) = connect(origin, token.clone()).await.unwrap();
    tokio::time::timeout(Duration::from_secs(3), async {
        while relay.test_connection_id(account, "runtime").is_none() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    ws.close(None).await.unwrap();
    drop(ws);
    task.abort();
    store.close().await;
    let store = SqliteStore::open(&path).await.unwrap();
    let (relay, origin, task) = start(store.clone(), tokens.clone()).await;
    let (mut replay, _) = connect(origin.clone(), token).await.unwrap();
    let message = tokio::time::timeout(Duration::from_secs(3), replay.next())
        .await
        .unwrap();
    assert!(matches!(
        message,
        Some(Ok(Message::Close(_))) | Some(Err(_)) | None
    ));
    assert!(relay.test_connection_id(account, "runtime").is_none());
    let fresh = tokens
        .issue_proven_relay_grant(RelayGrantInput {
            account_id: account,
            runtime_id: "runtime",
            client_id: "runtime",
            role: "runtime",
            key_version: 1,
            client_public_key: &key,
            runtime_public_key: &key,
        })
        .await
        .unwrap();
    let (mut ws, _) = connect(origin.clone(), fresh.clone()).await.unwrap();
    tokio::time::timeout(Duration::from_secs(3), async {
        while relay.test_connection_id(account, "runtime").is_none() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    store
        .revoke_device(account, Role::Runtime, "runtime")
        .await
        .unwrap();
    let message = tokio::time::timeout(Duration::from_secs(8), ws.next())
        .await
        .unwrap();
    assert!(matches!(
        message,
        Some(Ok(Message::Close(_))) | Some(Err(_)) | None
    ));
    assert!(connect(origin, fresh).await.is_err());
    task.abort();
    store.close().await;
}
