//! Offline cross-driver migration. The source is a consistent, read-only
//! snapshot. The destination must already be initialized and completely
//! empty. Every persistent row is read back before the transaction commits.
//! Deliberately discard session families and one-use credentials; users
//! authenticate again after cutover, and old grants cannot be replayed.
use crate::{private_postgres_store::PrivatePostgresStore, sqlite_store::SqliteStore};
use anyhow::{ensure, Context};
use async_trait::async_trait;
use serde::Serialize;
use sqlx::{sqlite::SqliteConnectOptions, Connection, PgConnection, SqliteConnection};
use std::{collections::BTreeMap, path::Path, time::Duration};

const BATCH: i64 = 32;
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct MigrationReport {
    source: &'static str,
    destination: &'static str,
    dry_run: bool,
    rows: BTreeMap<&'static str, i64>,
    discarded: BTreeMap<&'static str, i64>,
    requires_sign_in: bool,
}

macro_rules! tables {
    ($copy:ident,$source:ident,$target:ident,$rows:ident) => {
        $copy!($source,$target,$rows,"accounts",
            (id:String, email:String, created:i64, revoked:Option<i64>, admin:bool),
            "SELECT id,primary_email,created_at,revoked_at,is_admin FROM accounts ORDER BY id COLLATE BINARY LIMIT ? OFFSET ?",
            "SELECT id,primary_email,created_at,revoked_at,is_admin FROM accounts ORDER BY id COLLATE \"C\" LIMIT $1 OFFSET $2",
            "INSERT INTO accounts(id,primary_email,created_at,revoked_at,is_admin) VALUES(?,?,?,?,?)",
            "INSERT INTO accounts(id,primary_email,created_at,revoked_at,is_admin) VALUES($1,$2,$3,$4,$5)");
        $copy!($source,$target,$rows,"account_identities",
            (provider:String, subject:String, account:String, email:Option<String>, verified:bool),
            "SELECT provider,provider_user_id,account_id,email,email_verified FROM account_identities ORDER BY provider COLLATE BINARY,provider_user_id COLLATE BINARY LIMIT ? OFFSET ?",
            "SELECT provider,provider_user_id,account_id,email,email_verified FROM account_identities ORDER BY provider COLLATE \"C\",provider_user_id COLLATE \"C\" LIMIT $1 OFFSET $2",
            "INSERT INTO account_identities(provider,provider_user_id,account_id,email,email_verified) VALUES(?,?,?,?,?)",
            "INSERT INTO account_identities(provider,provider_user_id,account_id,email,email_verified) VALUES($1,$2,$3,$4,$5)");
        $copy!($source,$target,$rows,"local_credentials",
            (account:String, login:String, salt:Vec<u8>, hash:Vec<u8>, iterations:i32, created:i64),
            "SELECT account_id,login,salt,password_hash,iterations,created_at FROM local_credentials ORDER BY account_id COLLATE BINARY LIMIT ? OFFSET ?",
            "SELECT account_id,login,salt,password_hash,iterations,created_at FROM local_credentials ORDER BY account_id COLLATE \"C\" LIMIT $1 OFFSET $2",
            "INSERT INTO local_credentials(account_id,login,salt,password_hash,iterations,created_at) VALUES(?,?,?,?,?,?)",
            "INSERT INTO local_credentials(account_id,login,salt,password_hash,iterations,created_at) VALUES($1,$2,$3,$4,$5,$6)");
        $copy!($source,$target,$rows,"relay_devices",
            (account:String, kind:String, id:String, name:String, key:Option<Vec<u8>>, version:Option<i32>, created:i64, updated:i64, revoked:Option<i64>, enabled:bool, access:String),
            "SELECT account_id,kind,id,name,public_key,key_version,created_at,updated_at,revoked_at,relay_enabled,mcp_access FROM relay_devices ORDER BY account_id COLLATE BINARY,kind COLLATE BINARY,id COLLATE BINARY LIMIT ? OFFSET ?",
            "SELECT account_id,kind,id,name,public_key,key_version,created_at,updated_at,revoked_at,relay_enabled,mcp_access FROM relay_devices ORDER BY account_id COLLATE \"C\",kind COLLATE \"C\",id COLLATE \"C\" LIMIT $1 OFFSET $2",
            "INSERT INTO relay_devices(account_id,kind,id,name,public_key,key_version,created_at,updated_at,revoked_at,relay_enabled,mcp_access) VALUES(?,?,?,?,?,?,?,?,?,?,?)",
            "INSERT INTO relay_devices(account_id,kind,id,name,public_key,key_version,created_at,updated_at,revoked_at,relay_enabled,mcp_access) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)");
        $copy!($source,$target,$rows,"configuration_revisions",
            (account:String, revision:i64, operation:String, hash:String, document:String, device:String, client:String, summary:String, created:i64),
            "SELECT account_id,revision,operation_id,request_hash,document,device_name,client_id,summary,created_at FROM configuration_revisions ORDER BY account_id COLLATE BINARY,revision LIMIT ? OFFSET ?",
            "SELECT account_id,revision,operation_id,request_hash,document,device_name,client_id,summary,created_at FROM configuration_revisions ORDER BY account_id COLLATE \"C\",revision LIMIT $1 OFFSET $2",
            "INSERT INTO configuration_revisions(account_id,revision,operation_id,request_hash,document,device_name,client_id,summary,created_at) VALUES(?,?,?,?,?,?,?,?,?)",
            "INSERT INTO configuration_revisions(account_id,revision,operation_id,request_hash,document,device_name,client_id,summary,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)");
        $copy!($source,$target,$rows,"bots_configuration_revisions",
            (account:String, revision:i64, operation:String, hash:String, document:String, device:String, client:String, summary:String, created:i64),
            "SELECT account_id,revision,operation_id,request_hash,document,device_name,client_id,summary,created_at FROM bots_configuration_revisions ORDER BY account_id COLLATE BINARY,revision LIMIT ? OFFSET ?",
            "SELECT account_id,revision,operation_id,request_hash,document,device_name,client_id,summary,created_at FROM bots_configuration_revisions ORDER BY account_id COLLATE \"C\",revision LIMIT $1 OFFSET $2",
            "INSERT INTO bots_configuration_revisions(account_id,revision,operation_id,request_hash,document,device_name,client_id,summary,created_at) VALUES(?,?,?,?,?,?,?,?,?)",
            "INSERT INTO bots_configuration_revisions(account_id,revision,operation_id,request_hash,document,device_name,client_id,summary,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)");
        $copy!($source,$target,$rows,"configuration_request_limits",
            (account:String, operation:String, started:i64, count:i64),
            "SELECT account_id,operation,window_started_at,request_count FROM configuration_request_limits ORDER BY account_id COLLATE BINARY,operation COLLATE BINARY LIMIT ? OFFSET ?",
            "SELECT account_id,operation,window_started_at,request_count FROM configuration_request_limits ORDER BY account_id COLLATE \"C\",operation COLLATE \"C\" LIMIT $1 OFFSET $2",
            "INSERT INTO configuration_request_limits(account_id,operation,window_started_at,request_count) VALUES(?,?,?,?)",
            "INSERT INTO configuration_request_limits(account_id,operation,window_started_at,request_count) VALUES($1,$2,$3,$4)");
        $copy!($source,$target,$rows,"external_oauth_clients",
            (id:String, name:String, secret:Vec<u8>, redirects:String, created:i64, revoked:Option<i64>),
            "SELECT id,name,secret_hash,redirect_uris,created_at,revoked_at FROM external_oauth_clients ORDER BY id COLLATE BINARY LIMIT ? OFFSET ?",
            "SELECT id,name,secret_hash,redirect_uris,created_at,revoked_at FROM external_oauth_clients ORDER BY id COLLATE \"C\" LIMIT $1 OFFSET $2",
            "INSERT INTO external_oauth_clients(id,name,secret_hash,redirect_uris,created_at,revoked_at) VALUES(?,?,?,?,?,?)",
            "INSERT INTO external_oauth_clients(id,name,secret_hash,redirect_uris,created_at,revoked_at) VALUES($1,$2,$3,$4,$5,$6)");
        $copy!($source,$target,$rows,"account_admin_audit",
            (id:String, at:i64, actor:Option<String>, action:String, target:String, email:String),
            "SELECT id,at,actor_account_id,action,target_account_id,target_email FROM account_admin_audit ORDER BY id COLLATE BINARY LIMIT ? OFFSET ?",
            "SELECT id,at,actor_account_id,action,target_account_id,target_email FROM account_admin_audit ORDER BY id COLLATE \"C\" LIMIT $1 OFFSET $2",
            "INSERT INTO account_admin_audit(id,at,actor_account_id,action,target_account_id,target_email) VALUES(?,?,?,?,?,?)",
            "INSERT INTO account_admin_audit(id,at,actor_account_id,action,target_account_id,target_email) VALUES($1,$2,$3,$4,$5,$6)");
    };
}
macro_rules! copy_table {
    ($source:ident,$target:ident,$rows:ident,$table:literal,
     ($($field:ident:$ty:ty),+),$select_source:literal,$select_target:literal,$insert_target:literal) => {{
        let mut offset=0i64;
        loop {
            let batch:Vec<($($ty,)+)>=sqlx::query_as($select_source)
                .bind(BATCH).bind(offset).fetch_all(&mut *$source).await
                .with_context(||concat!("read ",$table))?;
            if batch.is_empty(){break;}
            for ($($field,)+) in &batch {
                // Bound values only. Never interpolate or log a data row.
                let result=sqlx::query($insert_target)$(.bind($field))+
                    .execute(&mut *$target).await
                    .map_err(|_|anyhow::anyhow!(concat!("destination rejected a row in ",$table)))?;
                ensure!(result.rows_affected()==1,concat!("insert count mismatch in ",$table));
            }
            let actual:Vec<($($ty,)+)>=sqlx::query_as($select_target)
                .bind(BATCH).bind(offset).fetch_all(&mut *$target).await
                .with_context(||concat!("verify ",$table))?;
            ensure!(actual==batch,concat!("destination read-back mismatch in ",$table));
            offset=offset.checked_add(batch.len() as i64).context("migration row count overflow")?;
        }
        $rows.insert($table,offset);
    }};
}
macro_rules! to_postgres {
    ($source:ident,$target:ident,$rows:ident,$table:literal,$fields:tt,$sqlite_select:literal,$pg_select:literal,$sqlite_insert:literal,$pg_insert:literal) => {
        copy_table!(
            $source,
            $target,
            $rows,
            $table,
            $fields,
            $sqlite_select,
            $pg_select,
            $pg_insert
        )
    };
}
macro_rules! to_sqlite {
    ($source:ident,$target:ident,$rows:ident,$table:literal,$fields:tt,$sqlite_select:literal,$pg_select:literal,$sqlite_insert:literal,$pg_insert:literal) => {
        copy_table!(
            $source,
            $target,
            $rows,
            $table,
            $fields,
            $pg_select,
            $sqlite_select,
            $sqlite_insert
        )
    };
}

