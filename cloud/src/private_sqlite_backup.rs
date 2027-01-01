//! Operator-only SQLite snapshots and fail-closed offline restoration.
use anyhow::{ensure, Context};
use serde::Serialize;
use sqlx::{sqlite::SqliteConnectOptions, Connection, SqliteConnection};
use std::{
    fs::{self, OpenOptions},
    io::ErrorKind,
    path::{Path, PathBuf},
    time::Duration,
};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct BackupReport {
    operation: &'static str,
    schema_version: i64,
    accounts: i64,
    devices: i64,
    configuration_revisions: i64,
    bots_configuration_revisions: i64,
    bytes: u64,
    requires_sign_in: bool,
    requires_device_approval: bool,
    requires_account_review: bool,
}

fn sidecar(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

fn require_absent(path: &Path) -> anyhow::Result<()> {
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Ok(_) => anyhow::bail!("destination or database sidecar already exists"),
        Err(error) => Err(error).context("inspect database destination"),
    }
}

fn require_no_sidecars(path: &Path) -> anyhow::Result<()> {
    for suffix in ["-wal", "-shm", "-journal"] {
        require_absent(&sidecar(path, suffix))?;
    }
    Ok(())
}

fn parent_directory(path: &Path) -> &Path {
    path.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
}

fn require_new_destination(path: &Path) -> anyhow::Result<&Path> {
    ensure!(
        path.file_name().is_some(),
        "a database file path is required"
    );
    require_absent(path)?;
    require_no_sidecars(path)?;
    let parent = parent_directory(path);
    ensure!(parent.is_dir(), "destination parent directory must exist");
    Ok(parent)
}

pub(super) async fn open(path: &Path, read_only: bool) -> anyhow::Result<SqliteConnection> {
    ensure!(path.is_file(), "SQLite database file does not exist");
    let options = SqliteConnectOptions::new()
        .filename(path)
        .read_only(read_only)
        .create_if_missing(false)
        .foreign_keys(true)
        .busy_timeout(Duration::from_secs(5));
    let mut connection = SqliteConnection::connect_with(&options)
        .await
        .context("open private SQLite database")?;
    sqlx::query("PRAGMA trusted_schema=OFF")
        .execute(&mut connection)
        .await?;
    Ok(connection)
}

pub(super) async fn migration_version(connection: &mut SqliteConnection) -> anyhow::Result<i64> {
    let migrator = crate::private_sqlite_migrations::select(connection, true).await?;
    migrator
        .iter()
        .last()
        .map(|migration| migration.version)
        .context("missing private migration history")
}

type SchemaObject = (String, String, String, Option<String>);

async fn schema_objects(connection: &mut SqliteConnection) -> anyhow::Result<Vec<SchemaObject>> {
    Ok(sqlx::query_as(
        "SELECT type,name,tbl_name,sql FROM sqlite_schema WHERE name NOT GLOB 'sqlite_*' ORDER BY type,name",
    ).fetch_all(connection).await?)
}

async fn inspect(path: &Path, operation: &'static str) -> anyhow::Result<BackupReport> {
    require_no_sidecars(path)?;
    let mut connection = open(path, true).await?;
    let migrator = crate::private_sqlite_migrations::select(&mut connection, true).await?;
    let schema_version = migrator
        .iter()
        .last()
        .map(|migration| migration.version)
        .context("missing private migration history")?;
    let integrity: String = sqlx::query_scalar("PRAGMA integrity_check(1)")
        .fetch_one(&mut connection)
        .await?;
    ensure!(integrity == "ok", "SQLite integrity check failed");
    let foreign_key_error: Option<i64> =
        sqlx::query_scalar("SELECT 1 FROM pragma_foreign_key_check LIMIT 1")
            .fetch_optional(&mut connection)
            .await?;
    ensure!(
        foreign_key_error.is_none(),
        "SQLite foreign key check failed"
    );
    // A migration marker alone is not proof of a compatible schema.
    let mut expected =
        SqliteConnection::connect_with(&SqliteConnectOptions::new().in_memory(true)).await?;
    // Recreate the exact reviewed representations recorded by the source.
    // SQLite preserves SQL formatting in sqlite_schema; do not weaken the
    // schema comparison by normalizing arbitrary stored SQL.
    migrator.run_direct(None, &mut expected, false).await?;
    ensure!(
        schema_objects(&mut connection).await? == schema_objects(&mut expected).await?,
        "private SQLite schema objects differ from this binary"
    );
    expected.close().await?;
    let (accounts, devices, configuration_revisions, bots_configuration_revisions): (i64, i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT COUNT(*) FROM accounts),(SELECT COUNT(*) FROM relay_devices),(SELECT COUNT(*) FROM configuration_revisions),(SELECT COUNT(*) FROM bots_configuration_revisions)",
    ).fetch_one(&mut connection).await?;
    connection.close().await?;
    require_no_sidecars(path)?;
    Ok(BackupReport {
        operation,
        schema_version,
        accounts,
        devices,
        configuration_revisions,
        bots_configuration_revisions,
        bytes: fs::metadata(path)?.len(),
        requires_sign_in: operation == "restore",
        requires_device_approval: operation == "restore",
        requires_account_review: operation == "restore",
    })
}

