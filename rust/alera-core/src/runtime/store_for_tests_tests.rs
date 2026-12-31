#![cfg(test)]

use sqlx::Row;

use super::RuntimeStore;

/// Everything of a database that the copy could have lost or added.
async fn contents(store: &RuntimeStore) -> Vec<String> {
    let mut found = Vec::new();
    for pragma in [
        "journal_mode",
        "encoding",
        "page_size",
        "auto_vacuum",
        "user_version",
        "application_id",
        "foreign_keys",
        "busy_timeout",
        "synchronous",
    ] {
        let row = sqlx::query(sqlx::AssertSqlSafe(format!("PRAGMA {pragma}")))
            .fetch_one(store.pool())
            .await
            .unwrap();
        let value = row
            .try_get::<String, _>(0)
            .unwrap_or_else(|_| row.get::<i64, _>(0).to_string());
        found.push(format!("{pragma}={value}"));
    }
    let schema = sqlx::query(
        "SELECT type, name, COALESCE(sql, '') AS sql FROM sqlite_master ORDER BY type, name",
    )
    .fetch_all(store.pool())
    .await
    .unwrap();
    for row in schema {
        let (kind, name): (String, String) = (row.get("type"), row.get("name"));
        found.push(format!("{kind} {name}: {}", row.get::<String, _>("sql")));
        if kind == "table" {
            let rows: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                "SELECT COUNT(*) FROM \"{name}\""
            )))
            .fetch_one(store.pool())
            .await
            .unwrap();
            found.push(format!("{name} has {rows}"));
        }
    }
    let metadata: Vec<(String, String)> =
        sqlx::query_as("SELECT key, value FROM runtimeMetadata ORDER BY key")
            .fetch_all(store.pool())
            .await
            .unwrap();
    found.extend(
        metadata
            .into_iter()
            .map(|(key, value)| format!("{key}={value}")),
    );
    found
}

#[tokio::test]
async fn a_copied_database_equals_one_that_was_migrated() {
    let (migrated, copied) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let migrated = RuntimeStore::open(migrated.path()).await.unwrap();
    let copied = RuntimeStore::open_for_test(copied.path()).await.unwrap();
    let expected = contents(&migrated).await;
    assert!(expected.iter().any(|entry| entry.contains("workspaces")));
    assert_eq!(contents(&copied).await, expected);
}

#[tokio::test]
async fn tests_do_not_share_what_they_write() {
    let (one, other) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let one = RuntimeStore::open_for_test(one.path()).await.unwrap();
    one.set_metadata("test.owner", "one").await.unwrap();
    let other = RuntimeStore::open_for_test(other.path()).await.unwrap();
    assert_eq!(other.get_metadata("test.owner").await.unwrap(), None);
}

#[tokio::test]
async fn an_old_database_is_still_migrated_and_keeps_its_data() {
    let folder = tempfile::tempdir().unwrap();
    let store = RuntimeStore::open_for_test(folder.path()).await.unwrap();
    store.set_metadata("test.kept", "yes").await.unwrap();
    // As before this column was added.
    sqlx::query("ALTER TABLE mobileDevices DROP COLUMN lastIp")
        .execute(store.pool())
        .await
        .unwrap();
    store.pool().close().await;

    let store = RuntimeStore::open_for_test(folder.path()).await.unwrap();
    let columns: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM pragma_table_info('mobileDevices') WHERE name='lastIp'",
    )
    .fetch_one(store.pool())
    .await
    .unwrap();
    assert_eq!(columns, 1);
    assert_eq!(
        store.get_metadata("test.kept").await.unwrap().as_deref(),
        Some("yes")
    );
}

#[tokio::test]
async fn two_stores_can_open_one_new_folder_together() {
    let folder = tempfile::tempdir().unwrap();
    let (one, other) = tokio::join!(
        RuntimeStore::open_for_test(folder.path()),
        RuntimeStore::open_for_test(folder.path())
    );
    let (one, other) = (one.unwrap(), other.unwrap());
    one.set_metadata("test.shared", "yes").await.unwrap();
    assert_eq!(
        other.get_metadata("test.shared").await.unwrap().as_deref(),
        Some("yes")
    );
}

#[cfg(unix)]
#[tokio::test]
async fn a_copied_database_is_private() {
    use std::os::unix::fs::PermissionsExt as _;
    let folder = tempfile::tempdir().unwrap();
    let _store = RuntimeStore::open_for_test(folder.path()).await.unwrap();
    for file in std::fs::read_dir(folder.path()).unwrap() {
        let file = file.unwrap();
        let mode = file.metadata().unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600, "{:?}", file.file_name());
    }
}
