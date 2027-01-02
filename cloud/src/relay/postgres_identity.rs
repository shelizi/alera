//! Hosted identity adapter. The unique constraint serializes first-time
//! registration; the row lock serializes later version checks.
use super::identity::{DeviceIdentityRepository, DeviceKey, RuntimeRecord};
use crate::{
    api_models::ClientKind,
    auth::{postgres_access, AuthContext},
    error::ApiError,
};
use async_trait::async_trait;
use chrono::{Duration, Utc};
use sqlx::PgPool;

pub(super) const ACTIVE_RUNTIME_SECONDS: i64 = 180;
pub(super) struct PostgresIdentity<'a>(pub &'a PgPool);
#[async_trait]
impl DeviceIdentityRepository for PostgresIdentity<'_> {
    async fn register(&self, auth: &AuthContext, key: &DeviceKey) -> Result<(), ApiError> {
        let mut tx = self.0.begin().await?;
        postgres_access::require_live(&mut tx, auth).await?;
        let now = Utc::now();
        // Insert the initial key only if absent. ON CONFLICT waits for a
        // concurrent insertion; never use an unchecked last-writer-wins UPSERT.
        sqlx::query("INSERT INTO relay_identities(account_id,client_kind,client_id,public_key,key_version,created_at,updated_at,revoked_at) VALUES($1,$2,$3,$4,$5,$6,$6,NULL) ON CONFLICT(account_id,client_kind,client_id) DO NOTHING")
            .bind(auth.account_id).bind(auth.client_kind.as_str()).bind(&auth.client_id)
            .bind(&key.bytes).bind(key.version).bind(now).execute(&mut *tx).await?;
        let (old_key,old_version):(Vec<u8>,i32)=sqlx::query_as("SELECT public_key,key_version FROM relay_identities WHERE account_id=$1 AND client_kind=$2 AND client_id=$3 FOR UPDATE")
            .bind(auth.account_id).bind(auth.client_kind.as_str()).bind(&auth.client_id).fetch_one(&mut *tx).await?;
        postgres_access::require_live(&mut tx, auth).await?;
        key.check_existing(Some(&old_key), Some(old_version))?;
        sqlx::query("UPDATE relay_identities SET public_key=$4,key_version=$5,updated_at=$6,revoked_at=NULL WHERE account_id=$1 AND client_kind=$2 AND client_id=$3")
            .bind(auth.account_id).bind(auth.client_kind.as_str()).bind(&auth.client_id)
            .bind(&key.bytes).bind(key.version).bind(now).execute(&mut *tx).await?;
        if auth.client_kind == ClientKind::Runtime {
            sqlx::query("UPDATE runtimes SET last_seen_at=$2 WHERE id=$1 AND account_id=$3")
                .bind(&auth.client_id)
                .bind(now)
                .bind(auth.account_id)
                .execute(&mut *tx)
                .await?;
            if let Some(name) = &key.name {
                sqlx::query("UPDATE runtimes SET name=$2 WHERE id=$1 AND account_id=$3")
                    .bind(&auth.client_id)
                    .bind(name)
                    .bind(auth.account_id)
                    .execute(&mut *tx)
                    .await?;
            }
        } else {
            sqlx::query("UPDATE mobile_devices SET last_seen_at=$3 WHERE account_id=$1 AND id=$2")
                .bind(auth.account_id)
                .bind(&auth.client_id)
                .bind(now)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(())
    }
    async fn discover(&self, auth: &AuthContext) -> Result<Vec<RuntimeRecord>, ApiError> {
        let mut tx = self.0.begin().await?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .execute(&mut *tx)
            .await?;
        postgres_access::require_live(&mut tx, auth).await?;
        let cutoff = Utc::now() - Duration::seconds(ACTIVE_RUNTIME_SECONDS);
        let rows=sqlx::query_as("SELECT r.id,r.name,r.last_seen_at,i.public_key,i.key_version FROM runtimes r JOIN relay_identities i ON i.account_id=r.account_id AND i.client_kind='runtime' AND i.client_id=r.id AND i.revoked_at IS NULL WHERE r.account_id=$1 AND r.last_seen_at>$2 AND r.transferred_at IS NULL ORDER BY r.name,r.id")
            .bind(auth.account_id).bind(cutoff).fetch_all(&mut *tx).await?;
        tx.commit().await?;
        Ok(rows)
    }
}
