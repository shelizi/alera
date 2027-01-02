use super::*;
use crate::{
    api_models::ClientKind,
    auth::{private_postgres::PrivatePostgresAuth, sqlite::SqliteAuth, TokenService},
    local_credentials,
    mcp_relay::McpAccess,
    mobile_relay::Role,
    oauth::OAuthProviderRegistry,
    signing::LocalEd25519Signer,
    sqlite_store::SqliteStore,
};
use axum::http::HeaderMap;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use std::sync::Arc;
use uuid::Uuid;

#[tokio::test]
async fn live_preflight_counts_source_and_refuses_missing_nonempty_or_dirty_target(
) -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let source_path = dir.path().join("source.sqlite");
    let target_path = dir.path().join("target.sqlite");
    let missing = dir.path().join("missing.sqlite");
    let source = SqliteStore::open(&source_path).await?;
    let account = Uuid::new_v4();
    source
        .create_account(account, "preflight@example.test")
        .await?;
    source
        .enroll(account, Role::Runtime, "pc", "PC", &[2; 32], 1)
        .await?;
    let inventory = source.migration_inventory().await?;
    assert_eq!(inventory.rows.len(), 9);
    assert_eq!(inventory.discarded.len(), 10);
    assert_eq!(inventory.rows["accounts"], 1);
    assert_eq!(inventory.rows["relay_devices"], 1);
    assert_eq!(inventory.discarded["refresh_token_families"], 0);
    assert!(inspect_sqlite_target(&missing).await.is_err());
    assert!(!missing.exists());
    let target = SqliteStore::open(&target_path).await?;
    target.close().await;
    let before = std::fs::read(&target_path)?;
    assert!(inspect_sqlite_target(&target_path).await?);
    assert_eq!(before, std::fs::read(&target_path)?);
    let target = SqliteStore::open(&target_path).await?;
    target
        .create_account(Uuid::new_v4(), "occupied@example.test")
        .await?;
    assert!(!inspect_sqlite_target(&target_path).await?);
    sqlx::query("UPDATE _sqlx_migrations SET success=0 WHERE version=1")
        .execute(target.pool())
        .await?;
    assert!(inspect_sqlite_target(&target_path).await.is_err());
    let dirty: bool = sqlx::query_scalar("SELECT success FROM _sqlx_migrations WHERE version=1")
        .fetch_one(target.pool())
        .await?;
    assert!(!dirty);
    let after = source.migration_inventory().await?;
    assert_eq!(inventory.rows, after.rows);
    assert_eq!(inventory.discarded, after.discarded);
    source.close().await;
    target.close().await;
    Ok(())
}