// Verify exact migration history (including checksums) without upgrading the
// source database. Reject older, future, dirty or unrelated schemas.
macro_rules! check_schema {
    ($connection:expr,$migrations:literal) => {{
        let applied: Vec<(i64, bool, Vec<u8>)> = sqlx::query_as(
            "SELECT version,success,checksum FROM _sqlx_migrations ORDER BY version",
        )
        .fetch_all($connection)
        .await
        .context("not an initialized private database")?;
        let expected = sqlx::migrate!($migrations);
        ensure!(
            applied.len() == expected.iter().count(),
            "database schema must be current before migration"
        );
        for ((version, success, checksum), migration) in applied.iter().zip(expected.iter()) {
            ensure!(
                *version == migration.version
                    && *success
                    && checksum.as_slice() == migration.checksum.as_ref(),
                "private migration history mismatch"
            );
        }
    }};
}
macro_rules! destination_empty {
    ($connection:expr) => {{
        let occupied:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM accounts) OR EXISTS(SELECT 1 FROM account_identities) OR EXISTS(SELECT 1 FROM local_credentials) OR EXISTS(SELECT 1 FROM relay_devices) OR EXISTS(SELECT 1 FROM configuration_revisions) OR EXISTS(SELECT 1 FROM bots_configuration_revisions) OR EXISTS(SELECT 1 FROM configuration_request_limits) OR EXISTS(SELECT 1 FROM auth_transactions) OR EXISTS(SELECT 1 FROM refresh_token_families) OR EXISTS(SELECT 1 FROM refresh_tokens) OR EXISTS(SELECT 1 FROM mobile_enrollments) OR EXISTS(SELECT 1 FROM relay_issued_grants) OR EXISTS(SELECT 1 FROM relay_used_grants) OR EXISTS(SELECT 1 FROM external_oauth_clients) OR EXISTS(SELECT 1 FROM external_oauth_requests) OR EXISTS(SELECT 1 FROM external_oauth_codes) OR EXISTS(SELECT 1 FROM external_oauth_grants) OR EXISTS(SELECT 1 FROM external_oauth_refresh_tokens) OR EXISTS(SELECT 1 FROM account_admin_audit)")
            .fetch_one($connection).await?;
        !occupied
    }};
}
macro_rules! require_empty {
    ($connection:expr) => {{
        ensure!(
            destination_empty!($connection),
            "destination private database must be completely empty"
        );
    }};
}
macro_rules! discarded_counts {
    ($connection:expr) => {{
        let mut discarded = BTreeMap::new();
        macro_rules! count {
            ($name:literal,$query:literal) => {
                let n: i64 = sqlx::query_scalar($query).fetch_one($connection).await?;
                discarded.insert($name, n);
            };
        }
        count!(
            "auth_transactions",
            "SELECT COUNT(*) FROM auth_transactions"
        );
        count!(
            "refresh_token_families",
            "SELECT COUNT(*) FROM refresh_token_families"
        );
        count!("refresh_tokens", "SELECT COUNT(*) FROM refresh_tokens");
        count!(
            "mobile_enrollments",
            "SELECT COUNT(*) FROM mobile_enrollments"
        );
        count!(
            "relay_issued_grants",
            "SELECT COUNT(*) FROM relay_issued_grants"
        );
        count!(
            "relay_used_grants",
            "SELECT COUNT(*) FROM relay_used_grants"
        );
        count!(
            "external_oauth_requests",
            "SELECT COUNT(*) FROM external_oauth_requests"
        );
        count!(
            "external_oauth_codes",
            "SELECT COUNT(*) FROM external_oauth_codes"
        );
        count!(
            "external_oauth_refresh_tokens",
            "SELECT COUNT(*) FROM external_oauth_refresh_tokens"
        );
        count!(
            "external_oauth_grants",
            "SELECT COUNT(*) FROM external_oauth_grants"
        );
        discarded
    }};
}

