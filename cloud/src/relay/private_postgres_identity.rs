//! Private identity adapter. Key rotations clear the owner's prior
//! approval; discovery requires a live mobile device and a live relay socket.
use super::identity::{DeviceIdentityRepository, DeviceKey, RuntimeRecord};
use crate::{
    accounts::private_postgres::MAX_DEVICES,
    api_models::ClientKind,
    auth::{private_postgres::require_live, AuthContext},
    error::ApiError,
    mcp_relay::McpRelay,
    private_postgres_store::PrivatePostgresStore,
};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use sqlx::FromRow;

pub(crate) struct PrivatePostgresIdentity<'a> {
    pub store: &'a PrivatePostgresStore,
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
impl DeviceIdentityRepository for PrivatePostgresIdentity<'_> {
    async fn register(&self, auth: &AuthContext, key: &DeviceKey) -> Result<(), ApiError> {
        let mut tx = self.store.write().await?;
        require_live(&mut tx, auth).await?;
        let current:Option<(Option<Vec<u8>>,Option<i32>)>=sqlx::query_as("SELECT public_key,key_version FROM relay_devices WHERE account_id=$1 AND kind=$2 AND id=$3 AND revoked_at IS NULL")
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
            && !sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM relay_devices WHERE account_id=$1 AND revoked_at IS NULL AND (relay_enabled OR (kind='runtime' AND public_key IS NOT NULL)))")
                .bind(auth.account_id.to_string()).fetch_one(&mut *tx).await?;
        sqlx::query("UPDATE relay_devices SET public_key=$1,key_version=$2,updated_at=$3,relay_enabled=CASE WHEN $4 THEN TRUE WHEN $5 THEN FALSE ELSE relay_enabled END,mcp_access=CASE WHEN $6 THEN 'off' ELSE mcp_access END WHERE account_id=$7 AND kind=$8 AND id=$9")
            .bind(&key.bytes).bind(key.version).bind(Utc::now().timestamp()).bind(first_host).bind(changed).bind(changed)
            .bind(auth.account_id.to_string()).bind(auth.client_kind.as_str()).bind(&auth.client_id).execute(&mut *tx).await?;
        if let (Some(name), ClientKind::Runtime) = (&key.name, auth.client_kind) {
            sqlx::query(
                "UPDATE relay_devices SET name=$1 WHERE account_id=$2 AND kind='runtime' AND id=$3",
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
        let mut tx = self.store.read().await?;
        require_live(&mut tx, auth).await?;
        let enabled:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM relay_devices WHERE account_id=$1 AND kind='mobile' AND id=$2 AND relay_enabled=TRUE AND public_key IS NOT NULL AND revoked_at IS NULL)")
            .bind(auth.account_id.to_string()).bind(&auth.client_id).fetch_one(&mut *tx).await?;
        if !enabled {
            return Err(denied());
        }
        let rows:Vec<RuntimeRow>=sqlx::query_as("SELECT id,name,updated_at,public_key,key_version FROM relay_devices WHERE account_id=$1 AND kind='runtime' AND relay_enabled=TRUE AND public_key IS NOT NULL AND revoked_at IS NULL ORDER BY name,id LIMIT $2")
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
