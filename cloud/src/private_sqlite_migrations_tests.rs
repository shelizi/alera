use super::*;
use crate::sqlite_store::SqliteStore;
use sqlx::{sqlite::SqliteConnectOptions, Connection};

async fn fixture(path: &std::path::Path, versions: &[i64], through: i64) -> SqliteConnection {
    let mut connection = SqliteConnection::connect_with(
        &SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .foreign_keys(true),
    )
    .await
    .unwrap();
    legacy_fixture(versions, through)
        .run_direct(None, &mut connection, false)
        .await
        .unwrap();
    connection
}

async fn applied(connection: &mut SqliteConnection) -> Vec<Applied> {
    sqlx::query_as("SELECT version,success,checksum FROM _sqlx_migrations ORDER BY version")
        .fetch_all(connection)
        .await
        .unwrap()
}

#[tokio::test]
async fn mixed_and_all_crlf_databases_open_without_rewriting_migration_history() {
    let root = tempfile::tempdir().unwrap();
    for (index, versions) in [&[6, 7][..], &[1, 2, 3, 4, 5, 6, 7][..], &[][..]]
        .into_iter()
        .enumerate()
    {
        let path = root.path().join(format!("fixture-{index}.sqlite"));
        let mut connection = fixture(&path, versions, 7).await;
        let before = applied(&mut connection).await;
        sqlx::query("INSERT INTO accounts(id,primary_email,created_at) VALUES('a','fixture@example.test',1)")
            .execute(&mut connection).await.unwrap();
        connection.close().await.unwrap();
        let store = SqliteStore::open(&path).await.unwrap();
        let mut connection = store.pool().acquire().await.unwrap();
        let after = applied(&mut connection).await;
        assert_eq!(&after[..7], before.as_slice());
        assert_eq!(after.len(), canonical().unwrap().len());
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM accounts")
                .fetch_one(&mut *connection)
                .await
                .unwrap(),
            1
        );
        drop(connection);
        store.close().await;
    }
}

#[tokio::test]
async fn partial_legacy_prefix_receives_only_missing_canonical_migrations() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("partial.sqlite");
    let mut connection = fixture(&path, &[1], 1).await;
    let before = applied(&mut connection).await;
    connection.close().await.unwrap();
    let store = SqliteStore::open(&path).await.unwrap();
    let mut connection = store.pool().acquire().await.unwrap();
    let after = applied(&mut connection).await;
    let canonical = canonical().unwrap();
    assert_eq!(&after[..1], before.as_slice());
    assert_eq!(after.len(), canonical.len());
    for ((version, success, checksum), migration) in after[1..].iter().zip(canonical.iter().skip(1))
    {
        assert_eq!(*version, migration.version);
        assert!(*success);
        assert_eq!(checksum.as_slice(), migration.checksum.as_ref());
    }
    drop(connection);
    store.close().await;
}

#[tokio::test]
async fn rejects_tampered_dirty_missing_and_future_migration_rows_before_applying_sql() {
    let root = tempfile::tempdir().unwrap();
    for (index, statement) in [
        "UPDATE _sqlx_migrations SET checksum=zeroblob(48) WHERE version=1",
        "UPDATE _sqlx_migrations SET success=0 WHERE version=1",
        "DELETE FROM _sqlx_migrations WHERE version=1",
        "UPDATE _sqlx_migrations SET version=99 WHERE version=2",
    ]
    .into_iter()
    .enumerate()
    {
        let path = root.path().join(format!("bad-{index}.sqlite"));
        let mut connection = fixture(&path, &[1], 2).await;
        sqlx::query(statement)
            .execute(&mut connection)
            .await
            .unwrap();
        let before = applied(&mut connection).await;
        connection.close().await.unwrap();
        assert!(SqliteStore::open(&path).await.is_err());
        let mut connection = SqliteConnection::connect_with(
            &SqliteConnectOptions::new().filename(&path).read_only(true),
        )
        .await
        .unwrap();
        assert_eq!(applied(&mut connection).await, before);
        connection.close().await.unwrap();
    }
}

#[test]
fn reviewed_scripts_have_exact_canonical_lf_and_only_exact_crlf_aliases() {
    let migrations = canonical().unwrap();
    assert!(migrations.len() >= REVIEWED_LF.len());
    for (migration, expected) in migrations.iter().zip(REVIEWED_LF) {
        assert_eq!(hex::encode(&migration.checksum), expected);
        assert!(!migration.sql.as_str().contains('\r'));
        let legacy = legacy_crlf(migration);
        assert_eq!(
            legacy.sql.as_str().replace("\r\n", "\n"),
            migration.sql.as_str()
        );
        assert_ne!(legacy.checksum, migration.checksum);
        let mut modified = migration.sql.as_str().to_owned();
        modified.push(' ');
        let digest = Sha384::digest(modified.as_bytes()).to_vec();
        let mut prefix = migrations
            .iter()
            .take(migration.version as usize)
            .map(|m| (m.version, true, m.checksum.to_vec()))
            .collect::<Vec<_>>();
        prefix.last_mut().unwrap().2 = digest;
        assert!(select_applied(&prefix, false).is_err());
    }
}

#[tokio::test]
async fn an_upgrade_makes_nobody_an_administrator() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("before-admins.sqlite");
    let mut connection = fixture(&path, &[], 10).await;
    sqlx::query(
        "INSERT INTO accounts(id,primary_email,created_at) VALUES('a','fixture@example.test',1)",
    )
    .execute(&mut connection)
    .await
    .unwrap();
    connection.close().await.unwrap();
    let store = SqliteStore::open(&path).await.unwrap();
    let admins: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM accounts WHERE is_admin")
        .fetch_one(store.pool())
        .await
        .unwrap();
    assert_eq!(admins, 0);
    store.close().await;
}