async fn sqlite_source(path: &Path) -> anyhow::Result<SqliteConnection> {
    ensure!(path.is_file(), "source SQLite database file does not exist");
    let options = SqliteConnectOptions::new()
        .filename(path)
        .read_only(true)
        .create_if_missing(false)
        .foreign_keys(true)
        .busy_timeout(Duration::from_secs(5));
    SqliteConnection::connect_with(&options)
        .await
        .context("open source SQLite read-only")
}
// A live preflight is not the offline migration dry-run: the latter inserts
// rows into a destination transaction and rolls back. These queries never
// insert, initialize, upgrade or acquire a destination writer lock.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SourceInventory {
    rows: BTreeMap<&'static str, i64>,
    discarded: BTreeMap<&'static str, i64>,
}

macro_rules! count_persistent {
    ($source:ident,$unused:ident,$rows:ident,$table:literal,$fields:tt,$sqlite_select:literal,$pg_select:literal,$sqlite_insert:literal,$pg_insert:literal) => {{
        let count: i64 = sqlx::query_scalar(concat!("SELECT COUNT(*) FROM ", $table))
            .fetch_one(&mut *$source)
            .await?;
        $rows.insert($table, count);
    }};
}

macro_rules! inventory {
    ($source:ident) => {{
        let discarded = discarded_counts!(&mut *$source);
        let mut rows = BTreeMap::new();
        tables!(count_persistent, $source, unused, rows);
        SourceInventory { rows, discarded }
    }};
}

