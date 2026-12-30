//! Machine-local ACP management preferences. Separate from coding profiles and
//! portable/cloud settings; a revision guards concurrent Classic/GPUI edits.
use super::RuntimeStore;
use crate::management_acp::ManagementProvider;
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::Path};

const KEY: &str = "settings.managementAgent.v1";

/// Explicit machine-local opt-in, layered over the existing authenticated
/// paired-device / encrypted relay identity. Never inherited from cloud
/// configuration and never writable by a phone or an ACP agent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ManagementMobileAccess {
    #[default]
    Disabled,
    ReadOnly,
    Control,
    Review,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ManagementPreferences {
    pub default_provider: Option<ManagementProvider>,
    pub mcp_enabled: bool,
    /// The owner enables the known Alera MCP catalog for direct use.
    /// Non-Alera provider permissions and all Host scope checks remain intact.
    #[serde(default = "enabled_by_default")]
    pub mcp_auto_approve: bool,
    pub adapter_paths: BTreeMap<ManagementProvider, String>,
    #[serde(default)]
    pub mobile_access: ManagementMobileAccess,
    /// Explicit local consent to search bounded historical user-message
    /// summaries and disclose matching titles to the selected ACP agent.
    #[serde(default = "enabled_by_default")]
    pub history_search_enabled: bool,
}

fn enabled_by_default() -> bool { true }

impl Default for ManagementPreferences {
    fn default() -> Self {
        Self {
            default_provider: None,
            mcp_enabled: true,
            mcp_auto_approve: true,
            adapter_paths: BTreeMap::new(),
            mobile_access: ManagementMobileAccess::Disabled,
            history_search_enabled: true,
        }
    }
}

impl ManagementPreferences {
    pub fn validate(&self) -> Result<()> {
        for (&provider, executable) in &self.adapter_paths {
            if executable.len() > 4096
                || executable.chars().any(char::is_control)
                || !provider.valid_executable_path(Path::new(executable))
            {
                bail!("Invalid ACP adapter path for selected provider");
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ManagementPreferencesSnapshot {
    pub revision: u64,
    pub preferences: ManagementPreferences,
}

fn decode(raw: Option<String>) -> Result<ManagementPreferencesSnapshot> {
    let snapshot: ManagementPreferencesSnapshot = match raw {
        Some(raw) => serde_json::from_str(&raw).context("Invalid stored management preferences")?,
        None => ManagementPreferencesSnapshot::default(),
    };
    snapshot.preferences.validate()?;
    Ok(snapshot)
}

impl RuntimeStore {
    pub async fn management_preferences(&self) -> Result<ManagementPreferencesSnapshot> {
        decode(self.get_metadata(KEY).await?)
    }

    pub async fn compare_and_set_management_preferences(
        &self,
        expected_revision: u64,
        preferences: ManagementPreferences,
    ) -> Result<ManagementPreferencesSnapshot> {
        preferences.validate()?;
        let mut tx = self.pool().begin_with("BEGIN IMMEDIATE").await?;
        let raw: Option<String> =
            sqlx::query_scalar("SELECT value FROM runtimeMetadata WHERE key = ?")
                .bind(KEY)
                .fetch_optional(&mut *tx)
                .await?;
        let current = decode(raw)?;
        if current.revision != expected_revision {
            bail!("management_preferences_revision_conflict");
        }
        if current.preferences == preferences {
            tx.commit().await?;
            return Ok(current);
        }
        let next = ManagementPreferencesSnapshot {
            revision: current
                .revision
                .checked_add(1)
                .context("Management preference revision exhausted")?,
            preferences,
        };
        sqlx::query("INSERT INTO runtimeMetadata (key,value,updatedAt) VALUES (?,?,strftime('%Y-%m-%dT%H:%M:%fZ','now')) ON CONFLICT(key) DO UPDATE SET value=excluded.value,updatedAt=excluded.updatedAt")
            .bind(KEY).bind(serde_json::to_string(&next)?).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[tokio::test]
    async fn management_preferences_are_local_persistent_and_revision_guarded() {
        let dir = tempfile::tempdir().unwrap();
        let first = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        let second = RuntimeStore::open(dir.path()).await.unwrap();
        let initial = first.management_preferences().await.unwrap();
        assert_eq!(initial.revision, 0);
        assert_eq!(initial.preferences.default_provider, None);
        let mut prefs = initial.preferences.clone();
        prefs.default_provider = Some(ManagementProvider::Claude);
        prefs.mcp_enabled = false;
        prefs.adapter_paths.insert(
            ManagementProvider::Claude,
            dir.path()
                .join("claude-agent-acp")
                .to_string_lossy()
                .into_owned(),
        );
        let saved = first
            .compare_and_set_management_preferences(0, prefs.clone())
            .await
            .unwrap();
        assert_eq!(saved.revision, 1);
        assert_eq!(second.management_preferences().await.unwrap(), saved);
        assert!(second
            .compare_and_set_management_preferences(0, ManagementPreferences::default())
            .await
            .is_err());
        assert_eq!(
            second
                .compare_and_set_management_preferences(1, prefs.clone())
                .await
                .unwrap(),
            saved
        );
        assert!(first.configuration_settings().await.unwrap()["agents"]
            .get("managementAgent")
            .is_none());
        let mut bad = prefs;
        bad.adapter_paths.insert(
            ManagementProvider::Claude,
            dir.path().join("codex-acp").to_string_lossy().into_owned(),
        );
        assert!(first
            .compare_and_set_management_preferences(1, bad)
            .await
            .is_err());
        assert_eq!(first.management_preferences().await.unwrap(), saved);
    }

    #[test]
    fn management_preferences_reject_unknown_providers_and_arbitrary_commands() {
        assert!(serde_json::from_value::<ManagementPreferences>(
            json!({"defaultProvider":"unknown","mcpEnabled":true,"adapterPaths":{}})
        )
        .is_err());
        let bad: ManagementPreferences = serde_json::from_value(json!({"defaultProvider":"claude","mcpEnabled":true,"adapterPaths":{"claude":"claude-agent-acp --unsafe"}})).unwrap();
        assert!(bad.validate().is_err());
    }
}
