//! Hosted account read adapter. Preserve native quota and ordering.
use super::service::{self, AccountRepository, AccountSnapshot, DeviceRecord, IdentityRecord};
use crate::{
    api_models::{AccountSummary, ClientKind, QuotaSummary},
    auth::{postgres_access, AuthContext},
    config::LimitsConfig,
    error::ApiError,
};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use sqlx::{FromRow, PgConnection, PgPool};
use uuid::Uuid;

pub(super) struct PostgresAccounts<'a> {
    pub pool: &'a PgPool,
    pub limits: &'a LimitsConfig,
}
#[derive(FromRow)]
struct DeviceRow {
    id: String,
    name: String,
    last_seen_at: DateTime<Utc>,
}
impl DeviceRow {
    fn record(self, kind: ClientKind) -> DeviceRecord {
        DeviceRecord {
            kind,
            id: self.id,
            name: self.name,
            last_seen_at: self.last_seen_at,
        }
    }
}

pub(crate) async fn summary(
    conn: &mut PgConnection,
    account_id: Uuid,
) -> Result<AccountSummary, ApiError> {
    let email:String=sqlx::query_scalar("SELECT primary_email FROM accounts WHERE id=$1 AND deleted_at IS NULL AND banned_at IS NULL")
        .bind(account_id).fetch_optional(&mut *conn).await?
        .ok_or_else(||ApiError::unauthorized("account_unavailable","The Alera account is unavailable."))?;
    let identities:Vec<IdentityRecord>=sqlx::query_as("SELECT provider,email,email_verified FROM account_identities WHERE account_id=$1 ORDER BY linked_at")
        .bind(account_id).fetch_all(conn).await?;
    Ok(service::summary(account_id, email, identities))
}

pub async fn load_account_summary(
    pool: &PgPool,
    account_id: Uuid,
) -> Result<AccountSummary, ApiError> {
    let mut tx = pool.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *tx)
        .await?;
    let result = summary(&mut tx, account_id).await?;
    tx.commit().await?;
    Ok(result)
}

#[async_trait]
impl AccountRepository for PostgresAccounts<'_> {
    async fn snapshot(&self, auth: &AuthContext) -> Result<AccountSnapshot, ApiError> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .execute(&mut *tx)
            .await?;
        postgres_access::require_live(&mut tx, auth).await?;
        let account = summary(&mut tx, auth.account_id).await?;
        let runtimes: Vec<DeviceRow> = sqlx::query_as(
            "SELECT id,name,last_seen_at FROM runtimes WHERE account_id=$1 ORDER BY created_at",
        )
        .bind(auth.account_id)
        .fetch_all(&mut *tx)
        .await?;
        let mobiles:Vec<DeviceRow>=sqlx::query_as("SELECT id,name,last_seen_at FROM mobile_devices WHERE account_id=$1 AND revoked_at IS NULL ORDER BY created_at")
            .bind(auth.account_id).fetch_all(&mut *tx).await?;
        let daily_used = sqlx::query_scalar::<_, i32>(
            "SELECT count FROM push_quota_daily WHERE account_id=$1 AND day=CURRENT_DATE",
        )
        .bind(auth.account_id)
        .fetch_optional(&mut *tx)
        .await?
        .unwrap_or_default();
        let devices = runtimes
            .into_iter()
            .map(|d| d.record(ClientKind::Runtime))
            .chain(mobiles.into_iter().map(|d| d.record(ClientKind::Mobile)))
            .collect();
        tx.commit().await?;
        Ok(AccountSnapshot {
            account,
            devices,
            quota: QuotaSummary {
                daily_used,
                daily_limit: self.limits.push_daily,
                hourly_limit: self.limits.push_hourly,
                burst_limit: self.limits.push_burst,
            },
        })
    }
}
