use super::*;
use crate::{
    api_models::ClientKind,
    auth::{sqlite::SqliteAuth, TokenService},
    mobile_relay::Role,
    oauth::OAuthProviderRegistry,
    signing::LocalEd25519Signer,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use sha2::{Digest, Sha256};
use std::sync::Arc;
use uuid::Uuid;

async fn setup() -> (tempfile::TempDir, SqliteStore, SqliteAuth, Uuid) {
    let dir = tempfile::tempdir().unwrap();
    let store = SqliteStore::open(&dir.path().join("private.sqlite"))
        .await
        .unwrap();
    let account = Uuid::new_v4();
    store
        .create_account(account, "fixture@example.test")
        .await
        .unwrap();
    store
        .enroll(account, Role::Runtime, "runtime", "Fixture", &[2; 32], 1)
        .await
        .unwrap();
    let tokens = TokenService::new(
        Arc::new(
            LocalEd25519Signer::from_seed_b64url(
                "fixture".into(),
                &URL_SAFE_NO_PAD.encode([9; 32]),
            )
            .unwrap(),
        ),
        "https://fixture.example".into(),
        "alera-cloud".into(),
    );
    let auth = SqliteAuth::new(store.clone(), tokens, OAuthProviderRegistry::new(vec![]));
    (dir, store, auth, account)
}
async fn family(store: &SqliteStore, refresh: &str) -> String {
    sqlx::query_scalar("SELECT family_id FROM refresh_tokens WHERE token_hash=?")
        .bind(Sha256::digest(refresh.as_bytes()).to_vec())
        .fetch_one(store.pool())
        .await
        .unwrap()
}
async fn count(store: &SqliteStore, family: &str) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM refresh_tokens WHERE family_id=?")
        .bind(family)
        .fetch_one(store.pool())
        .await
        .unwrap()
}

#[tokio::test]
async fn private_retention_preserves_live_replay_and_retires_then_purges_dead_families() {
    let (_dir, store, auth, account) = setup().await;
    let now = Utc::now().timestamp();
    let old = auth
        .create_session(account, "runtime", ClientKind::Runtime)
        .await
        .unwrap();
    let current = auth.rotate(&old.refresh_token).await.unwrap();
    let live = family(&store, &old.refresh_token).await;
    // Simulate a used token whose individual idle expiry has long passed.
    sqlx::query("UPDATE refresh_tokens SET issued_at=?, inactivity_expires_at=? WHERE family_id=? AND used_at IS NOT NULL")
        .bind(now-100*86400).bind(now-70*86400).bind(&live).execute(store.pool()).await.unwrap();

    let idle = auth
        .create_session(account, "runtime", ClientKind::Runtime)
        .await
        .unwrap();
    let idle_id = family(&store, &idle.refresh_token).await;
    sqlx::query("UPDATE refresh_tokens SET issued_at=?, inactivity_expires_at=? WHERE family_id=?")
        .bind(now - 40 * 86400)
        .bind(now - 10 * 86400)
        .bind(&idle_id)
        .execute(store.pool())
        .await
        .unwrap();

    let dead = auth
        .create_session(account, "runtime", ClientKind::Runtime)
        .await
        .unwrap();
    let dead_next = auth.rotate(&dead.refresh_token).await.unwrap();
    let dead_id = family(&store, &dead_next.refresh_token).await;
    auth.revoke_refresh(&dead_next.refresh_token).await.unwrap();
    sqlx::query("UPDATE refresh_token_families SET revoked_at=? WHERE id=?")
        .bind(now - RETENTION_SECONDS - 1)
        .bind(&dead_id)
        .execute(store.pool())
        .await
        .unwrap();

    let recent = auth
        .create_session(account, "runtime", ClientKind::Runtime)
        .await
        .unwrap();
    let recent_id = family(&store, &recent.refresh_token).await;
    auth.revoke_refresh(&recent.refresh_token).await.unwrap();

    let report = run_once(&store, now).await.unwrap();
    assert_eq!(report.retired_families, 1);
    assert_eq!(report.removed_tokens, 2);
    assert_eq!(report.removed_families, 1);
    assert_eq!(count(&store, &dead_id).await, 0);
    assert_eq!(count(&store, &idle_id).await, 1);
    assert_eq!(count(&store, &recent_id).await, 1);
    assert_eq!(count(&store, &live).await, 2);
    let retired: Option<i64> =
        sqlx::query_scalar("SELECT revoked_at FROM refresh_token_families WHERE id=?")
            .bind(&idle_id)
            .fetch_one(store.pool())
            .await
            .unwrap();
    assert_eq!(retired, Some(now));
    assert!(auth.rotate(&idle.refresh_token).await.is_err());
    // Replay of the expired used token still revokes its live family.
    assert!(matches!(
        auth.rotate(&old.refresh_token).await,
        Err(crate::error::ApiError::Request {
            code: "refresh_token_reuse",
            ..
        })
    ));
    assert!(auth.rotate(&current.refresh_token).await.is_err());
    let after = run_once(&store, now + RETENTION_SECONDS + 60)
        .await
        .unwrap();
    assert_eq!(after.removed_families, 3);
    let devices: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM relay_devices")
        .fetch_one(store.pool())
        .await
        .unwrap();
    let accounts: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM accounts")
        .fetch_one(store.pool())
        .await
        .unwrap();
    assert_eq!((accounts, devices), (1, 1));
    store.close().await;
}

