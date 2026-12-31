//! The settings of the lead and of the group chat as far as an account
//! synchronizes them, and what this computer knows of the shared version.
//! Conversations, memory, folders and sign-ins are never read here.
use super::{
    bot_wake_limit_store::{ALLOWED, BOT_WAKES_A_DAY, LIMIT_KEY},
    configuration_store::{check_account, digest, put_json, read_json},
    keep_warm_store::{KeepWarmSettings, SETTINGS_KEY},
    management_bot_store::{bots_in, save_bots},
    RuntimeStore,
};
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::{Row, SqliteConnection};
use std::sync::LazyLock;

/// The ID of a shared Bot is not its ID on this computer. It is kept apart
/// from the list of Bots, because older apps drop fields they do not know.
pub(super) const SYNCED_BOTS_TABLE: &str = "CREATE TABLE IF NOT EXISTS syncedBots (
    accountId TEXT NOT NULL,
    syncId TEXT NOT NULL,
    botId TEXT NOT NULL,
    role TEXT NOT NULL CHECK(role IN ('lead')),
    PRIMARY KEY(accountId,syncId),
    UNIQUE(accountId,botId)
);";

const PREFERENCE_KEY: &str = "lead.agentPreference";

fn state_key(account: &str) -> String {
    format!("configuration.bots.state.{account}")
}
fn backup_key(account: &str) -> String {
    format!("configuration.bots.backup.{account}")
}

/// Everything the apps ever entered as the instructions of a new lead, in
/// every language. Add the new texts here when the default changes.
static DEFAULT_INSTRUCTIONS: LazyLock<Vec<String>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("lead_default_instructions.json")).unwrap_or_default()
});
const DEFAULT_NAMES: [&str; 4] = ["Lead", "組長", "组长", "リーダー"];

/// Without instructions the Host uses its own default.
pub fn is_default_lead_instructions(text: &str) -> bool {
    let text = text.trim();
    text.is_empty() || DEFAULT_INSTRUCTIONS.iter().any(|known| known == text)
}

pub fn is_default_lead_name(name: &str) -> bool {
    DEFAULT_NAMES.contains(&name.trim())
}

/// An Agent and what was chosen for it. None is the default of the Agent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LeadAgent {
    pub provider: String,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub effort: Option<String>,
}

