//! Connectors and what they sent.
use super::RuntimeStore;
use anyhow::Result;

impl RuntimeStore {
    pub(super) async fn migrate_connectors(&self) -> Result<()> {
        Ok(())
    }
}
