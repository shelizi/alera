//! When an Agent of the lead goes on in a new conversation in its own tab,
//! so a long conversation without a prompt cache is not sent again. The Host
//! decides, and only before new work: work that is not accepted keeps its
//! conversation.
use super::lead_fresh_state::{cache_expired, wait_after, Mode, MAX_FAILURES};
use super::room_requests::stored;
use super::ServerActor;
use crate::terminal_host::host_error::{HostError, HostResult};
use alera_core::runtime::BotAssignment;
use anyhow::Result;
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;

const KEY: &str = "management.agentRenewal.v1";
pub(super) const OPTION_PREFIX: &str = "agentRenewal.";
const EXPIRING: i64 = 600;
const KEPT_LOG: usize = 100;
const KEPT_TABS: usize = 400;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct Settings {
    pub(super) mode: Mode,
    /// An expired conversation above this is not sent again. 0 never counts it.
    pub(super) content_tokens: u64,
    /// The three limits take 0 as none.
    pub(super) compactions: u32,
    pub(super) jobs: u32,
    pub(super) hours: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            mode: Mode::Auto,
            content_tokens: 100_000,
            compactions: 6,
            jobs: 8,
            hours: 24,
        }
    }
}

/// What is known about one conversation. Unknown stays unknown.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Facts {
    pub(super) expired: bool,
    pub(super) expiring: bool,
    pub(super) tokens: Option<u64>,
    pub(super) compactions: u32,
    pub(super) jobs: u32,
    pub(super) hours: i64,
    /// Some work of this Agent is not accepted yet.
    pub(super) unfinished: bool,
}

impl Settings {
    fn long(&self, tokens: Option<u64>) -> bool {
        self.content_tokens > 0 && tokens.is_some_and(|tokens| tokens > self.content_tokens)
    }

    /// Why the conversation should take no new work.
    pub(super) fn reason(&self, facts: &Facts) -> Option<&'static str> {
        let reached = |count: i64, limit: u32| limit > 0 && count >= i64::from(limit);
        if facts.expired && self.long(facts.tokens) {
            Some("expired")
        } else if reached(facts.compactions.into(), self.compactions) {
            Some("compactions")
        } else if reached(facts.jobs.into(), self.jobs) {
            Some("jobs")
        } else {
            reached(facts.hours, self.hours).then_some("age")
        }
    }

    /// The short word the lead and the apps see.
    pub(super) fn label(&self, facts: &Facts) -> (&'static str, Option<&'static str>) {
        if self.mode == Mode::Off {
            return ("usable", None);
        }
        match self.reason(facts) {
            Some("expired") if facts.unfinished => ("afterDone", Some("expired")),
            Some(reason) if !facts.unfinished => ("due", Some(reason)),
            _ if facts.expiring && !facts.expired && self.long(facts.tokens) => ("expiring", None),
            _ => ("usable", None),
        }
    }
}