/// What the next new conversation of the lead starts with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LeadAgentPreference {
    pub bot_id: String,
    pub wanted: LeadAgent,
    /// What the lead used when this was stored. As long as it still does, the
    /// user chose nothing else on this computer.
    pub seen: Option<LeadAgent>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedLead {
    pub bot_id: String,
    pub name: String,
    pub purpose: String,
    /// False for a Bot saved while its purpose was only a local note.
    pub shares_purpose: bool,
    pub avatar: Option<String>,
    pub pinned: bool,
    pub provider: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LeadSettings {
    /// None before the group chat was opened for the first time.
    pub lead: Option<SharedLead>,
    pub asks_first: bool,
    pub undo: bool,
    pub live_replies: bool,
    pub wakes_a_day: i64,
    pub automatic_checks: KeepWarmSettings,
    pub preference: Option<LeadAgentPreference>,
    /// The ID of the shared lead that belongs to the lead here.
    pub sync_id: Option<String>,
    /// The shared version seen last, with its revision and document.
    pub base: Value,
    /// An upload whose answer never came.
    pub pending: Value,
    /// Guards an apply against any change of the above.
    #[serde(skip)]
    pub fingerprint: String,
}

/// Only what is Some changes.
#[derive(Clone, Debug, Default)]
pub struct LeadSettingsChange {
    pub name: Option<String>,
    pub purpose: Option<String>,
    pub avatar: Option<Option<String>>,
    pub pinned: Option<bool>,
    pub agent: Option<LeadAgentPreference>,
    pub asks_first: Option<bool>,
    pub undo: Option<bool>,
    pub live_replies: Option<bool>,
    pub wakes_a_day: Option<i64>,
    pub automatic_checks: Option<KeepWarmSettings>,
    pub sync_id: Option<String>,
    pub base: Value,
    pub pending: Value,
}

impl LeadSettingsChange {
    fn touches_lead(&self) -> bool {
        self.name.is_some()
            || self.purpose.is_some()
            || self.avatar.is_some()
            || self.pinned.is_some()
            || self.agent.is_some()
            || self.asks_first.is_some()
    }
}

async fn text(connection: &mut SqliteConnection, key: &str) -> Result<Option<String>> {
    Ok(
        sqlx::query_scalar("SELECT value FROM runtimeMetadata WHERE key=?")
            .bind(key)
            .fetch_optional(connection)
            .await?,
    )
}

async fn settings_in(connection: &mut SqliteConnection, account: &str) -> Result<LeadSettings> {
    let row = sqlx::query("SELECT leadBotId,asksFirst,liveReplies,undoOff FROM roomState")
        .fetch_optional(&mut *connection)
        .await?;
    let (lead, asks_first, live_replies, undo_off): (Option<String>, bool, bool, bool) = match row {
        Some(row) => (
            row.try_get(0)?,
            row.try_get(1)?,
            row.try_get(2)?,
            row.try_get(3)?,
        ),
        None => (None, false, false, false),
    };
    let bots = bots_in(connection).await?;
    let lead = lead
        .and_then(|id| bots.bot(&id).cloned())
        .map(|bot| SharedLead {
            shares_purpose: bot.shares_purpose == Some(true),
            bot_id: bot.id,
            name: bot.name,
            purpose: bot.purpose,
            avatar: bot.avatar,
            pinned: bot.pinned,
            provider: bot.provider,
        });
    let bot = lead.as_ref().map(|lead| lead.bot_id.as_str());
    let wakes = text(connection, LIMIT_KEY).await?;
    let wakes = wakes.and_then(|limit| limit.parse().ok());
    let checks = text(connection, SETTINGS_KEY).await?;
    let preference = text(connection, PREFERENCE_KEY).await?;
    let preference: Option<LeadAgentPreference> =
        preference.and_then(|raw| serde_json::from_str(&raw).ok());
    let sync_id = sqlx::query_scalar(
        "SELECT syncId FROM syncedBots WHERE accountId=? AND role='lead' AND botId=?",
    )
    .bind(account)
    .bind(bot)
    .fetch_optional(&mut *connection)
    .await?;
    let state = read_json(connection, &state_key(account)).await?;
    let state = state.unwrap_or_default();
    let mut settings = LeadSettings {
        asks_first,
        undo: !undo_off,
        live_replies,
        wakes_a_day: wakes
            .filter(|limit| ALLOWED.contains(limit))
            .unwrap_or(BOT_WAKES_A_DAY),
        automatic_checks: checks
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default(),
        preference: preference.filter(|known| Some(known.bot_id.as_str()) == bot),
        sync_id,
        base: state["base"].clone(),
        pending: state["pending"].clone(),
        fingerprint: String::new(),
        lead,
    };
    settings.fingerprint = digest(&json!(settings))?;
    Ok(settings)
}

impl RuntimeStore {
    pub async fn lead_settings(&self, account: &str) -> Result<LeadSettings> {
        let mut tx = self.pool().begin().await?;
        check_account(&mut tx, account).await?;
        let settings = settings_in(&mut tx, account).await?;
        tx.commit().await?;
        Ok(settings)
    }

    /// Applies the reviewed choices, or nothing at all. The settings before it
    /// are kept as a backup. Returns whether the Bot itself changed.
    pub async fn apply_lead_settings(
        &self,
        account: &str,
        expected: &str,
        change: LeadSettingsChange,
    ) -> Result<bool> {
        let mut tx = self.begin_write().await?;
        check_account(&mut tx, account).await?;
        let before = settings_in(&mut tx, account).await?;
        if before.fingerprint != expected {
            bail!("The settings on this computer changed. Review them again.");
        }
        let lead = before.lead.as_ref();
        let lead = lead.map(|lead| lead.bot_id.clone());
        if lead.is_none() && change.touches_lead() {
            bail!("There is no lead on this computer yet.");
        }
        let mut changed = false;
        if let Some(lead) = &lead {
            let current = bots_in(&mut tx).await?;
            let mut next = current.clone();
            let bot = next.bots.iter_mut().find(|bot| bot.id == *lead);
            let bot = bot.context("The lead is missing.")?;
            if let Some(name) = change.name {
                bot.name = name;
            }
            if let Some(purpose) = change.purpose {
                bot.purpose = purpose;
                bot.shares_purpose = Some(true);
            }
            if let Some(avatar) = change.avatar {
                bot.avatar = avatar;
            }
            if let Some(pinned) = change.pinned {
                bot.pinned = pinned;
            }
            changed = save_bots(&mut tx, &current, next).await?.is_some();
        }
        for (column, value) in [
            ("asksFirst", change.asks_first),
            ("liveReplies", change.live_replies),
            ("undoOff", change.undo.map(|undo| !undo)),
        ] {
            if let Some(value) = value {
                sqlx::query(sqlx::AssertSqlSafe(format!("INSERT INTO roomState(id,{column}) VALUES(1,?) ON CONFLICT(id) DO UPDATE SET {column}=excluded.{column}")))
                    .bind(value)
                    .execute(&mut *tx)
                    .await?;
            }
        }
        if let Some(limit) = change.wakes_a_day {
            if !ALLOWED.contains(&limit) {
                bail!("Invalid limit of automatic turns.");
            }
            put_json(&mut tx, LIMIT_KEY, &json!(limit)).await?;
        }
        if let Some(checks) = change.automatic_checks {
            put_json(&mut tx, SETTINGS_KEY, &json!(checks)).await?;
        }
        if let Some(agent) = change.agent {
            put_json(&mut tx, PREFERENCE_KEY, &json!(agent)).await?;
        }
        if let (Some(lead), Some(sync_id)) = (&lead, change.sync_id) {
            sqlx::query("DELETE FROM syncedBots WHERE accountId=? AND (role='lead' OR botId=?)")
                .bind(account)
                .bind(lead)
                .execute(&mut *tx)
                .await?;
            sqlx::query("INSERT INTO syncedBots(accountId,syncId,botId,role) VALUES(?,?,?,'lead')")
                .bind(account)
                .bind(sync_id)
                .bind(lead)
                .execute(&mut *tx)
                .await?;
        }
        put_json(&mut tx, &backup_key(account), &json!(before)).await?;
        let state = json!({"base":change.base,"pending":change.pending});
        put_json(&mut tx, &state_key(account), &state).await?;
        tx.commit().await?;
        Ok(changed)
    }

    pub async fn lead_settings_published(
        &self,
        account: &str,
        operation: &str,
        revision: &Value,
    ) -> Result<()> {
        let mut tx = self.begin_write().await?;
        check_account(&mut tx, account).await?;
        let state = read_json(&mut tx, &state_key(account)).await?;
        let state = state.unwrap_or_default();
        if state["pending"]["operationId"].as_str() != Some(operation) {
            bail!("The waiting upload changed. Review it again.");
        }
        let state = json!({"base":revision,"pending":null});
        put_json(&mut tx, &state_key(account), &state).await?;
        tx.commit().await?;
        Ok(())
    }

    /// Another computer uploaded in the meantime, so this upload can never
    /// succeed. What was applied here stays.
    pub async fn drop_lead_settings_upload(&self, account: &str, operation: &str) -> Result<()> {
        let mut tx = self.begin_write().await?;
        check_account(&mut tx, account).await?;
        let state = read_json(&mut tx, &state_key(account)).await?;
        let mut state = state.unwrap_or_default();
        if state["pending"]["operationId"].as_str() == Some(operation) {
            state["pending"] = Value::Null;
            put_json(&mut tx, &state_key(account), &state).await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// None when it belongs to an earlier lead.
    pub async fn lead_agent_preference(&self, bot: &str) -> Result<Option<LeadAgentPreference>> {
        let raw = self.get_metadata(PREFERENCE_KEY).await?;
        let known: Option<LeadAgentPreference> =
            raw.and_then(|raw| serde_json::from_str(&raw).ok());
        Ok(known.filter(|known| known.bot_id == bot))
    }

    /// The user chose something else on this computer.
    pub async fn forget_lead_agent(&self, bot: &str) -> Result<()> {
        if self.lead_agent_preference(bot).await?.is_some() {
            sqlx::query("DELETE FROM runtimeMetadata WHERE key=?")
                .bind(PREFERENCE_KEY)
                .execute(self.pool())
                .await?;
        }
        Ok(())
    }

    /// The lead uses `seen` now, by the preference itself or because the user
    /// chose a stand-in.
    pub async fn lead_agent_seen(&self, bot: &str, seen: &LeadAgent) -> Result<()> {
        let mut tx = self.begin_write().await?;
        let known = read_json(&mut tx, PREFERENCE_KEY).await?;
        let known = known.and_then(|raw| serde_json::from_value(raw).ok());
        let Some(mut known): Option<LeadAgentPreference> = known else {
            return Ok(());
        };
        if known.bot_id != bot || known.seen.as_ref() == Some(seen) {
            return Ok(());
        }
        known.seen = Some(seen.clone());
        put_json(&mut tx, PREFERENCE_KEY, &json!(known)).await?;
        tx.commit().await?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "lead_settings_store_tests.rs"]
mod lead_settings_store_tests;