#[tokio::test]
async fn private_retention_batches_expired_rows_and_preserves_live_grants_and_enrollment() {
    let (_dir, store, auth, account) = setup().await;
    let now = Utc::now().timestamp();
    let session = auth
        .create_session(account, "runtime", ClientKind::Runtime)
        .await
        .unwrap();
    let id = family(&store, &session.refresh_token).await;
    let mut tx = store.pool().begin().await.unwrap();
    for n in 0..(BATCH * 2 + 1) {
        sqlx::query("INSERT INTO relay_used_grants(jti,expires_at) VALUES(?,?)")
            .bind(format!("expired-{n}"))
            .bind(now - 1)
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    sqlx::query("INSERT INTO relay_used_grants(jti,expires_at) VALUES('live',?)")
        .bind(now + 120)
        .execute(&mut *tx)
        .await
        .unwrap();
    for (jti, expiry) in [("expired", now - 1), ("live", now + 120)] {
        sqlx::query("INSERT INTO relay_issued_grants(jti,family_id,runtime_id,expires_at) VALUES(?,?,'runtime',?)")
            .bind(jti).bind(&id).bind(expiry).execute(&mut *tx).await.unwrap();
    }
    for (hash, expiry) in [([1_u8; 32], now - 1), ([2_u8; 32], now + 120)] {
        sqlx::query("INSERT INTO mobile_enrollments(code_hash,family_id,runtime_id,runtime_key_version,device_id,created_at,expires_at) VALUES(?,?,'runtime',1,'phone',?,?)")
            .bind(hash.to_vec()).bind(&id).bind(now-300).bind(expiry).execute(&mut *tx).await.unwrap();
        sqlx::query("INSERT INTO auth_transactions(id,state_hash,provider,redirect_uri,code_challenge,nonce,client_id,client_kind,device_name,created_at,expires_at) VALUES(?,?,'github','http://127.0.0.1:1/callback/github','fixture',NULL,'runtime','runtime','Fixture',?,?)")
            .bind(format!("tx-{}",hash[0])).bind(hash.to_vec()).bind(now-300).bind(expiry).execute(&mut *tx).await.unwrap();
    }
    tx.commit().await.unwrap();
    let a = run_once(&store, now).await.unwrap();
    assert_eq!(a.used_grants, BATCH as u64);
    assert_eq!((a.transactions, a.enrollments, a.issued_grants), (1, 1, 1));
    assert_eq!(
        run_once(&store, now).await.unwrap().used_grants,
        BATCH as u64
    );
    assert_eq!(run_once(&store, now).await.unwrap().used_grants, 1);
    assert_eq!(run_once(&store, now).await.unwrap(), Cleanup::default());
    let used: Vec<String> = sqlx::query_scalar("SELECT jti FROM relay_used_grants")
        .fetch_all(store.pool())
        .await
        .unwrap();
    let issued: Vec<String> = sqlx::query_scalar("SELECT jti FROM relay_issued_grants")
        .fetch_all(store.pool())
        .await
        .unwrap();
    let enrollment: Vec<Vec<u8>> = sqlx::query_scalar("SELECT code_hash FROM mobile_enrollments")
        .fetch_all(store.pool())
        .await
        .unwrap();
    let transactions: Vec<String> = sqlx::query_scalar("SELECT id FROM auth_transactions")
        .fetch_all(store.pool())
        .await
        .unwrap();
    assert_eq!(used, vec!["live"]);
    assert_eq!(issued, vec!["live"]);
    assert_eq!(enrollment, vec![vec![2; 32]]);
    assert_eq!(transactions, vec!["tx-2"]);
    assert_eq!(count(&store, &id).await, 1);
    store.close().await;
}
