//! Durable setting controlling whether auto-dispatch reorders candidates
//! against daily quota targets (`agents.quotaPacing`, default on).
use super::RuntimeStore;
use anyhow::Result;

/// Metadata key storing whether daily quota pacing is enabled during dispatch.
pub const QUOTA_PACING_KEY: &str = "agents.quotaPacing";

impl RuntimeStore {
    pub async fn bot_quota_pacing_enabled(&self) -> Result<bool> {
        let saved = self.get_metadata(QUOTA_PACING_KEY).await?;
        Ok(!matches!(
            saved.as_deref().map(str::trim),
            Some("false" | "0")
        ))
    }

    pub async fn set_bot_quota_pacing_enabled(&self, enabled: bool) -> Result<()> {
        self.set_metadata(QUOTA_PACING_KEY, if enabled { "true" } else { "false" })
            .await
    }
}
