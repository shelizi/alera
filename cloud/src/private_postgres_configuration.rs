//! PostgreSQL adapter of the shared configuration repository. Use BEGIN IMMEDIATE
//! for mutation and rate budgets, and recheck live sessions inside transactions.
use crate::auth::private_postgres::require_live;
use crate::{
    auth::AuthContext,
    configuration::service::{
        ConfigurationKind, ConfigurationRepository, PreparedPublish, Revision, RevisionMetadata,
        HISTORY_LIMIT,
    },
    error::ApiError,
    private_postgres_store::PrivatePostgresStore,
};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use sqlx::FromRow;

#[derive(FromRow)]
struct PrivatePostgresRevision {
    revision: i64,
    document: String,
    device_name: String,
    summary: String,
    created_at: i64,
    request_hash: String,
}
#[derive(FromRow)]
struct PrivatePostgresMetadata {
    revision: i64,
    device_name: String,
    summary: String,
    created_at: i64,
}
fn timestamp(value: i64) -> Result<DateTime<Utc>, ApiError> {
    DateTime::from_timestamp(value, 0)
        .ok_or_else(|| ApiError::internal(anyhow::anyhow!("invalid configuration timestamp")))
}
impl TryFrom<PrivatePostgresRevision> for Revision {
    type Error = ApiError;
    fn try_from(row: PrivatePostgresRevision) -> Result<Self, ApiError> {
        Ok(Self {
            revision: row.revision,
            document: row.document,
            device_name: row.device_name,
            summary: row.summary,
            created_at: timestamp(row.created_at)?,
            request_hash: row.request_hash,
        })
    }
}
impl TryFrom<PrivatePostgresMetadata> for RevisionMetadata {
    type Error = ApiError;
    fn try_from(row: PrivatePostgresMetadata) -> Result<Self, ApiError> {
        Ok(Self {
            revision: row.revision,
            device_name: row.device_name,
            summary: row.summary,
            created_at: timestamp(row.created_at)?,
        })
    }
}
pub(super) struct PrivatePostgresConfiguration<'a>(
    pub(super) &'a PrivatePostgresStore,
    pub(super) ConfigurationKind,
);