#[async_trait]
pub(super) trait MigrationSource: Send + Sync {
    async fn migration_inventory(&self) -> anyhow::Result<SourceInventory>;
}

#[async_trait]
impl MigrationSource for SqliteStore {
    async fn migration_inventory(&self) -> anyhow::Result<SourceInventory> {
        // A consistent snapshot of the already-open management database.
        // Only fixed SELECTs, no writes to the source or its migration ledger.
        let mut tx = self.pool().begin().await?;
        crate::private_sqlite_migrations::select(&mut tx, true).await?;
        let source: &mut SqliteConnection = &mut tx;
        let report = inventory!(source);
        tx.rollback().await?;
        Ok(report)
    }
}

#[async_trait]
impl MigrationSource for PrivatePostgresStore {
    async fn migration_inventory(&self) -> anyhow::Result<SourceInventory> {
        let mut tx = self.read().await?;
        check_schema!(&mut *tx, "./private_postgres_migrations");
        let source: &mut PgConnection = &mut tx;
        let report = inventory!(source);
        tx.rollback().await?;
        Ok(report)
    }
}

pub(super) async fn inspect_sqlite_inventory(path: &Path) -> anyhow::Result<SourceInventory> {
    let mut connection = sqlite_source(path).await?;
    let mut tx = connection.begin().await?;
    crate::private_sqlite_migrations::select(&mut tx, true).await?;
    let source: &mut SqliteConnection = &mut tx;
    let report = inventory!(source);
    tx.rollback().await?;
    connection.close().await?;
    Ok(report)
}

