use super::*;
use crate::sqlite_store::SqliteStore;

async fn fixture(path: &Path) -> SqliteStore {
    let store = SqliteStore::open(path).await.unwrap();
    for statement in [
        "INSERT INTO accounts(id,primary_email,created_at) VALUES('a','fixture@example.test',1)",
        "INSERT INTO relay_devices(account_id,kind,id,name,public_key,key_version,created_at,updated_at,relay_enabled,mcp_access) VALUES('a','runtime','r','fixture',zeroblob(32),1,1,1,1,'full')",
        "INSERT INTO refresh_token_families(id,account_id,client_kind,client_id,authenticated_at,created_at,last_used_at,absolute_expires_at) VALUES('f','a','runtime','r',1,1,1,100)",
        "INSERT INTO refresh_tokens(id,family_id,token_hash,issued_at,inactivity_expires_at) VALUES('t','f',zeroblob(32),1,100)",
        "INSERT INTO relay_issued_grants(jti,family_id,runtime_id,expires_at) VALUES('issued','f','r',100)",
        "INSERT INTO relay_used_grants(jti,expires_at) VALUES('used',100)",
        "INSERT INTO mobile_enrollments(code_hash,family_id,runtime_id,runtime_key_version,device_id,created_at,expires_at) VALUES(zeroblob(32),'f','r',1,'m',1,100)",
        "INSERT INTO auth_transactions(id,state_hash,provider,redirect_uri,code_challenge,client_id,client_kind,device_name,created_at,expires_at) VALUES('auth',zeroblob(32),'github','http://localhost:9','fixture','r','runtime','fixture',1,100)",
        "INSERT INTO configuration_revisions(account_id,revision,operation_id,request_hash,document,device_name,client_id,summary,created_at) VALUES('a',1,'op',printf('%064d',0),'{}','fixture','r','fixture',1)",
        "INSERT INTO bots_configuration_revisions(account_id,revision,operation_id,request_hash,document,device_name,client_id,summary,created_at) VALUES('a',1,'op',printf('%064d',0),'{}','fixture','r','fixture',1)",
    ] {
        sqlx::query(statement).execute(store.pool()).await.unwrap();
    }
    store
}

#[tokio::test]
async fn online_backup_includes_committed_wal_but_not_uncommitted_write() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source.sqlite");
    let destination = dir.path().join("backup.sqlite");
    let store = fixture(&source).await;
    let mut write = store.pool().begin().await.unwrap();
    sqlx::query(
        "INSERT INTO accounts(id,primary_email,created_at) VALUES('b','pending@example.test',1)",
    )
    .execute(&mut *write)
    .await
    .unwrap();
    let report = backup(&source, &destination).await.unwrap();
    assert_eq!(report.accounts, 1);
    assert_eq!(report.devices, 1);
    assert_eq!(report.configuration_revisions, 1);
    assert_eq!(report.bots_configuration_revisions, 1);
    assert!(report.bytes > 0);
    write.commit().await.unwrap();
    assert_eq!(verify(&destination).await.unwrap().accounts, 1);
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM accounts")
        .fetch_one(store.pool())
        .await
        .unwrap();
    assert_eq!(count, 2);
    store.close().await;
}

#[tokio::test]
async fn mixed_line_ending_backup_and_restore_preserve_original_ledger_and_exact_schema() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("legacy.sqlite");
    let saved = dir.path().join("backup.sqlite");
    let restored = dir.path().join("restored.sqlite");
    let options = SqliteConnectOptions::new()
        .filename(&source)
        .create_if_missing(true);
    let mut connection = SqliteConnection::connect_with(&options).await.unwrap();
    crate::private_sqlite_migrations::legacy_fixture(&[6, 7], 10)
        .run_direct(None, &mut connection, false)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO accounts(id,primary_email,created_at) VALUES('a','fixture@example.test',1)",
    )
    .execute(&mut connection)
    .await
    .unwrap();
    let before: Vec<(i64, Vec<u8>)> =
        sqlx::query_as("SELECT version,checksum FROM _sqlx_migrations ORDER BY version")
            .fetch_all(&mut connection)
            .await
            .unwrap();
    connection.close().await.unwrap();
    assert_eq!(backup(&source, &saved).await.unwrap().accounts, 1);
    assert_eq!(verify(&saved).await.unwrap().schema_version, 10);
    assert_eq!(restore(&saved, &restored).await.unwrap().accounts, 1);
    for path in [&source, &saved, &restored] {
        let mut connection = open(path, true).await.unwrap();
        let rows: Vec<(i64, Vec<u8>)> =
            sqlx::query_as("SELECT version,checksum FROM _sqlx_migrations ORDER BY version")
                .fetch_all(&mut connection)
                .await
                .unwrap();
        assert_eq!(rows, before);
        connection.close().await.unwrap();
    }
    let mut connection = open(&restored, false).await.unwrap();
    sqlx::query("CREATE TABLE unexpected(id INTEGER)")
        .execute(&mut connection)
        .await
        .unwrap();
    connection.close().await.unwrap();
    assert!(verify(&restored).await.is_err());
}