#[tokio::test]
#[ignore = "requires disposable PostgreSQL cluster and empty alera_private_migrate database"]
async fn bidirectional_migration_preserves_persistent_rows_and_requires_new_login(
) -> anyhow::Result<()> {
    let _fixture = local_credentials::LOGIN_FIXTURE_LOCK.lock().await;
    let dir = tempfile::tempdir()?;
    let from_path = dir.path().join("source.sqlite");
    let to_path = dir.path().join("restored.sqlite");
    let source = SqliteStore::open(&from_path).await?;
    let account = local_credentials::add(
        &source,
        "migration@example.test",
        "migration fixture password".into(),
    )
    .await?;
    source
        .link_identity(account, "google", "prelinked-fixture")
        .await?;
    let revoked = Uuid::new_v4();
    source
        .create_account(revoked, "revoked@example.test")
        .await?;
    source
        .enroll(revoked, Role::Runtime, "revoked-pc", "Revoked", &[7; 32], 1)
        .await?;
    source.revoke_account(revoked).await?;
    source
        .enroll(account, Role::Runtime, "migration-pc", "PC", &[2; 32], 3)
        .await?;
    source
        .set_policy(
            account,
            Role::Runtime,
            "migration-pc",
            true,
            McpAccess::Read,
        )
        .await?;
    source
        .enroll(account, Role::Mobile, "pending-phone", "Phone", &[3; 32], 1)
        .await?;
    let signer = Arc::new(LocalEd25519Signer::from_seed_b64url(
        "migration".into(),
        &URL_SAFE_NO_PAD.encode([9u8; 32]),
    )?);
    let tokens = TokenService::new(signer, "https://example.test".into(), "alera-cloud".into());
    let oauth = OAuthProviderRegistry::new(vec![]);
    let auth = SqliteAuth::new(source.clone(), tokens.clone(), oauth.clone());
    let old = auth
        .local_login(
            "migration@example.test",
            "migration fixture password".into(),
            "migration-pc".into(),
            ClientKind::Runtime,
            "PC",
        )
        .await?;
    let mut headers = HeaderMap::new();
    headers.insert(
        "authorization",
        format!("Bearer {}", old.access_token).parse()?,
    );
    assert!(auth.authenticate(&headers, "account:read").await.is_ok());
    let now = chrono::Utc::now().timestamp();
    let doc =
        serde_json::json!({"schemaVersion":1,"shared":{},"desktop":{},"mobile":{}}).to_string();
    let bots =
        serde_json::json!({"schemaVersion":1,"lead":null,"groupChat":{"undo":true}}).to_string();
    sqlx::query("INSERT INTO configuration_revisions(account_id,revision,operation_id,request_hash,document,device_name,client_id,summary,created_at) VALUES(?,?,?,?,?,?,?,?,?)")
        .bind(account.to_string()).bind(1i64).bind(Uuid::new_v4().to_string()).bind("a".repeat(64)).bind(&doc).bind("PC").bind("migration-pc").bind("fixture").bind(now).execute(source.pool()).await?;
    sqlx::query("INSERT INTO bots_configuration_revisions(account_id,revision,operation_id,request_hash,document,device_name,client_id,summary,created_at) VALUES(?,?,?,?,?,?,?,?,?)")
        .bind(account.to_string()).bind(1i64).bind(Uuid::new_v4().to_string()).bind("a".repeat(64)).bind(&bots).bind("PC").bind("migration-pc").bind("fixture").bind(now).execute(source.pool()).await?;
    sqlx::query("INSERT INTO configuration_request_limits(account_id,operation,window_started_at,request_count) VALUES(?,?,?,?)")
        .bind(account.to_string()).bind("read").bind(now).bind(1i64).execute(source.pool()).await?;
    drop(auth);
    source.close().await;
    // Compare file content, not credentials or documents in the test output.
    let before = std::fs::read(&from_path)?;
    let mut url = url::Url::parse(&std::env::var("PRIVATE_TEST_DATABASE_URL")?)?;
    url.set_path("alera_private_migrate");
    let pg = PrivatePostgresStore::init(url.as_str()).await?;
    assert!(inspect_postgres_target(url.as_str()).await?);
    let preview = sqlite_to_postgres(&from_path, &pg, true).await?;
    assert_eq!(preview.rows["accounts"], 2);
    assert_eq!(preview.rows["relay_devices"], 3);
    assert_eq!(preview.rows["configuration_revisions"], 1);
    assert_eq!(preview.rows["bots_configuration_revisions"], 1);
    assert_eq!(preview.discarded["refresh_token_families"], 1);
    assert!(preview.dry_run);
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM accounts")
        .fetch_one(pg.pool())
        .await?;
    assert_eq!(count, 0);
    let actual = sqlite_to_postgres(&from_path, &pg, false).await?;
    assert!(!inspect_postgres_target(url.as_str()).await?);
    assert_eq!(pg.migration_inventory().await?.rows, actual.rows);
    assert_eq!(preview.rows, actual.rows);
    assert_eq!(before, std::fs::read(&from_path)?);
    assert!(sqlite_to_postgres(&from_path, &pg, false).await.is_err());
    let fresh = PrivatePostgresAuth::new(pg.clone(), tokens.clone(), oauth.clone());
    assert!(fresh.authenticate(&headers, "account:read").await.is_err());
    assert!(fresh.rotate(&old.refresh_token).await.is_err());
    let new = fresh
        .local_login(
            "migration@example.test",
            "migration fixture password".into(),
            "migration-pc".into(),
            ClientKind::Runtime,
            "PC",
        )
        .await?;
    let mut new_headers = HeaderMap::new();
    new_headers.insert(
        "authorization",
        format!("Bearer {}", new.access_token).parse()?,
    );
    assert!(fresh
        .authenticate(&new_headers, "account:read")
        .await
        .is_ok());
    let row: (bool, String, Option<i32>) = sqlx::query_as(
        "SELECT relay_enabled,mcp_access,key_version FROM relay_devices WHERE id='migration-pc'",
    )
    .fetch_one(pg.pool())
    .await?;
    assert_eq!(row, (true, "read".into(), Some(3)));
    let dest = SqliteStore::open(&to_path).await?;
    dest.close().await;
    assert!(inspect_sqlite_target(&to_path).await?);
    let roundtrip_preview = postgres_to_sqlite(&pg, &to_path, true).await?;
    assert_eq!(roundtrip_preview.rows, actual.rows);
    let restored = postgres_to_sqlite(&pg, &to_path, false).await?;
    assert!(!inspect_sqlite_target(&to_path).await?);
    assert_eq!(restored.rows, actual.rows);
    assert!(postgres_to_sqlite(&pg, &to_path, false).await.is_err());
    let dest = SqliteStore::open(&to_path).await?;
    let roundtrip = SqliteAuth::new(dest.clone(), tokens, oauth);
    assert!(roundtrip
        .authenticate(&new_headers, "account:read")
        .await
        .is_err());
    assert!(roundtrip.rotate(&new.refresh_token).await.is_err());
    let login = roundtrip
        .local_login(
            "migration@example.test",
            "migration fixture password".into(),
            "migration-pc".into(),
            ClientKind::Runtime,
            "PC",
        )
        .await?;
    assert_eq!(login.account.id, account);
    let revoked_at: Option<i64> = sqlx::query_scalar("SELECT revoked_at FROM accounts WHERE id=?")
        .bind(revoked.to_string())
        .fetch_one(dest.pool())
        .await?;
    assert!(revoked_at.is_some());
    let stored_doc: String = sqlx::query_scalar("SELECT document FROM configuration_revisions")
        .fetch_one(dest.pool())
        .await?;
    assert_eq!(stored_doc, doc);
    let stored_bots: String =
        sqlx::query_scalar("SELECT document FROM bots_configuration_revisions")
            .fetch_one(dest.pool())
            .await?;
    assert_eq!(stored_bots, bots);
    dest.close().await;
    pg.close().await;
    Ok(())
}

