//! Shared dispatch ordering mode (`agents.dispatchOrderMode`): `auto` (default)
//! reorders eligible Agents by quota pace, while `manual` strictly follows the
//! saved list order. Switching modes never alters `agents.dispatchOrder`.
use super::RuntimeStore;
use anyhow::Result;
use serde::{Deserialize, Serialize};

/// Metadata key storing whether dispatch uses `auto` or `manual` ordering.
pub const DISPATCH_ORDER_MODE_KEY: &str = "agents.dispatchOrderMode";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DispatchOrderMode {
    #[default]
    Auto,
    Manual,
}

impl DispatchOrderMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Manual => "manual",
        }
    }

    pub fn from_stored(value: &str) -> Option<Self> {
        match value.trim() {
            "auto" => Some(Self::Auto),
            "manual" => Some(Self::Manual),
            _ => None,
        }
    }
}

impl RuntimeStore {
    pub async fn bot_dispatch_order_mode(&self) -> Result<DispatchOrderMode> {
        let saved = self.get_metadata(DISPATCH_ORDER_MODE_KEY).await?;
        match saved.as_deref() {
            None => Ok(DispatchOrderMode::Auto),
            Some(value) => DispatchOrderMode::from_stored(value)
                .ok_or_else(|| anyhow::anyhow!("invalid {DISPATCH_ORDER_MODE_KEY} value: {value}")),
        }
    }

    pub async fn set_bot_dispatch_order_mode(&self, mode: DispatchOrderMode) -> Result<()> {
        self.set_metadata(DISPATCH_ORDER_MODE_KEY, mode.as_str())
            .await
    }
}
