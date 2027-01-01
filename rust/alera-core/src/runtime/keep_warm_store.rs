//! What the user chose about the automatic check that also keeps the prompt
//! cache of an Agent alive, and how often it was made.
use super::{store::format_timestamp, RuntimeStore};
use anyhow::Result;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// `roomMessageUserIdx` holds exactly these messages.
pub(super) const LAST_USER_MESSAGE: &str =
    "SELECT MAX(createdAt) FROM roomMessages INDEXED BY roomMessageUserIdx WHERE author='user' AND targetKind IS NOT NULL";
pub(super) const SETTINGS_KEY: &str = "bots.keepWarm";

pub(super) const KEEP_WARM_TABLE: &str = "CREATE TABLE IF NOT EXISTS keepWarmChecks (
    conversation TEXT NOT NULL,
    day TEXT NOT NULL,
    checks INTEGER NOT NULL,
    PRIMARY KEY(conversation,day)
);";

/// Only what the user changed. Everything else follows the defaults.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AgentWarmth {
    pub enabled: Option<bool>,
    pub minutes: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct KeepWarmSettings {
    pub enabled: bool,
    pub idle_hours: i64,
    pub silent_minutes: i64,
    pub agents: BTreeMap<String, AgentWarmth>,
}

impl Default for KeepWarmSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            idle_hours: 5,
            silent_minutes: 20,
            agents: BTreeMap::new(),
        }
    }
}

/// What holds for one kind of Agent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WarmthInForce {
    pub enabled: bool,
    pub minutes: Option<i64>,
    /// The user entered the minutes.
    pub entered: bool,
}

/// A bit less than the time their caches live. For any other Agent nothing
/// is known.
pub fn default_warm_minutes(agent: &str) -> Option<i64> {
    match agent {
        "claude" => Some(50),
        "codex" | "copilot" => Some(25),
        _ => None,
    }
}

impl KeepWarmSettings {
    pub fn of(&self, agent: &str) -> WarmthInForce {
        let chosen = self.agents.get(agent).cloned().unwrap_or_default();
        let known = default_warm_minutes(agent);
        let minutes = chosen.minutes.or(known);
        WarmthInForce {
            enabled: chosen.enabled.unwrap_or(known.is_some()) && minutes.is_some(),
            minutes,
            entered: chosen.minutes.is_some(),
        }
    }
}

impl RuntimeStore {
    pub async fn keep_warm_settings(&self) -> Result<KeepWarmSettings> {
        let saved = self.get_metadata(SETTINGS_KEY).await?;
        let saved = saved.and_then(|saved| serde_json::from_str(&saved).ok());
        Ok(saved.unwrap_or_default())
    }

    pub async fn save_keep_warm_settings(&self, settings: &KeepWarmSettings) -> Result<()> {
        self.set_metadata(SETTINGS_KEY, &serde_json::to_string(settings)?)
            .await
    }

    /// `day` is the midnight it is counted from.
    pub async fn count_keep_warm_check(
        &self,
        conversation: &str,
        day: DateTime<Utc>,
    ) -> Result<()> {
        let day = format_timestamp(day);
        sqlx::query("INSERT INTO keepWarmChecks(conversation,day,checks) VALUES(?,?,1) ON CONFLICT(conversation,day) DO UPDATE SET checks=checks+1")
            .bind(conversation)
            .bind(&day)
            .execute(self.pool())
            .await?;
        sqlx::query("DELETE FROM keepWarmChecks WHERE day<?")
            .bind(&day)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    /// Of all conversations together.
    pub async fn keep_warm_checks(&self, day: DateTime<Utc>) -> Result<i64> {
        Ok(
            sqlx::query_scalar("SELECT COALESCE(SUM(checks),0) FROM keepWarmChecks WHERE day=?")
                .bind(format_timestamp(day))
                .fetch_one(self.pool())
                .await?,
        )
    }

    /// When the user last wrote to a Bot or an Agent in the group chat.
    pub async fn last_message_of_the_user(&self) -> Result<Option<DateTime<Utc>>> {
        let last: Option<String> = sqlx::query_scalar(LAST_USER_MESSAGE)
            .fetch_one(self.pool())
            .await?;
        Ok(last.map(|last| super::store::parse_timestamp(&last)))
    }
}
