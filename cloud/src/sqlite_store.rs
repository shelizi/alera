//! Trusted SQLite administration and live Relay authorization. No HTTP
//! enrollment endpoint, token secret or message payload is stored here.
use crate::{
    mcp_relay::{McpAccess, RuntimeIdentity},
    mcp_websocket::RuntimeAuthorizer,
    mobile_relay::{PeerIdentity, Role},
};
use async_trait::async_trait;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use chrono::Utc;
use sqlx::{
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous},
    SqliteConnection, SqlitePool,
};
use std::{path::Path, time::Duration};
use uuid::Uuid;

const MAX_USED_GRANTS: i64 = 8192;
#[derive(Debug, thiserror::Error)]
pub(crate) enum StoreError {
    #[error("Invalid account or device fields.")]
    Invalid,
    #[error("Account or device unavailable.")]
    Unavailable,
    #[error("Stale or conflicting device key.")]
    KeyConflict,
    #[error("SQLite error: {0}")]
    Db(#[from] sqlx::Error),
    #[error("SQLite migration error: {0}")]
    Migration(#[from] sqlx::migrate::MigrateError),
    #[error("SQLite migration history error: {0}")]
    MigrationHistory(#[source] anyhow::Error),
}
#[derive(Clone)]
pub(crate) struct SqliteStore {
    pool: SqlitePool,
}

fn kind(role: Role) -> &'static str {
    match role {
        Role::Runtime | Role::Host => "runtime",
        Role::Mobile => "mobile",
    }
}
fn access_value(policy: McpAccess) -> &'static str {
    match policy {
        McpAccess::Off => "off",
        McpAccess::Read => "read",
        McpAccess::Full => "full",
    }
}
fn parse_access(value: &str) -> Result<McpAccess, StoreError> {
    match value {
        "off" => Ok(McpAccess::Off),
        "read" => Ok(McpAccess::Read),
        "full" => Ok(McpAccess::Full),
        _ => Err(StoreError::Invalid),
    }
}
fn valid(value: &str, max: usize) -> bool {
    !value.trim().is_empty()
        && value.len() <= max
        && value.trim() == value
        && !value.chars().any(char::is_control)
}
fn valid_device(id: &str, key: &[u8], version: i32) -> bool {
    valid(id, 128) && id != "~mcp" && key.len() == 32 && (1..=1_000_000).contains(&version)
}
impl SqliteStore {
    pub(crate) fn pool(&self) -> &SqlitePool {
        &self.pool
    }
    /// A dedicated local disk file; not the desktop runtime DB or a live
    /// database on a synchronized/network drive.
    pub(crate) async fn open(path: &Path) -> Result<Self, StoreError> {
        let options = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Full)
            .foreign_keys(true)
            .busy_timeout(Duration::from_secs(5));
        let pool = SqlitePoolOptions::new()
            .max_connections(4)
            .acquire_timeout(Duration::from_secs(5))
            .connect_with(options)
            .await?;
        let mut connection = pool.acquire().await?;
        let migrator = crate::private_sqlite_migrations::select(&mut connection, false)
            .await
            .map_err(StoreError::MigrationHistory)?;
        drop(connection);
        migrator.run(&pool).await?;
        Ok(Self { pool })
    }
    pub(crate) async fn close(&self) {
        self.pool.close().await;
    }

