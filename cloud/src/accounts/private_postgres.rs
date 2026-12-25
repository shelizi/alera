//! Private account adapter. All protected reads use the same session-checked
//! snapshot, and summaries during login/rotation use the caller's transaction.
use super::service::{self, AccountRepository, AccountSnapshot, DeviceRecord, IdentityRecord};
use crate::{
    api_models::{AccountSummary, ClientKind, QuotaSummary},
    auth::{private_postgres::require_live, AuthContext},
    error::ApiError,
    private_postgres_store::PrivatePostgresStore,
};
use async_trait::async_trait;
use chrono::DateTime;
use sqlx::{FromRow, PgConnection};
use uuid::Uuid;

pub(crate) const MAX_DEVICES: i64 = 256;
pub(crate) struct PrivatePostgresAccounts<'a>(pub &'a PrivatePostgresStore);

pub(crate) async fn account_summary(
    conn: &mut PgConnection,
    account: Uuid,
) -> Result<AccountSummary, ApiError> {
    let email: String =
        sqlx::query_scalar("SELECT primary_email FROM accounts WHERE id=$1 AND revoked_at IS NULL")
            .bind(account.to_string())
            .fetch_optional(&mut *conn)
            .await?
            .ok_or_else(|| {
                ApiError::forbidden(
                    "private_account_required",
                    "This account or device is not authorized on this server.",
                )
            })?;
    let identities:Vec<IdentityRecord>=sqlx::query_as("SELECT provider,COALESCE(email,'') AS email,email_verified FROM account_identities WHERE account_id=$1 ORDER BY provider,provider_user_id")
        .bind(account.to_string()).fetch_all(conn).await?;
    Ok(service::summary(account, email, identities))
}
#[derive(FromRow)]
struct DeviceRow {
    kind: String,
    id: String,
    name: String,
    updated_at: i64,
}
#[async_trait]
impl AccountRepository for PrivatePostgresAccounts<'_> {
    async fn snapshot(&self, auth: &AuthContext) -> Result<AccountSnapshot, ApiError> {
        let mut tx = self.0.read().await?;
        require_live(&mut tx, auth).await?;
        let account = account_summary(&mut tx, auth.account_id).await?;
        // A device id is part of what an unapproved session must not learn.
        let rows:Vec<DeviceRow>=sqlx::query_as("SELECT kind,id,name,updated_at FROM relay_devices d WHERE account_id=$1 AND revoked_at IS NULL AND ((kind=$2 AND id=$3) OR EXISTS(SELECT 1 FROM relay_devices me WHERE me.account_id=$1 AND me.kind=$2 AND me.id=$3 AND me.relay_enabled=TRUE AND me.public_key IS NOT NULL AND me.revoked_at IS NULL)) ORDER BY kind,name,id LIMIT $4")
            .bind(auth.account_id.to_string()).bind(auth.client_kind.as_str()).bind(&auth.client_id).bind(MAX_DEVICES).fetch_all(&mut *tx).await?;
        let devices = rows
            .into_iter()
            .map(|d| {
                let kind: ClientKind = d
                    .kind
                    .parse()
                    .map_err(|_| ApiError::internal(anyhow::anyhow!("invalid device kind")))?;
                let last_seen_at = DateTime::from_timestamp(d.updated_at, 0)
                    .ok_or_else(|| ApiError::internal(anyhow::anyhow!("invalid timestamp")))?;
                Ok(DeviceRecord {
                    kind,
                    id: d.id,
                    name: d.name,
                    last_seen_at,
                })
            })
            .collect::<Result<Vec<_>, ApiError>>()?;
        tx.commit().await?;
        // No push service in the private deployment.
        Ok(AccountSnapshot {
            account,
            devices,
            quota: QuotaSummary {
                daily_used: 0,
                daily_limit: 0,
                hourly_limit: 0,
                burst_limit: 0,
            },
        })
    }
}
