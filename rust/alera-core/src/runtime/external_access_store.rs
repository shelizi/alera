//! External Agents: settings, shared projects, grants, requests and audit.
use super::RuntimeStore;
use anyhow::Result;

impl RuntimeStore {
    pub(super) async fn migrate_external_access(&self) -> Result<()> {
        Ok(())
    }
}