    pub(crate) async fn create_account(&self, id: Uuid, email: &str) -> Result<(), StoreError> {
        if id.is_nil() || !valid(email, 320) {
            return Err(StoreError::Invalid);
        }
        sqlx::query("INSERT INTO accounts(id,primary_email,created_at) VALUES(?,?,?)")
            .bind(id.to_string())
            .bind(email)
            .bind(Utc::now().timestamp())
            .execute(&self.pool)
            .await?;
        Ok(())
    }
    /// Caller has already verified the provider identity. Never link by email
    /// or reassign an existing provider subject.
    pub(crate) async fn link_identity(
        &self,
        account: Uuid,
        provider: &str,
        subject: &str,
    ) -> Result<(), StoreError> {
        if !matches!(provider, "google" | "github") || !valid(subject, 512) {
            return Err(StoreError::Invalid);
        }
        let result = sqlx::query("INSERT INTO account_identities(provider,provider_user_id,account_id) SELECT ?,?,id FROM accounts WHERE id=? AND revoked_at IS NULL")
            .bind(provider).bind(subject).bind(account.to_string()).execute(&self.pool).await?;
        if result.rows_affected() != 1 {
            return Err(StoreError::Unavailable);
        }
        Ok(())
    }
    /// Trusted enrollment only; initial access is disabled and existing
    /// devices cannot be overwritten or silently transferred.
    pub(crate) async fn enroll(
        &self,
        account: Uuid,
        role: Role,
        id: &str,
        name: &str,
        key: &[u8],
        version: i32,
    ) -> Result<(), StoreError> {
        if !valid_device(id, key, version) || !valid(name, 256) {
            return Err(StoreError::Invalid);
        }
        let now = Utc::now().timestamp();
        let result=sqlx::query("INSERT INTO relay_devices(account_id,kind,id,name,public_key,key_version,created_at,updated_at) SELECT id,?,?,?,?,?,?,? FROM accounts WHERE id=? AND revoked_at IS NULL ON CONFLICT(account_id,kind,id) DO UPDATE SET name=excluded.name,public_key=excluded.public_key,key_version=excluded.key_version,updated_at=excluded.updated_at WHERE relay_devices.public_key IS NULL AND relay_devices.revoked_at IS NULL")
            .bind(kind(role)).bind(id).bind(name).bind(key).bind(version).bind(now).bind(now)
            .bind(account.to_string()).execute(&self.pool).await?;
        if result.rows_affected() != 1 {
            return Err(StoreError::Unavailable);
        }
        Ok(())
    }
    pub(crate) async fn rotate_key(
        &self,
        account: Uuid,
        role: Role,
        id: &str,
        key: &[u8],
        version: i32,
    ) -> Result<(), StoreError> {
        if !valid_device(id, key, version) {
            return Err(StoreError::Invalid);
        }
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let row: Option<(Vec<u8>,i32)> = sqlx::query_as("SELECT d.public_key,d.key_version FROM relay_devices d JOIN accounts a ON a.id=d.account_id WHERE d.account_id=? AND d.kind=? AND d.id=? AND d.revoked_at IS NULL AND a.revoked_at IS NULL AND d.public_key IS NOT NULL")
            .bind(account.to_string()).bind(kind(role)).bind(id).fetch_optional(&mut *tx).await?;
        let Some((current, old)) = row else {
            return Err(StoreError::Unavailable);
        };
        if version < old || (version == old && key != current.as_slice()) {
            return Err(StoreError::KeyConflict);
        }
        if version > old {
            sqlx::query("UPDATE relay_devices SET public_key=?,key_version=?,updated_at=? WHERE account_id=? AND kind=? AND id=?")
                .bind(key).bind(version).bind(Utc::now().timestamp()).bind(account.to_string()).bind(kind(role)).bind(id).execute(&mut *tx).await?;
        }
        tx.commit().await?;
        Ok(())
    }
    pub(crate) async fn set_policy(
        &self,
        account: Uuid,
        role: Role,
        id: &str,
        enabled: bool,
        mcp: McpAccess,
    ) -> Result<(), StoreError> {
        if (role == Role::Mobile || !enabled) && mcp != McpAccess::Off {
            return Err(StoreError::Invalid);
        }
        let result=sqlx::query("UPDATE relay_devices SET relay_enabled=?,mcp_access=?,updated_at=? WHERE account_id=? AND kind=? AND id=? AND revoked_at IS NULL AND public_key IS NOT NULL AND EXISTS(SELECT 1 FROM accounts WHERE id=relay_devices.account_id AND revoked_at IS NULL)")
            .bind(enabled).bind(access_value(mcp)).bind(Utc::now().timestamp()).bind(account.to_string()).bind(kind(role)).bind(id).execute(&self.pool).await?;
        if result.rows_affected() != 1 {
            return Err(StoreError::Unavailable);
        }
        Ok(())
    }
    pub(crate) async fn revoke_device(
        &self,
        account: Uuid,
        role: Role,
        id: &str,
    ) -> Result<(), StoreError> {
        let now = Utc::now().timestamp();
        sqlx::query("UPDATE relay_devices SET revoked_at=COALESCE(revoked_at,?),relay_enabled=0,mcp_access='off',updated_at=? WHERE account_id=? AND kind=? AND id=?")
            .bind(now).bind(now).bind(account.to_string()).bind(kind(role)).bind(id).execute(&self.pool).await?;
        Ok(())
    }
    /// Every device of the account needs a new approval. False without devices.
    pub(crate) async fn forget_device_keys(&self, account: Uuid) -> Result<bool, StoreError> {
        let result = sqlx::query("UPDATE relay_devices SET public_key=NULL,key_version=NULL,relay_enabled=0,mcp_access='off',updated_at=? WHERE account_id=? AND revoked_at IS NULL AND EXISTS(SELECT 1 FROM accounts WHERE id=relay_devices.account_id AND revoked_at IS NULL)")
            .bind(Utc::now().timestamp()).bind(account.to_string()).execute(&self.pool).await?;
        Ok(result.rows_affected() > 0)
    }
    pub(crate) async fn revoke_account(&self, account: Uuid) -> Result<(), StoreError> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let now = Utc::now().timestamp();
        sqlx::query("UPDATE accounts SET revoked_at=COALESCE(revoked_at,?) WHERE id=?")
            .bind(now)
            .bind(account.to_string())
            .execute(&mut *tx)
            .await?;
        sqlx::query("UPDATE relay_devices SET revoked_at=COALESCE(revoked_at,?),relay_enabled=0,mcp_access='off',updated_at=? WHERE account_id=?")
            .bind(now).bind(now).bind(account.to_string()).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }
    /// Only called for signature-verified credentials. Live policy and
    /// single-use insert share a write transaction across processes.
    async fn consume(
        &self,
        identity: &PeerIdentity,
        policy: McpAccess,
    ) -> Result<bool, StoreError> {
        self.consume_inner(identity, policy, false).await
    }

    pub(crate) async fn consume_issued(
        &self,
        identity: &PeerIdentity,
        policy: McpAccess,
    ) -> Result<bool, StoreError> {
        self.consume_inner(identity, policy, true).await
    }

    async fn consume_inner(
        &self,
        identity: &PeerIdentity,
        policy: McpAccess,
        require_session: bool,
    ) -> Result<bool, StoreError> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let now = Utc::now().timestamp();
        if identity.expires <= now
            || identity.expires > now + 150
            || Uuid::parse_str(&identity.jti).map_or(true, |id| id.is_nil())
        {
            return Ok(false);
        }
        if peer_access(&mut tx, identity).await? != Some(policy) {
            return Ok(false);
        }
        if require_session && !issued_session_live(&mut tx, identity, now).await? {
            return Ok(false);
        }
        sqlx::query("DELETE FROM relay_used_grants WHERE expires_at<=?")
            .bind(now)
            .execute(&mut *tx)
            .await?;
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM relay_used_grants")
            .fetch_one(&mut *tx)
            .await?;
        if count >= MAX_USED_GRANTS {
            return Ok(false);
        }
        let result = sqlx::query(
            "INSERT INTO relay_used_grants(jti,expires_at) VALUES(?,?) ON CONFLICT(jti) DO NOTHING",
        )
        .bind(&identity.jti)
        .bind(identity.expires)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(result.rows_affected() == 1)
    }
}

