//! Private PostgreSQL store. Dedicated schema; serialized writes and consistent read snapshots.
use crate::sqlite_store::StoreError;
use crate::{
    mcp_relay::McpAccess,
    mobile_relay::{PeerIdentity, Role},
};
use anyhow::{ensure, Context};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use chrono::Utc;
use sqlx::{postgres::PgPoolOptions, PgConnection, PgPool, Postgres, Transaction};
use std::time::Duration;
use uuid::Uuid;

const MAX_USED_GRANTS: i64 = 8192;
#[derive(Clone)]
pub(crate) struct PrivatePostgresStore {
    pool: PgPool,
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
impl PrivatePostgresStore {
    pub(crate) fn pool(&self) -> &PgPool {
        &self.pool
    }
    async fn connect(url: &str) -> anyhow::Result<PgPool> {
        crate::database::validate_postgres_url(url)?;
        let pool = PgPoolOptions::new()
            .max_connections(4)
            .acquire_timeout(Duration::from_secs(5))
            .after_connect(|conn, _| {
                Box::pin(async move {
                    sqlx::query("SET search_path TO alera_private, pg_catalog")
                        .execute(&mut *conn)
                        .await?;
                    sqlx::query("SET statement_timeout TO '8s'")
                        .execute(&mut *conn)
                        .await?;
                    sqlx::query("SET lock_timeout TO '5s'")
                        .execute(&mut *conn)
                        .await?;
                    Ok(())
                })
            })
            .connect(url)
            .await
            .context("connect private PostgreSQL")?;
        Ok(pool)
    }
    pub(crate) async fn init(url: &str) -> anyhow::Result<Self> {
        let pool = Self::connect(url).await?;
        let occupied:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM pg_catalog.pg_class c JOIN pg_catalog.pg_namespace n ON n.oid=c.relnamespace WHERE n.nspname NOT IN ('pg_catalog','information_schema') AND n.nspname NOT LIKE 'pg_%' AND c.relkind IN ('r','p','v','m','f')) OR to_regnamespace('alera_private') IS NOT NULL").fetch_one(&pool).await?;
        ensure!(
            !occupied,
            "private PostgreSQL init requires an empty dedicated database"
        );
        sqlx::query("CREATE SCHEMA alera_private")
            .execute(&pool)
            .await?;
        sqlx::migrate!("./private_postgres_migrations")
            .run(&pool)
            .await?;
        Ok(Self { pool })
    }
    pub(crate) async fn open_existing(url: &str) -> anyhow::Result<Self> {
        let pool = Self::connect(url).await?;
        let private:bool=sqlx::query_scalar("SELECT to_regclass('alera_private.private_store_guard') IS NOT NULL AND to_regclass('alera_private._sqlx_migrations') IS NOT NULL AND to_regclass('public.accounts') IS NULL").fetch_one(&pool).await?;
        ensure!(private,"not an initialized private PostgreSQL database; run private init on a dedicated database");
        let marker: i32 = sqlx::query_scalar("SELECT id FROM private_store_guard WHERE id=1")
            .fetch_one(&pool)
            .await?;
        ensure!(marker == 1, "invalid private store marker");
        Ok(Self { pool })
    }
    pub(crate) async fn open(url: &str) -> anyhow::Result<Self> {
        let store = Self::open_existing(url).await?;
        sqlx::migrate!("./private_postgres_migrations")
            .run(store.pool())
            .await?;
        Ok(store)
    }
    // All private writers take this same lock, even across independent pools.
    pub(crate) async fn write(&self) -> Result<Transaction<'_, Postgres>, sqlx::Error> {
        let mut tx = self.pool.begin().await?;
        let _: i32 = sqlx::query_scalar("SELECT id FROM private_store_guard WHERE id=1 FOR UPDATE")
            .fetch_one(&mut *tx)
            .await?;
        Ok(tx)
    }
    pub(crate) async fn read(&self) -> Result<Transaction<'_, Postgres>, sqlx::Error> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .execute(&mut *tx)
            .await?;
        Ok(tx)
    }
    pub(crate) async fn close(&self) {
        self.pool.close().await;
    }

    pub(crate) async fn create_account(&self, id: Uuid, email: &str) -> Result<(), StoreError> {
        if id.is_nil() || !valid(email, 320) {
            return Err(StoreError::Invalid);
        }
        let mut tx = self.write().await?;
        sqlx::query("INSERT INTO accounts(id,primary_email,created_at) VALUES($1,$2,$3)")
            .bind(id.to_string())
            .bind(email)
            .bind(Utc::now().timestamp())
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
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
        let mut tx = self.write().await?;
        let result = sqlx::query("INSERT INTO account_identities(provider,provider_user_id,account_id) SELECT $1,$2,id FROM accounts WHERE id=$3 AND revoked_at IS NULL")
            .bind(provider).bind(subject).bind(account.to_string()).execute(&mut *tx).await?;
        if result.rows_affected() != 1 {
            return Err(StoreError::Unavailable);
        }
        tx.commit().await?;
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
        let mut tx = self.write().await?;
        let result=sqlx::query("INSERT INTO relay_devices(account_id,kind,id,name,public_key,key_version,created_at,updated_at) SELECT id,$1,$2,$3,$4,$5,$6,$7 FROM accounts WHERE id=$8 AND revoked_at IS NULL ON CONFLICT(account_id,kind,id) DO UPDATE SET name=excluded.name,public_key=excluded.public_key,key_version=excluded.key_version,updated_at=excluded.updated_at WHERE relay_devices.public_key IS NULL AND relay_devices.revoked_at IS NULL")
            .bind(kind(role)).bind(id).bind(name).bind(key).bind(version).bind(now).bind(now)
            .bind(account.to_string()).execute(&mut *tx).await?;
        if result.rows_affected() != 1 {
            return Err(StoreError::Unavailable);
        }
        tx.commit().await?;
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
        let mut tx = self.write().await?;
        let row: Option<(Vec<u8>,i32)> = sqlx::query_as("SELECT d.public_key,d.key_version FROM relay_devices d JOIN accounts a ON a.id=d.account_id WHERE d.account_id=$1 AND d.kind=$2 AND d.id=$3 AND d.revoked_at IS NULL AND a.revoked_at IS NULL AND d.public_key IS NOT NULL")
            .bind(account.to_string()).bind(kind(role)).bind(id).fetch_optional(&mut *tx).await?;
        let Some((current, old)) = row else {
            return Err(StoreError::Unavailable);
        };
        if version < old || (version == old && key != current.as_slice()) {
            return Err(StoreError::KeyConflict);
        }
        if version > old {
            sqlx::query("UPDATE relay_devices SET public_key=$1,key_version=$2,updated_at=$3,relay_enabled=FALSE,mcp_access='off' WHERE account_id=$4 AND kind=$5 AND id=$6")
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
        let mut tx = self.write().await?;
        let result=sqlx::query("UPDATE relay_devices SET relay_enabled=$1,mcp_access=$2,updated_at=$3 WHERE account_id=$4 AND kind=$5 AND id=$6 AND revoked_at IS NULL AND public_key IS NOT NULL AND EXISTS(SELECT 1 FROM accounts WHERE id=relay_devices.account_id AND revoked_at IS NULL)")
            .bind(enabled).bind(access_value(mcp)).bind(Utc::now().timestamp()).bind(account.to_string()).bind(kind(role)).bind(id).execute(&mut *tx).await?;
        if result.rows_affected() != 1 {
            return Err(StoreError::Unavailable);
        }
        tx.commit().await?;
        Ok(())
    }
    pub(crate) async fn revoke_device(
        &self,
        account: Uuid,
        role: Role,
        id: &str,
    ) -> Result<(), StoreError> {
        let now = Utc::now().timestamp();
        let mut tx = self.write().await?;
        sqlx::query("UPDATE relay_devices SET revoked_at=COALESCE(revoked_at,$1),relay_enabled=FALSE,mcp_access='off',updated_at=$2 WHERE account_id=$3 AND kind=$4 AND id=$5")
            .bind(now).bind(now).bind(account.to_string()).bind(kind(role)).bind(id).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }
    /// Every device of the account needs a new approval. False without devices.
    pub(crate) async fn forget_device_keys(&self, account: Uuid) -> Result<bool, StoreError> {
        let mut tx = self.write().await?;
        let result = sqlx::query("UPDATE relay_devices SET public_key=NULL,key_version=NULL,relay_enabled=FALSE,mcp_access='off',updated_at=$1 WHERE account_id=$2 AND revoked_at IS NULL AND EXISTS(SELECT 1 FROM accounts WHERE id=relay_devices.account_id AND revoked_at IS NULL)")
            .bind(Utc::now().timestamp()).bind(account.to_string()).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(result.rows_affected() > 0)
    }
    pub(crate) async fn revoke_account(&self, account: Uuid) -> Result<(), StoreError> {
        let mut tx = self.write().await?;
        let now = Utc::now().timestamp();
        sqlx::query("UPDATE accounts SET revoked_at=COALESCE(revoked_at,$1) WHERE id=$2")
            .bind(now)
            .bind(account.to_string())
            .execute(&mut *tx)
            .await?;
        sqlx::query("UPDATE relay_devices SET revoked_at=COALESCE(revoked_at,$1),relay_enabled=FALSE,mcp_access='off',updated_at=$2 WHERE account_id=$3")
            .bind(now).bind(now).bind(account.to_string()).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }
    pub(crate) async fn consume_issued(
        &self,
        identity: &PeerIdentity,
        policy: McpAccess,
    ) -> Result<bool, StoreError> {
        let mut tx = self.write().await?;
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
        if !issued_session_live(&mut tx, identity, now).await? {
            return Ok(false);
        }
        sqlx::query("DELETE FROM relay_used_grants WHERE expires_at<=$1")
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
            "INSERT INTO relay_used_grants(jti,expires_at) VALUES($1,$2) ON CONFLICT(jti) DO NOTHING",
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
    conn: &mut PgConnection,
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
         JOIN relay_devices r ON r.account_id=c.account_id AND r.kind='runtime' AND r.id=$1
         WHERE c.account_id=$2 AND c.kind=$3 AND c.id=$4 AND a.revoked_at IS NULL
           AND c.revoked_at IS NULL AND c.relay_enabled=TRUE AND r.revoked_at IS NULL AND r.relay_enabled=TRUE
           AND c.key_version=$5 AND c.public_key=$6 AND r.public_key=$7")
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
    conn: &mut PgConnection,
    identity: &PeerIdentity,
    now: i64,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM relay_issued_grants g JOIN refresh_token_families f ON f.id=g.family_id JOIN refresh_tokens t ON t.family_id=f.id AND t.used_at IS NULL WHERE g.jti=$1 AND g.runtime_id=$2 AND g.expires_at=$3 AND g.expires_at>$4 AND f.account_id=$5 AND f.client_kind=$6 AND f.client_id=$7 AND f.revoked_at IS NULL AND f.absolute_expires_at>$8 AND t.inactivity_expires_at>$9)")
        .bind(&identity.jti).bind(&identity.runtime).bind(identity.expires).bind(now)
        .bind(identity.account.to_string()).bind(kind(identity.role)).bind(&identity.client).bind(now).bind(now).fetch_one(conn).await
}