#[tokio::test]
#[ignore = "requires disposable PostgreSQL cluster and empty alera_private_migrate_failure database"]
async fn migration_failure_never_leaves_partial_destination() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let from_path = dir.path().join("source.sqlite");
    let to_path = dir.path().join("restored.sqlite");
    let source = SqliteStore::open(&from_path).await?;
    let id = Uuid::new_v4();
    source.create_account(id, "fixture@example.test").await?;
    source
        .link_identity(id, "google", "fixture-subject")
        .await?;
    source
        .enroll(id, Role::Runtime, "fixture-pc", "Fixture", &[3; 32], 1)
        .await?;
    source.close().await;
    let mut url = url::Url::parse(&std::env::var("PRIVATE_TEST_DATABASE_URL")?)?;
    url.set_path("alera_private_migrate_failure");
    let pg = PrivatePostgresStore::init(url.as_str()).await?;
    // The earlier account and identity inserts must be rolled back when a
    // later device insert is rejected. Test-only DDL, fixed SQL.
    sqlx::query(
        "ALTER TABLE relay_devices ADD CONSTRAINT migration_fixture CHECK (id <> 'fixture-pc')",
    )
    .execute(pg.pool())
    .await?;
    assert!(sqlite_to_postgres(&from_path, &pg, false).await.is_err());
    let counts: (i64,i64,i64) = sqlx::query_as("SELECT (SELECT COUNT(*) FROM accounts), (SELECT COUNT(*) FROM account_identities), (SELECT COUNT(*) FROM relay_devices)").fetch_one(pg.pool()).await?;
    assert_eq!(counts, (0, 0, 0));
    sqlx::query("ALTER TABLE relay_devices DROP CONSTRAINT migration_fixture")
        .execute(pg.pool())
        .await?;
    sqlite_to_postgres(&from_path, &pg, false).await?;
    let dest = SqliteStore::open(&to_path).await?;
    sqlx::query("CREATE TRIGGER migration_fixture BEFORE INSERT ON relay_devices BEGIN SELECT RAISE(ABORT,'fixture only'); END").execute(dest.pool()).await?;
    dest.close().await;
    assert!(postgres_to_sqlite(&pg, &to_path, false).await.is_err());
    let dest = SqliteStore::open(&to_path).await?;
    let counts: (i64,i64,i64) = sqlx::query_as("SELECT (SELECT COUNT(*) FROM accounts), (SELECT COUNT(*) FROM account_identities), (SELECT COUNT(*) FROM relay_devices)").fetch_one(dest.pool()).await?;
    assert_eq!(counts, (0, 0, 0));
    sqlx::query("DROP TRIGGER migration_fixture")
        .execute(dest.pool())
        .await?;
    // A mismatched migration history must never be silently upgraded or copied.
    sqlx::query("UPDATE _sqlx_migrations SET success=0 WHERE version=1")
        .execute(dest.pool())
        .await?;
    dest.close().await;
    assert!(postgres_to_sqlite(&pg, &to_path, false).await.is_err());
    let options = SqliteConnectOptions::new()
        .filename(&to_path)
        .create_if_missing(false);
    let mut conn = SqliteConnection::connect_with(&options).await?;
    let success: bool = sqlx::query_scalar("SELECT success FROM _sqlx_migrations WHERE version=1")
        .fetch_one(&mut conn)
        .await?;
    assert!(!success);
    sqlx::query("UPDATE _sqlx_migrations SET success=1 WHERE version=1")
        .execute(&mut conn)
        .await?;
    conn.close().await?;
    postgres_to_sqlite(&pg, &to_path, false).await?;
    pg.close().await;
    Ok(())
}

