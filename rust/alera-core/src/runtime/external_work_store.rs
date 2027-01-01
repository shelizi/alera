//! Work claimed by external Agents: leases, messages and worktrees.
use super::RuntimeStore;
use anyhow::Result;

impl RuntimeStore {
    pub(super) async fn migrate_external_work(&self) -> Result<()> {
        Ok(())
    }
}
