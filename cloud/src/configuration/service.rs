//! Shared configuration policy and repository contract. Backends retain
//! their own transaction and session-liveness semantics; no SQL in this layer.
use super::{validate, validate_bots, PublishConfiguration};
use crate::{auth::AuthContext, error::ApiError};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

pub(crate) const HISTORY_LIMIT: i64 = 100;
pub(crate) const READ_LIMIT: i32 = 120;
pub(crate) const WRITE_LIMIT: i32 = 20;

/// Each document has its own revisions, conflicts and history. The request
/// budget is one for the account.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ConfigurationKind {
    Settings,
    Bots,
}
impl ConfigurationKind {
    /// `statement` names the table of the settings and holds no user data.
    pub(crate) fn sql(self, statement: &'static str) -> sqlx::AssertSqlSafe<String> {
        sqlx::AssertSqlSafe(match self {
            Self::Settings => statement.to_owned(),
            Self::Bots => {
                statement.replace("configuration_revisions", "bots_configuration_revisions")
            }
        })
    }
}

#[derive(sqlx::FromRow)]
pub(crate) struct Revision {
    pub revision: i64,
    pub document: String,
    pub device_name: String,
    pub summary: String,
    pub created_at: DateTime<Utc>,
    pub request_hash: String,
}
#[derive(sqlx::FromRow)]
pub(crate) struct RevisionMetadata {
    pub revision: i64,
    pub device_name: String,
    pub summary: String,
    pub created_at: DateTime<Utc>,
}
impl Revision {
    pub(crate) fn response(&self) -> Result<Value, ApiError> {
        Ok(json!({
            "revision":self.revision,
            "document":serde_json::from_str::<Value>(&self.document).map_err(ApiError::internal)?,
            "deviceName":self.device_name,
            "summary":self.summary,
            "createdAt":self.created_at,
        }))
    }
}
impl RevisionMetadata {
    fn response(self) -> Value {
        json!({"revision":self.revision,"deviceName":self.device_name,
            "summary":self.summary,"createdAt":self.created_at})
    }
}
pub(crate) struct PreparedPublish {
    pub request: PublishConfiguration,
    pub document: String,
    pub fingerprint: String,
}
impl PreparedPublish {
    fn new(request: PublishConfiguration, kind: ConfigurationKind) -> Result<Self, ApiError> {
        match kind {
            ConfigurationKind::Settings => validate(&request)?,
            ConfigurationKind::Bots => validate_bots(&request)?,
        }
        let document = serde_json::to_string(&request.document).map_err(ApiError::internal)?;
        let fingerprint = hex::encode(Sha256::digest(
            serde_json::to_vec(&json!({
                "document":request.document,"expectedRevision":request.expected_revision,
                "deviceName":request.device_name,"summary":request.summary,
            }))
            .map_err(ApiError::internal)?,
        ));
        Ok(Self {
            request,
            document,
            fingerprint,
        })
    }

    // Both adapters call these decisions inside their transaction's write lock.
    pub(crate) fn verify_retry(&self, prior_hash: &str) -> Result<(), ApiError> {
        if prior_hash != self.fingerprint {
            return Err(ApiError::conflict(
                "configuration_operation_conflict",
                "This operation was already used for different content.",
            ));
        }
        Ok(())
    }

    pub(crate) fn next_revision(&self, current: i64) -> Result<i64, ApiError> {
        if self.request.expected_revision.unwrap_or(0) != current {
            return Err(ApiError::conflict(
                "configuration_revision_conflict",
                "The shared configuration changed. Review the latest version.",
            ));
        }
        current
            .checked_add(1)
            .ok_or_else(|| ApiError::internal(anyhow::anyhow!("revision overflow")))
    }
}
#[async_trait]
pub(crate) trait ConfigurationRepository: Send + Sync {
    fn kind(&self) -> ConfigurationKind;
    async fn admit(&self, auth: &AuthContext, operation: &str, limit: i32) -> Result<(), ApiError>;
    async fn head(&self, auth: &AuthContext) -> Result<Option<Revision>, ApiError>;
    async fn history(&self, auth: &AuthContext) -> Result<Vec<RevisionMetadata>, ApiError>;
    async fn revision(
        &self,
        auth: &AuthContext,
        revision: i64,
    ) -> Result<Option<Revision>, ApiError>;
    /// Atomic: recheck session (where supported by the adapter), look up the
    /// operation ID before head CAS, insert, and prune within one transaction.
    async fn publish(
        &self,
        auth: &AuthContext,
        publish: PreparedPublish,
    ) -> Result<Revision, ApiError>;
}
pub(crate) struct ConfigurationService<R>(pub R);
impl<R: ConfigurationRepository> ConfigurationService<R> {
    pub(crate) async fn head(&self, auth: &AuthContext) -> Result<Value, ApiError> {
        auth.require_scope("configuration:read")?;
        self.0.admit(auth, "read", READ_LIMIT).await?;
        Ok(json!({"head":self.0.head(auth).await?.map(|r|r.response()).transpose()?}))
    }
    pub(crate) async fn history(&self, auth: &AuthContext) -> Result<Value, ApiError> {
        auth.require_scope("configuration:read")?;
        self.0.admit(auth, "read", READ_LIMIT).await?;
        Ok(
            json!({"revisions":self.0.history(auth).await?.into_iter().map(RevisionMetadata::response).collect::<Vec<_>>()}),
        )
    }
    pub(crate) async fn revision(
        &self,
        auth: &AuthContext,
        revision: i64,
    ) -> Result<Value, ApiError> {
        auth.require_scope("configuration:read")?;
        self.0.admit(auth, "read", READ_LIMIT).await?;
        self.0
            .revision(auth, revision)
            .await?
            .ok_or_else(|| {
                ApiError::not_found(
                    "configuration_not_found",
                    "Configuration revision is unavailable.",
                )
            })?
            .response()
    }
    pub(crate) async fn publish(
        &self,
        auth: &AuthContext,
        request: PublishConfiguration,
    ) -> Result<Value, ApiError> {
        auth.require_scope("configuration:write")?;
        self.0.admit(auth, "write", WRITE_LIMIT).await?;
        let publish = PreparedPublish::new(request, self.0.kind())?;
        self.0.publish(auth, publish).await?.response()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;
    #[test]
    fn shared_publish_rules_enforce_retry_and_revision() {
        let request = PublishConfiguration {
            operation_id: Uuid::new_v4(),
            expected_revision: None,
            document: json!({"schemaVersion":1,"shared":{},"desktop":{},"mobile":{}}),
            device_name: "Fixture".into(),
            summary: String::new(),
        };
        let prepared = PreparedPublish::new(request, ConfigurationKind::Settings).unwrap();
        assert_eq!(prepared.next_revision(0).unwrap(), 1);
        assert!(prepared.next_revision(1).is_err());
        assert!(prepared.verify_retry(&prepared.fingerprint).is_ok());
        assert!(prepared.verify_retry("different").is_err());
    }
}
