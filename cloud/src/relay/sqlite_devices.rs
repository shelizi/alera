//! Private SQLite adapter for owner device management. Changes and the check
//! of the acting device share one write transaction.
use super::devices::{
    not_approved, ApprovedDevice, DeviceChange, DeviceRecord, DeviceRepository, ProvenChange,
};
use crate::{
    accounts::sqlite::MAX_DEVICES,
    auth::{sqlite::require_live, AuthContext},
    error::ApiError,
    sqlite_store::SqliteStore,
};
use async_trait::async_trait;
use chrono::Utc;
use sqlx::SqliteConnection;

pub(crate) struct SqliteDevices<'a>(pub &'a SqliteStore);

async fn approved(
    conn: &mut SqliteConnection,
    auth: &AuthContext,
) -> Result<ApprovedDevice, ApiError> {
    require_live(&mut *conn, auth).await?;
    sqlx::query_as("SELECT public_key,mcp_access<>'off' AS proof_required FROM relay_devices WHERE account_id=? AND kind=? AND id=? AND relay_enabled=1 AND public_key IS NOT NULL AND revoked_at IS NULL")
        .bind(auth.account_id.to_string()).bind(auth.client_kind.as_str()).bind(&auth.client_id)
        .fetch_optional(conn).await?.ok_or_else(not_approved)
}

#[async_trait]
impl DeviceRepository for SqliteDevices<'_> {
    async fn approved_device(&self, auth: &AuthContext) -> Result<ApprovedDevice, ApiError> {
        let mut tx = self.0.pool().begin().await?;
        approved(&mut tx, auth).await
    }
    async fn list(&self, auth: &AuthContext) -> Result<Vec<DeviceRecord>, ApiError> {
        let mut tx = self.0.pool().begin().await?;
        approved(&mut tx, auth).await?;
        Ok(sqlx::query_as("SELECT kind,id,name,public_key,relay_enabled,created_at,updated_at,last_connected_at,last_ip FROM relay_devices WHERE account_id=? AND revoked_at IS NULL ORDER BY name,id LIMIT ?")
            .bind(auth.account_id.to_string()).bind(MAX_DEVICES).fetch_all(&mut *tx).await?)
    }
    async fn apply(&self, auth: &AuthContext, change: &ProvenChange) -> Result<bool, ApiError> {
        let mut tx = self.0.pool().begin_with("BEGIN IMMEDIATE").await?;
        if approved(&mut tx, auth).await?.public_key != change.actor_key {
            return Err(not_approved());
        }
        let query = match &change.change {
            DeviceChange::Approve { reviewed_key } => sqlx::query("UPDATE relay_devices SET relay_enabled=1 WHERE public_key=? AND account_id=? AND kind=? AND id=? AND revoked_at IS NULL").bind(reviewed_key),
            DeviceChange::Disable => sqlx::query("UPDATE relay_devices SET relay_enabled=0,mcp_access='off' WHERE account_id=? AND kind=? AND id=? AND revoked_at IS NULL"),
            DeviceChange::Rename { name } => sqlx::query("UPDATE relay_devices SET name=? WHERE account_id=? AND kind=? AND id=? AND revoked_at IS NULL").bind(name),
            DeviceChange::Remove => sqlx::query("UPDATE relay_devices SET revoked_at=?,relay_enabled=0,mcp_access='off' WHERE account_id=? AND kind=? AND id=? AND revoked_at IS NULL").bind(Utc::now().timestamp()),
        };
        let result = query
            .bind(auth.account_id.to_string())
            .bind(change.kind.as_str())
            .bind(&change.id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(result.rows_affected() == 1)
    }
}
