//! PostgreSQL adapter. Keep the row lock and SQL transaction in this layer.
use super::service::{
    ConfigurationKind, ConfigurationRepository, PreparedPublish, Revision, RevisionMetadata,
    HISTORY_LIMIT,
};
use crate::{auth::AuthContext, error::ApiError};
use async_trait::async_trait;
use sqlx::PgPool;

pub(super) struct PostgresConfiguration<'a>(pub &'a PgPool);

#[async_trait]
impl ConfigurationRepository for PostgresConfiguration<'_> {
    fn kind(&self) -> ConfigurationKind {
        ConfigurationKind::Settings
    }
    async fn admit(&self, auth: &AuthContext, operation: &str, limit: i32) -> Result<(), ApiError> {
        let count: Option<i32> = sqlx::query_scalar("INSERT INTO configuration_request_limits (account_id, operation) VALUES ($1, $2) ON CONFLICT (account_id, operation) DO UPDATE SET window_started_at = CASE WHEN configuration_request_limits.window_started_at <= now() - interval '1 minute' THEN now() ELSE configuration_request_limits.window_started_at END, request_count = CASE WHEN configuration_request_limits.window_started_at <= now() - interval '1 minute' THEN 1 ELSE configuration_request_limits.request_count + 1 END WHERE configuration_request_limits.window_started_at <= now() - interval '1 minute' OR configuration_request_limits.request_count < $3 RETURNING request_count")
            .bind(auth.account_id).bind(operation).bind(limit).fetch_optional(self.0).await?;
        if count.is_none() {
            return Err(ApiError::too_many(
                "configuration_rate_limited",
                "Too many configuration requests. Try again in a minute.",
            ));
        }
        Ok(())
    }

    async fn head(&self, auth: &AuthContext) -> Result<Option<Revision>, ApiError> {
        Ok(sqlx::query_as("SELECT revision, document::text AS document, device_name, summary, created_at, request_hash FROM configuration_revisions WHERE account_id = $1 ORDER BY revision DESC LIMIT 1")
            .bind(auth.account_id).fetch_optional(self.0).await?)
    }

    async fn history(&self, auth: &AuthContext) -> Result<Vec<RevisionMetadata>, ApiError> {
        Ok(sqlx::query_as("SELECT revision, device_name, summary, created_at FROM configuration_revisions WHERE account_id = $1 ORDER BY revision DESC LIMIT $2")
            .bind(auth.account_id).bind(HISTORY_LIMIT).fetch_all(self.0).await?)
    }

    async fn revision(
        &self,
        auth: &AuthContext,
        revision: i64,
    ) -> Result<Option<Revision>, ApiError> {
        Ok(sqlx::query_as("SELECT revision, document::text AS document, device_name, summary, created_at, request_hash FROM configuration_revisions WHERE account_id = $1 AND revision = $2")
            .bind(auth.account_id).bind(revision).fetch_optional(self.0).await?)
    }

    async fn publish(
        &self,
        auth: &AuthContext,
        publish: PreparedPublish,
    ) -> Result<Revision, ApiError> {
        let mut tx = self.0.begin().await?;
        sqlx::query(
            "INSERT INTO configuration_heads (account_id) VALUES ($1) ON CONFLICT DO NOTHING",
        )
        .bind(auth.account_id)
        .execute(&mut *tx)
        .await?;
        let current: i64 = sqlx::query_scalar(
            "SELECT revision FROM configuration_heads WHERE account_id = $1 FOR UPDATE",
        )
        .bind(auth.account_id)
        .fetch_one(&mut *tx)
        .await?;
        let prior: Option<Revision> = sqlx::query_as("SELECT revision, document::text AS document, device_name, summary, created_at, request_hash FROM configuration_revisions WHERE account_id = $1 AND operation_id = $2")
            .bind(auth.account_id).bind(publish.request.operation_id).fetch_optional(&mut *tx).await?;
        if let Some(prior) = prior {
            publish.verify_retry(&prior.request_hash)?;
            tx.commit().await?;
            return Ok(prior);
        }
        let next = publish.next_revision(current)?;
        let request = publish.request;
        let row: Revision = sqlx::query_as("INSERT INTO configuration_revisions (account_id, revision, operation_id, request_hash, document, device_name, client_id, summary) VALUES ($1, $2, $3, $4, $5::jsonb, $6, $7, $8) RETURNING revision, document::text AS document, device_name, summary, created_at, request_hash")
            .bind(auth.account_id).bind(next).bind(request.operation_id).bind(publish.fingerprint)
            .bind(publish.document).bind(request.device_name).bind(&auth.client_id).bind(request.summary)
            .fetch_one(&mut *tx).await?;
        sqlx::query("UPDATE configuration_heads SET revision = $2 WHERE account_id = $1")
            .bind(auth.account_id)
            .bind(next)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM configuration_revisions WHERE account_id = $1 AND revision <= $2")
            .bind(auth.account_id)
            .bind(next - HISTORY_LIMIT)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(row)
    }
}