#[async_trait]
impl ConfigurationRepository for PrivatePostgresConfiguration<'_> {
    fn kind(&self) -> ConfigurationKind {
        self.1
    }
    async fn admit(&self, auth: &AuthContext, operation: &str, limit: i32) -> Result<(), ApiError> {
        let mut tx = self.0.write().await?;
        require_live(&mut tx, auth).await?;
        let now = Utc::now().timestamp();
        let admitted: Option<i64> = sqlx::query_scalar("INSERT INTO configuration_request_limits(account_id,operation,window_started_at,request_count) VALUES($1,$2,$3,1) ON CONFLICT(account_id,operation) DO UPDATE SET window_started_at=CASE WHEN configuration_request_limits.window_started_at<=excluded.window_started_at-60 THEN excluded.window_started_at ELSE configuration_request_limits.window_started_at END,request_count=CASE WHEN configuration_request_limits.window_started_at<=excluded.window_started_at-60 THEN 1 ELSE configuration_request_limits.request_count+1 END WHERE configuration_request_limits.window_started_at<=excluded.window_started_at-60 OR configuration_request_limits.request_count<$4 RETURNING request_count")
            .bind(auth.account_id.to_string()).bind(operation).bind(now).bind(i64::from(limit)).fetch_optional(&mut *tx).await?;
        tx.commit().await?;
        if admitted.is_none() {
            return Err(ApiError::too_many(
                "configuration_rate_limited",
                "Too many configuration requests. Try again in a minute.",
            ));
        }
        Ok(())
    }
    async fn head(&self, auth: &AuthContext) -> Result<Option<Revision>, ApiError> {
        let mut tx = self.0.read().await?;
        require_live(&mut tx, auth).await?;
        let row: Option<PrivatePostgresRevision>=sqlx::query_as(self.1.sql("SELECT revision,document,device_name,summary,created_at,request_hash FROM configuration_revisions WHERE account_id=$1 ORDER BY revision DESC LIMIT 1"))
            .bind(auth.account_id.to_string()).fetch_optional(&mut *tx).await?;
        let response = row.map(Revision::try_from).transpose()?;
        tx.commit().await?;
        Ok(response)
    }
    async fn history(&self, auth: &AuthContext) -> Result<Vec<RevisionMetadata>, ApiError> {
        let mut tx = self.0.read().await?;
        require_live(&mut tx, auth).await?;
        let rows:Vec<PrivatePostgresMetadata>=sqlx::query_as(self.1.sql("SELECT revision,device_name,summary,created_at FROM configuration_revisions WHERE account_id=$1 ORDER BY revision DESC LIMIT $2"))
            .bind(auth.account_id.to_string()).bind(HISTORY_LIMIT).fetch_all(&mut *tx).await?;
        let response = rows
            .into_iter()
            .map(RevisionMetadata::try_from)
            .collect::<Result<Vec<_>, _>>()?;
        tx.commit().await?;
        Ok(response)
    }
    async fn revision(
        &self,
        auth: &AuthContext,
        revision: i64,
    ) -> Result<Option<Revision>, ApiError> {
        let mut tx = self.0.read().await?;
        require_live(&mut tx, auth).await?;
        let row:Option<PrivatePostgresRevision>=sqlx::query_as(self.1.sql("SELECT revision,document,device_name,summary,created_at,request_hash FROM configuration_revisions WHERE account_id=$1 AND revision=$2"))
            .bind(auth.account_id.to_string()).bind(revision).fetch_optional(&mut *tx).await?;
        let response = row.map(Revision::try_from).transpose()?;
        tx.commit().await?;
        Ok(response)
    }
    async fn publish(
        &self,
        auth: &AuthContext,
        publish: PreparedPublish,
    ) -> Result<Revision, ApiError> {
        let account = auth.account_id.to_string();
        let mut tx = self.0.write().await?;
        require_live(&mut tx, auth).await?;
        let prior:Option<PrivatePostgresRevision>=sqlx::query_as(self.1.sql("SELECT revision,document,device_name,summary,created_at,request_hash FROM configuration_revisions WHERE account_id=$1 AND operation_id=$2"))
            .bind(&account).bind(publish.request.operation_id.to_string()).fetch_optional(&mut *tx).await?;
        if let Some(prior) = prior {
            publish.verify_retry(&prior.request_hash)?;
            let response = Revision::try_from(prior)?;
            tx.commit().await?;
            return Ok(response);
        }
        let current: i64 = sqlx::query_scalar(self.1.sql(
            "SELECT COALESCE(MAX(revision),0) FROM configuration_revisions WHERE account_id=$1",
        ))
        .bind(&account)
        .fetch_one(&mut *tx)
        .await?;
        let next = publish.next_revision(current)?;
        let request = publish.request;
        let row:PrivatePostgresRevision=sqlx::query_as(self.1.sql("INSERT INTO configuration_revisions(account_id,revision,operation_id,request_hash,document,device_name,client_id,summary,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9) RETURNING revision,document,device_name,summary,created_at,request_hash"))
            .bind(&account).bind(next).bind(request.operation_id.to_string()).bind(publish.fingerprint)
            .bind(publish.document).bind(request.device_name).bind(&auth.client_id).bind(request.summary)
            .bind(Utc::now().timestamp()).fetch_one(&mut *tx).await?;
        sqlx::query(
            self.1
                .sql("DELETE FROM configuration_revisions WHERE account_id=$1 AND revision<=$2"),
        )
        .bind(&account)
        .bind(next - HISTORY_LIMIT)
        .execute(&mut *tx)
        .await?;
        let response = Revision::try_from(row)?;
        tx.commit().await?;
        Ok(response)
    }
}
