//! Shared storage helper for the ordered fallback list of dispatch Agents.
use super::RuntimeStore;
use crate::agent_order::{
    parse_agent_order, validate_agent_order, AgentOrderEntry, DISPATCH_ORDER_PATH,
};
use anyhow::Result;

impl RuntimeStore {
    pub async fn bot_dispatch_order(&self) -> Result<Vec<AgentOrderEntry>> {
        let value = self.desktop_shared_setting(DISPATCH_ORDER_PATH).await?;
        parse_agent_order(&value).map_err(anyhow::Error::msg)
    }

    pub async fn set_bot_dispatch_order(
        &self,
        entries: Vec<AgentOrderEntry>,
    ) -> Result<Vec<AgentOrderEntry>> {
        validate_agent_order(&entries).map_err(anyhow::Error::msg)?;
        let next = serde_json::to_value(&entries)?;
        // Retry once if another local settings write updated the key concurrently.
        for attempt in 0..2 {
            let expected = self.desktop_shared_setting(DISPATCH_ORDER_PATH).await?;
            match self
                .desktop_shared_compare_and_set(DISPATCH_ORDER_PATH, &expected, &next)
                .await
            {
                Ok(_) => return Ok(entries),
                Err(error)
                    if attempt == 0
                        && error
                            .to_string()
                            .contains("desktop_settings_revision_conflict") =>
                {
                    continue;
                }
                Err(error) => return Err(error),
            }
        }
        unreachable!("dispatch order CAS loop returns on final attempt")
    }
}