pub(super) async fn inspect_sqlite_target(path: &Path) -> anyhow::Result<bool> {
    let mut connection = super::sqlite_backup::open(path, true).await?;
    let mut tx = connection.begin().await?;
    crate::private_sqlite_migrations::select(&mut tx, true).await?;
    let empty = destination_empty!(&mut *tx);
    tx.rollback().await?;
    connection.close().await?;
    Ok(empty)
}

pub(super) async fn inspect_postgres_target(url: &str) -> anyhow::Result<bool> {
    let target = PrivatePostgresStore::open_existing(url).await?;
    let result = async {
        let mut tx = target.read().await?;
        check_schema!(&mut *tx, "./private_postgres_migrations");
        let empty = destination_empty!(&mut *tx);
        tx.rollback().await?;
        Ok(empty)
    }
    .await;
    target.close().await;
    result
}

pub(super) async fn sqlite_to_postgres(
    path: &Path,
    destination: &PrivatePostgresStore,
    dry_run: bool,
) -> anyhow::Result<MigrationReport> {
    let mut conn = sqlite_source(path).await?;
    let mut read = conn.begin().await?;
    crate::private_sqlite_migrations::select(&mut read, true).await?;
    let mut write = destination.write().await?;
    check_schema!(&mut *write, "./private_postgres_migrations");
    require_empty!(&mut *write);
    let discarded = discarded_counts!(&mut *read);
    let mut rows = BTreeMap::new();
    let source: &mut SqliteConnection = &mut read;
    let target: &mut PgConnection = &mut write;
    tables!(to_postgres, source, target, rows);
    // A failure to read/verify any row aborts the entire destination write.
    read.rollback().await?;
    if dry_run {
        write.rollback().await?;
    } else {
        write.commit().await?;
    }
    Ok(MigrationReport {
        source: "sqlite",
        destination: "postgres",
        dry_run,
        rows,
        discarded,
        requires_sign_in: true,
    })
}
pub(super) async fn postgres_to_sqlite(
    source_store: &PrivatePostgresStore,
    destination: &Path,
    dry_run: bool,
) -> anyhow::Result<MigrationReport> {
    let mut read = source_store.read().await?;
    check_schema!(&mut *read, "./private_postgres_migrations");
    ensure!(
        destination.is_file(),
        "destination SQLite database must be initialized first"
    );
    let options = SqliteConnectOptions::new()
        .filename(destination)
        .create_if_missing(false)
        .foreign_keys(true)
        .synchronous(sqlx::sqlite::SqliteSynchronous::Full)
        .busy_timeout(Duration::from_secs(5));
    let mut conn = SqliteConnection::connect_with(&options).await?;
    let mut write = conn.begin_with("BEGIN IMMEDIATE").await?;
    crate::private_sqlite_migrations::select(&mut write, true).await?;
    require_empty!(&mut *write);
    let discarded = discarded_counts!(&mut *read);
    let mut rows = BTreeMap::new();
    let source: &mut PgConnection = &mut read;
    let target: &mut SqliteConnection = &mut write;
    tables!(to_sqlite, source, target, rows);
    read.rollback().await?;
    if dry_run {
        write.rollback().await?;
    } else {
        write.commit().await?;
    }
    Ok(MigrationReport {
        source: "postgres",
        destination: "sqlite",
        dry_run,
        rows,
        discarded,
        requires_sign_in: true,
    })
}

#[cfg(test)]
#[path = "private_migration_tests.rs"]
mod tests;
