//! Private identity adapter. Key rotations clear the owner's prior
//! approval; discovery requires a live mobile device and a live relay socket.
use super::identity::{DeviceIdentityRepository, DeviceKey, RuntimeRecord};
use crate::{
    accounts::sqlite::MAX_DEVICES,
    api_models::ClientKind,
    auth::{sqlite::require_live, AuthContext},
    error::ApiError,
    mcp_relay::McpRelay,
    sqlite_store::SqliteStore,
};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use sqlx::FromRow;

pub(crate) struct SqliteIdentity<'a> {
    pub store: &'a SqliteStore,
    pub relay: &'a McpRelay,
}
fn denied() -> ApiError {
    ApiError::forbidden(
        "relay_disabled",
        "Relay access requires an approved registered device.",
    )
}
#[derive(FromRow)]
struct RuntimeRow {
    id: String,
    name: String,
    updated_at: i64,
    public_key: Vec<u8>,
    key_version: i32,
}

#[async_trait]
impl DeviceIdentityRepository for SqliteIdentity<'_> {
    async fn register(&self, auth: &AuthContext, key: &DeviceKey) -> Result<(), ApiError> {
        let mut tx = self.store.pool().begin_with("BEGIN IMMEDIATE").await?;
        require_live(&mut tx, auth).await?;
        let current:Option<(Option<Vec<u8>>,Option<i32>)>=sqlx::query_as("SELECT public_key,key_version FROM relay_devices WHERE account_id=? AND kind=? AND id=? AND revoked_at IS NULL")
            .bind(auth.account_id.to_string()).bind(auth.client_kind.as_str()).bind(&auth.client_id).fetch_optional(&mut *tx).await?;
        let Some((old_key, old_version)) = current else {
            return Err(denied());
        };
        let changed = key.check_existing(old_key.as_deref(), old_version)?;
        // The first desktop of an account has nobody to approve it. A Host that
        // was turned off or changed its key is not a first one, and neither is
        // one beside another keyed Host: it could approve that Host again.
        let first_host = old_key.is_none()
            && auth.client_kind == ClientKind::Runtime
            && !sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM relay_devices WHERE account_id=? AND revoked_at IS NULL AND (relay_enabled=1 OR (kind='runtime' AND public_key IS NOT NULL)))")
                .bind(auth.account_id.to_string()).fetch_one(&mut *tx).await?;
        sqlx::query("UPDATE relay_devices SET public_key=?,key_version=?,updated_at=?,relay_enabled=CASE WHEN ? THEN 1 WHEN ? THEN 0 ELSE relay_enabled END,mcp_access=CASE WHEN ? THEN 'off' ELSE mcp_access END WHERE account_id=? AND kind=? AND id=?")
            .bind(&key.bytes).bind(key.version).bind(Utc::now().timestamp()).bind(first_host).bind(changed).bind(changed)
            .bind(auth.account_id.to_string()).bind(auth.client_kind.as_str()).bind(&auth.client_id).execute(&mut *tx).await?;
        if let (Some(name), ClientKind::Runtime) = (&key.name, auth.client_kind) {
            sqlx::query(
                "UPDATE relay_devices SET name=? WHERE account_id=? AND kind='runtime' AND id=?",
            )
            .bind(name)
            .bind(auth.account_id.to_string())
            .bind(&auth.client_id)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }
    async fn discover(&self, auth: &AuthContext) -> Result<Vec<RuntimeRecord>, ApiError> {
        let online = self.relay.online_runtimes(auth.account_id);
        let mut tx = self.store.pool().begin().await?;
        require_live(&mut tx, auth).await?;
        let enabled:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM relay_devices WHERE account_id=? AND kind='mobile' AND id=? AND relay_enabled=1 AND public_key IS NOT NULL AND revoked_at IS NULL)")
            .bind(auth.account_id.to_string()).bind(&auth.client_id).fetch_one(&mut *tx).await?;
        if !enabled {
            return Err(denied());
        }
        let rows:Vec<RuntimeRow>=sqlx::query_as("SELECT id,name,updated_at,public_key,key_version FROM relay_devices WHERE account_id=? AND kind='runtime' AND relay_enabled=1 AND public_key IS NOT NULL AND revoked_at IS NULL ORDER BY name,id LIMIT ?")
            .bind(auth.account_id.to_string()).bind(MAX_DEVICES).fetch_all(&mut *tx).await?;
        tx.commit().await?;
        rows.into_iter()
            .filter(|r| online.contains(&r.id))
            .map(|r| {
                Ok(RuntimeRecord {
                    id: r.id,
                    name: r.name,
                    last_seen_at: DateTime::from_timestamp(r.updated_at, 0)
                        .ok_or_else(|| ApiError::internal(anyhow::anyhow!("invalid timestamp")))?,
                    public_key: r.public_key,
                    key_version: r.key_version,
                })
            })
            .collect()
    }
}