/// Validate both client and target key in one SQL snapshot.
pub(crate) async fn peer_access(
    conn: &mut SqliteConnection,
    identity: &PeerIdentity,
) -> Result<Option<McpAccess>, StoreError> {
    if identity.expires <= Utc::now().timestamp() {
        return Ok(None);
    }
    let Ok(client_key) = URL_SAFE_NO_PAD.decode(&identity.client_key) else {
        return Ok(None);
    };
    let Ok(runtime_key) = URL_SAFE_NO_PAD.decode(&identity.runtime_key) else {
        return Ok(None);
    };
    if !valid_device(&identity.client, &client_key, identity.key_version) || runtime_key.len() != 32
    {
        return Ok(None);
    }
    let itself = identity.client == identity.runtime;
    if (identity.role == Role::Runtime && !itself) || (identity.role == Role::Host && itself) {
        return Ok(None);
    }
    let row: Option<(String,)> = sqlx::query_as(
        "SELECT c.mcp_access FROM relay_devices c JOIN accounts a ON a.id=c.account_id
         JOIN relay_devices r ON r.account_id=c.account_id AND r.kind='runtime' AND r.id=?
         WHERE c.account_id=? AND c.kind=? AND c.id=? AND a.revoked_at IS NULL
           AND c.revoked_at IS NULL AND c.relay_enabled=1 AND r.revoked_at IS NULL AND r.relay_enabled=1
           AND c.key_version=? AND c.public_key=? AND r.public_key=?")
        .bind(&identity.runtime).bind(identity.account.to_string()).bind(kind(identity.role)).bind(&identity.client)
        .bind(identity.key_version).bind(client_key).bind(runtime_key).fetch_optional(conn).await?;
    match row {
        // What MCP clients may do with a Host is not a right of that Host.
        Some(_) if identity.role == Role::Host => Ok(Some(McpAccess::Off)),
        Some((value,)) => Ok(Some(parse_access(&value)?)),
        None => Ok(None),
    }
}
pub(crate) async fn issued_session_live(
    conn: &mut SqliteConnection,
    identity: &PeerIdentity,
    now: i64,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM relay_issued_grants g JOIN refresh_token_families f ON f.id=g.family_id JOIN refresh_tokens t ON t.family_id=f.id AND t.used_at IS NULL WHERE g.jti=? AND g.runtime_id=? AND g.expires_at=? AND g.expires_at>? AND f.account_id=? AND f.client_kind=? AND f.client_id=? AND f.revoked_at IS NULL AND f.absolute_expires_at>? AND t.inactivity_expires_at>?)")
        .bind(&identity.jti).bind(&identity.runtime).bind(identity.expires).bind(now)
        .bind(identity.account.to_string()).bind(kind(identity.role)).bind(&identity.client).bind(now).bind(now).fetch_one(conn).await
}