async fn snapshot(source: &Path, staged: &Path) -> anyhow::Result<()> {
    let mut connection = open(source, true).await?;
    migration_version(&mut connection).await?;
    // Reserve a private file. VACUUM INTO accepts an empty destination and
    // includes committed WAL contents without copying a live DB/WAL pair.
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    drop(
        options
            .open(staged)
            .context("reserve private snapshot file")?,
    );
    let filename = staged
        .to_str()
        .context("snapshot path must be valid UTF-8")?;
    sqlx::query("VACUUM INTO ?")
        .bind(filename)
        .execute(&mut connection)
        .await
        .context("create consistent SQLite snapshot")?;
    connection.close().await?;
    Ok(())
}

fn publish(staged: &Path, destination: &Path) -> anyhow::Result<()> {
    require_new_destination(destination)?;
    require_no_sidecars(staged)?;
    OpenOptions::new()
        .read(true)
        .write(true)
        .open(staged)?
        .sync_all()?;
    // Same-filesystem hard link publishes without a check/rename overwrite
    // race. Unsupported filesystems fail closed.
    fs::hard_link(staged, destination).context("publish new SQLite file without overwrite")?;
    #[cfg(unix)]
    fs::File::open(parent_directory(destination))?
        .sync_all()
        .context("SQLite file published but directory sync failed")?;
    Ok(())
}

pub(super) async fn backup(source: &Path, destination: &Path) -> anyhow::Result<BackupReport> {
    let parent = require_new_destination(destination)?;
    let temporary = tempfile::Builder::new()
        .prefix(".alera-sqlite-")
        .tempdir_in(parent)?;
    let staged = temporary.path().join("snapshot.sqlite");
    snapshot(source, &staged).await?;
    let report = inspect(&staged, "backup").await?;
    publish(&staged, destination)?;
    Ok(report)
}

pub(super) async fn verify(source: &Path) -> anyhow::Result<BackupReport> {
    inspect(source, "verify").await
}

pub(super) async fn restore(source: &Path, destination: &Path) -> anyhow::Result<BackupReport> {
    let parent = require_new_destination(destination)?;
    inspect(source, "verify").await?;
    let temporary = tempfile::Builder::new()
        .prefix(".alera-sqlite-")
        .tempdir_in(parent)?;
    let staged = temporary.path().join("restore.sqlite");
    snapshot(source, &staged).await?;
    inspect(&staged, "verify").await?;
    let mut connection = open(&staged, false).await?;
    sqlx::query("PRAGMA secure_delete=ON")
        .execute(&mut connection)
        .await?;
    let mut transaction = connection.begin().await?;
    // Never resurrect login families or one-use grants from older snapshots.
    // Device permissions also require explicit reapproval after cutover.
    for statement in [
        "DELETE FROM relay_issued_grants",
        "DELETE FROM mobile_enrollments",
        "DELETE FROM refresh_tokens",
        "DELETE FROM refresh_token_families",
        "DELETE FROM auth_transactions",
        "DELETE FROM relay_used_grants",
        "DELETE FROM external_oauth_requests",
        "DELETE FROM external_oauth_codes",
        "DELETE FROM external_oauth_refresh_tokens",
        "DELETE FROM external_oauth_grants",
        "UPDATE relay_devices SET relay_enabled=0,mcp_access='off'",
    ] {
        sqlx::query(statement).execute(&mut *transaction).await?;
    }
    transaction.commit().await?;
    connection.close().await?;
    let report = inspect(&staged, "restore").await?;
    publish(&staged, destination)?;
    Ok(report)
}

#[cfg(test)]
#[path = "private_sqlite_backup_tests.rs"]
mod tests;