/// Typed `/clear`, and waiting for the Agent to say that it began.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Pending {
    pub(super) message: String,
    pub(super) native: String,
    pub(super) at: DateTime<Utc>,
    pub(super) reason: String,
    pub(super) tokens: Option<u64>,
    pub(super) handover: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Renewed {
    pub(super) message: String,
    pub(super) reason: String,
    pub(super) tokens: Option<u64>,
    pub(super) at: DateTime<Utc>,
    /// Goes before the words of this message.
    pub(super) handover: String,
    /// What of the model and thinking level could not be carried over.
    #[serde(default)]
    pub(super) launch_note: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct TabRenewal {
    /// When the present conversation began, if Alera began it.
    pub(super) since: Option<DateTime<Utc>>,
    pub(super) compactions: u32,
    pub(super) pending: Option<Pending>,
    pub(super) renewed: Option<Renewed>,
    pub(super) failures: u32,
    pub(super) retry_after: Option<DateTime<Utc>>,
    pub(super) failure: Option<String>,
    /// The thinking level last switched to in the Terminal.
    pub(super) effort: Option<String>,
}

impl TabRenewal {
    pub(super) fn failed(&mut self, now: DateTime<Utc>, why: &str) {
        self.pending = None;
        self.failures += 1;
        self.retry_after = Some(now + wait_after(self.failures));
        self.failure = Some(why.to_owned());
    }

    pub(super) fn stopped(&self) -> bool {
        self.failures >= MAX_FAILURES
    }

    pub(super) fn began(&mut self, now: DateTime<Utc>, renewed: Renewed) {
        *self = Self {
            since: Some(now),
            renewed: Some(renewed),
            effort: self.effort.take(),
            ..Self::default()
        };
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct Renewals {
    pub(super) settings: Settings,
    pub(super) tabs: BTreeMap<String, TabRenewal>,
    /// Why and how large, to compare the quota later.
    pub(super) log: Vec<Value>,
}

impl Renewals {
    pub(super) fn record(&mut self, tab: &str, renewed: Renewed) {
        self.log.push(json!({"tabId":tab,"reason":renewed.reason,
            "contextTokens":renewed.tokens,"at":renewed.at}));
        let extra = self.log.len().saturating_sub(KEPT_LOG);
        self.log.drain(..extra);
        let at = renewed.at;
        self.tabs
            .entry(tab.to_owned())
            .or_default()
            .began(at, renewed);
        while self.tabs.len() > KEPT_TABS {
            let oldest = self.tabs.iter().min_by_key(|(_, kept)| kept.since);
            let Some(oldest) = oldest.map(|(tab, _)| tab.clone()) else {
                break;
            };
            self.tabs.remove(&oldest);
        }
    }
}

/// From what the apps are shown about a cache.
pub(super) fn facts_of_cache(cache: &Value, now: DateTime<Utc>) -> Facts {
    Facts {
        expired: cache_expired(cache, now),
        expiring: cache_expired(cache, now + Duration::seconds(EXPIRING)),
        tokens: cache["contextTokens"].as_u64(),
        ..Facts::default()
    }
}

impl ServerActor {
    pub(super) async fn renewals(&self) -> Result<Renewals> {
        let saved = self.runtime_store.get_metadata(KEY).await?;
        Ok(saved
            .as_deref()
            .map(serde_json::from_str)
            .transpose()?
            .unwrap_or_default())
    }

    pub(super) async fn keep_renewals(&self, all: &Renewals) -> Result<()> {
        self.runtime_store
            .set_metadata(KEY, &serde_json::to_string(all)?)
            .await
    }

    /// The settings of the dispatch, sent like the other options of the lead.
    pub(super) async fn set_agent_renewal(&mut self, id: &str, value: &str) -> HostResult<()> {
        let mut all = self.renewals().await.map_err(stored)?;
        let settings = &mut all.settings;
        let number = |high: u64| {
            value
                .parse::<u64>()
                .ok()
                .filter(|number| *number <= high)
                .ok_or_else(|| HostError::format("The number is out of range."))
        };
        match id.strip_prefix(OPTION_PREFIX).unwrap_or_default() {
            "mode" => {
                settings.mode = serde_json::from_value(json!(value))
                    .map_err(|_| HostError::format("Unknown mode."))?;
            }
            "contentTokens" => settings.content_tokens = number(2_000_000)?,
            "compactions" => settings.compactions = number(1000)? as u32,
            "jobs" => settings.jobs = number(1000)? as u32,
            "hours" => settings.hours = number(8760)? as u32,
            _ => return Err(HostError::format("Unknown option of the lead.")),
        }
        self.keep_renewals(&all).await.map_err(stored)?;
        self.notice_room(None);
        Ok(())
    }

    /// Claude Code says that it compacts. Others say nothing, so theirs are
    /// not counted.
    pub(super) async fn note_agent_compaction(&self, tab: &str) {
        let counted: Result<()> = async {
            if self.runtime_store.assignments_of_tab(tab).await?.is_empty() {
                return Ok(());
            }
            let mut all = self.renewals().await?;
            all.tabs.entry(tab.to_owned()).or_default().compactions += 1;
            self.keep_renewals(&all).await
        }
        .await;
        if let Err(error) = counted {
            tracing::warn!("a compaction of an Agent was not counted: {error}");
        }
    }

    /// Adds the counts of the conversation in this tab to what its cache says.
    pub(super) async fn renewal_facts(
        &self,
        all: &Renewals,
        tab: &str,
        cache: &Value,
        now: DateTime<Utc>,
    ) -> Result<Facts> {
        let work = self.runtime_store.assignments_of_tab(tab).await?;
        let kept = all.tabs.get(tab);
        let begun_again = kept.and_then(|kept| kept.since);
        let mut since = begun_again;
        if since.is_none() {
            let record = self.runtime_store.find_workspace_tab(tab).await?;
            since = record.map(|record| record.created_at);
        }
        let paused = self.runtime_store.open_bot_quota_pauses_map().await?;
        Ok(Facts {
            compactions: kept.map_or(0, |kept| kept.compactions),
            jobs: work
                .iter()
                // The first work of a tab is recorded just before its tab, so
                // the first conversation counts all work of the tab.
                .filter(|item| begun_again.is_none_or(|since| item.created_at >= since))
                .count() as u32,
            hours: since.map_or(0, |since| (now - since).num_hours()),
            unfinished: work
                .iter()
                .any(|item| unfinished(item, paused.contains_key(&item.id))),
            ..facts_of_cache(cache, now)
        })
    }

    /// The field `renewal` of an Agent, for the lead and the apps.
    pub(super) async fn renewal_view(&self, all: &Renewals, item: &BotAssignment) -> Value {
        let (Some(tab), Some(session)) = (&item.tab_id, &item.session_id) else {
            return Value::Null;
        };
        let cache = self.rooms.warm.cache(session);
        self.renewal_view_of(all, tab, &cache).await
    }

    /// For the work that still has a Terminal.
    pub(super) async fn renewal_words(
        &self,
        work: &[BotAssignment],
    ) -> HostResult<std::collections::HashMap<String, Value>> {
        let all = self.renewals().await.map_err(stored)?;
        let mut found = std::collections::HashMap::new();
        for item in work.iter().filter(|item| !item.is_of_a_bot()) {
            let value = word(&self.renewal_view(&all, item).await);
            if !value.is_null() {
                found.insert(item.id.clone(), value);
            }
        }
        Ok(found)
    }

    pub(super) async fn renewal_view_of(&self, all: &Renewals, tab: &str, cache: &Value) -> Value {
        let Ok(facts) = self.renewal_facts(all, tab, cache, Utc::now()).await else {
            return Value::Null;
        };
        let (state, reason) = all.settings.label(&facts);
        let kept = all.tabs.get(tab);
        let renewed = kept.and_then(|kept| kept.renewed.as_ref());
        json!({"state":state,"reason":reason,"contextTokens":facts.tokens,
            "failure":kept.and_then(|kept| kept.failure.as_deref()),
            "renewedReason":renewed.map(|renewed| renewed.reason.as_str()),
            "renewedAt":renewed.map(|renewed| renewed.at)})
    }
}

/// The one short word the lead reads instead of counting itself.
pub(super) fn word(view: &Value) -> Value {
    let reason = view["reason"].as_str().unwrap_or_default();
    match view["state"].as_str() {
        Some("usable") => json!("usable"),
        Some("expiring") => json!("cacheEndsSoon"),
        Some("afterDone") => json!("cacheEndedRenewsAfterDone"),
        Some("due") => json!(format!("renewsForNewWork: {reason}")),
        _ => Value::Null,
    }
}

/// Accepted, failed, lost and stopped work is over. Work that a quota stopped
/// goes on later, and all else keeps its conversation too.
pub(super) fn unfinished(item: &BotAssignment, waits_for_quota: bool) -> bool {
    use alera_core::runtime::BotAssignmentState as State;
    match item.state {
        State::Accepted | State::Failed | State::Lost => false,
        State::Stopped => waits_for_quota,
        _ => true,
    }
}

#[cfg(test)]
#[path = "agent_renewal_tests.rs"]
mod agent_renewal_tests;