#[async_trait]
impl RuntimeAuthorizer for SqliteStore {
    async fn authorize(&self, identity: &RuntimeIdentity) -> Result<Option<McpAccess>, ()> {
        let peer = PeerIdentity {
            account: identity.account,
            runtime: identity.runtime.clone(),
            client: identity.runtime.clone(),
            role: Role::Runtime,
            key_version: identity.key_version,
            client_key: identity.public_key.clone(),
            runtime_key: identity.public_key.clone(),
            proven: false,
            jti: String::new(),
            expires: identity.expires,
        };
        let mut conn = self.pool.acquire().await.map_err(|_| ())?;
        peer_access(&mut conn, &peer).await.map_err(|_| ())
    }
    async fn authorize_client(&self, identity: &PeerIdentity) -> Result<bool, ()> {
        if identity.role == Role::Runtime {
            return Ok(false);
        }
        let mut conn = self.pool.acquire().await.map_err(|_| ())?;
        peer_access(&mut conn, identity)
            .await
            .map(|v| v == Some(McpAccess::Off))
            .map_err(|_| ())
    }
    async fn admit_lease(&self, identity: &PeerIdentity, policy: McpAccess) -> Result<bool, ()> {
        self.consume(identity, policy).await.map_err(|_| ())
    }
}

#[cfg(test)]
#[path = "sqlite_store_tests.rs"]
mod tests;