#[tokio::test]
async fn restore_preserves_settings_but_discards_sessions_and_permissions() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source.sqlite");
    let saved = dir.path().join("backup.sqlite");
    let restored = dir.path().join("restored.sqlite");
    let store = fixture(&source).await;
    backup(&source, &saved).await.unwrap();
    store.close().await;
    let original = fs::read(&saved).unwrap();
    let report = restore(&saved, &restored).await.unwrap();
    assert!(
        report.requires_sign_in
            && report.requires_device_approval
            && report.requires_account_review
    );
    assert_eq!(report.accounts, 1);
    assert_eq!(report.configuration_revisions, 1);
    assert_eq!(report.bots_configuration_revisions, 1);
    let mut connection = open(&restored, true).await.unwrap();
    for (table, query) in [
        (
            "auth_transactions",
            "SELECT COUNT(*) FROM auth_transactions",
        ),
        (
            "refresh_token_families",
            "SELECT COUNT(*) FROM refresh_token_families",
        ),
        ("refresh_tokens", "SELECT COUNT(*) FROM refresh_tokens"),
        (
            "mobile_enrollments",
            "SELECT COUNT(*) FROM mobile_enrollments",
        ),
        (
            "relay_issued_grants",
            "SELECT COUNT(*) FROM relay_issued_grants",
        ),
        (
            "relay_used_grants",
            "SELECT COUNT(*) FROM relay_used_grants",
        ),
    ] {
        let count: i64 = sqlx::query_scalar(query)
            .fetch_one(&mut connection)
            .await
            .unwrap();
        assert_eq!(count, 0, "{table}");
    }
    let policy: (bool, String) =
        sqlx::query_as("SELECT relay_enabled,mcp_access FROM relay_devices")
            .fetch_one(&mut connection)
            .await
            .unwrap();
    assert_eq!(policy, (false, "off".into()));
    connection.close().await.unwrap();
    assert_eq!(fs::read(&saved).unwrap(), original);
}

#[tokio::test]
async fn refuses_existing_destination_and_orphan_sidecar() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source.sqlite");
    let saved = dir.path().join("backup.sqlite");
    let target = dir.path().join("restored.sqlite");
    let store = fixture(&source).await;
    backup(&source, &saved).await.unwrap();
    let original = fs::read(&saved).unwrap();
    assert!(backup(&source, &saved).await.is_err());
    assert!(restore(&saved, &saved).await.is_err());
    fs::write(sidecar(&target, "-wal"), b"sentinel").unwrap();
    assert!(restore(&saved, &target).await.is_err());
    assert!(!target.exists());
    assert_eq!(fs::read(sidecar(&target, "-wal")).unwrap(), b"sentinel");
    assert_eq!(fs::read(&saved).unwrap(), original);
    store.close().await;
}

#[tokio::test]
async fn rejects_corruption_unrelated_database_and_changed_schema_without_publication() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source.sqlite");
    let saved = dir.path().join("backup.sqlite");
    let bad = dir.path().join("bad.sqlite");
    let target = dir.path().join("restored.sqlite");
    fs::write(&bad, b"not sqlite").unwrap();
    assert!(verify(&bad).await.is_err());
    assert!(restore(&bad, &target).await.is_err());
    assert!(!target.exists());
    let store = fixture(&source).await;
    sqlx::query("CREATE TABLE unrelated_data(id INTEGER)")
        .execute(store.pool())
        .await
        .unwrap();
    assert!(backup(&source, &saved).await.is_err());
    assert!(!saved.exists());
    store.close().await;
    let unrelated = dir.path().join("unrelated.sqlite");
    fs::write(&unrelated, []).unwrap();
    let mut connection = open(&unrelated, false).await.unwrap();
    sqlx::query("CREATE TABLE other(id INTEGER)")
        .execute(&mut connection)
        .await
        .unwrap();
    connection.close().await.unwrap();
    assert!(verify(&unrelated).await.is_err());
    assert!(restore(&unrelated, &target).await.is_err());
    assert!(!target.exists());
}