#[tokio::test]
#[ignore = "requires disposable PostgreSQL cluster and empty alera_private_upgrade database"]
async fn an_older_postgres_store_gains_the_bots_and_keeps_its_settings() -> anyhow::Result<()> {
    let mut url = url::Url::parse(&std::env::var("PRIVATE_TEST_DATABASE_URL")?)?;
    url.set_path("alera_private_upgrade");
    let store = PrivatePostgresStore::init(url.as_str()).await?;
    let account = Uuid::new_v4();
    store
        .create_account(account, "upgrade@example.test")
        .await?;
    // Back to what version 1 left behind.
    for statement in [
        "DROP TABLE bots_configuration_revisions",
        "DELETE FROM _sqlx_migrations WHERE version=2",
    ] {
        sqlx::query(statement).execute(store.pool()).await?;
    }
    sqlx::query("INSERT INTO configuration_revisions(account_id,revision,operation_id,request_hash,document,device_name,client_id,summary,created_at) VALUES($1,1,'op',$2,'{}','PC','pc','fixture',1)")
        .bind(account.to_string()).bind("a".repeat(64)).execute(store.pool()).await?;
    store.close().await;
    let store = PrivatePostgresStore::open(url.as_str()).await?;
    let rows = store.migration_inventory().await?.rows;
    assert_eq!(rows["configuration_revisions"], 1);
    assert_eq!(rows["bots_configuration_revisions"], 0);
    store.close().await;
    Ok(())
}
