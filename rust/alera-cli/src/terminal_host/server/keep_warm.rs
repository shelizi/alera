//! Looks after conversations whose prompt cache is about to end although
//! their work goes on. It asks once, which finds stuck work and keeps the
//! cache with the same request. A failure here is only logged.
use super::agent_cache_reading::{CacheReading, CacheSource};
use super::agent_title_state::AgentTitleState;
use super::bot_wake_queue::today;
use super::keep_warm_plan::plan;
use super::room_requests::{can_be_told, stored};
use super::{ServerActor, ServerCommand};
use crate::agent_session_history_scan::ProviderHistoryRoot;
use crate::agent_status::AgentHookEvent;
use crate::terminal_host::host_error::{HostError, HostResult};
use alera_core::agent_descriptor::{canonical_agent_id, AGENT_DESCRIPTORS};
use alera_core::runtime::{
    default_warm_minutes, BotAssignment, BotAssignmentState, KeepWarmSettings,
};
use anyhow::Result;
use chrono::{DateTime, Duration, Utc};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

const LOOK_EVERY: Duration = Duration::seconds(10);
/// The last lines of a turn are written right after it.
const JUDGE_AFTER: Duration = Duration::seconds(3);
/// It cannot be asked now, for example because it works.
const TRY_AGAIN: Duration = Duration::seconds(30);
const GIVE_UP: Duration = Duration::minutes(10);
/// How long a chat that an app shows counts as shown.
const WATCHED_FOR: Duration = Duration::minutes(2);
const MAX_FAILURES: u32 = 3;

struct Known {
    source: CacheSource,
    looked_at: DateTime<Utc>,
}

/// A check whose result is not known yet.
pub(super) struct Asked {
    pub at: DateTime<Utc>,
    pub finished: Option<DateTime<Utc>>,
    before: Option<DateTime<Utc>>,
}

/// A check that a worker answers in its Terminal. Nobody hears of that turn
/// unless it becomes more than the agreed word.
#[derive(Default)]
pub(super) struct Quiet {
    pub began: Option<Box<AgentHookEvent>>,
}

#[derive(Default)]
pub(super) struct KeepWarm {
    known: HashMap<String, Known>,
    /// Since when files are read.
    reading: Option<DateTime<Utc>>,
    pub(super) asked: HashMap<String, Asked>,
    pub(super) quiet: HashMap<String, Quiet>,
    /// When an Agent answered a check, by its session.
    answered: HashMap<String, DateTime<Utc>>,
    missed: HashMap<String, Option<DateTime<Utc>>>,
    failures: HashMap<String, (u32, DateTime<Utc>)>,
    /// The Bot that is asked by itself, so its silent workers are found then.
    pub(super) kept_lead: Option<String>,
    /// What the apps show, by chat or Terminal.
    shown: HashMap<String, Value>,
    watched: HashMap<String, DateTime<Utc>>,
    pub(super) user_wrote: Option<DateTime<Utc>>,
    /// Terminals with words the user has not sent yet.
    pub(super) drafts: HashSet<String>,
    #[cfg(test)]
    pub(super) roots: Vec<ProviderHistoryRoot>,
}

pub(super) enum Role {
    Lead { bot: String },
    Worker(Box<BotAssignment>),
    Shown,
}

pub(super) struct Conversation {
    /// Its chat, or its Terminal.
    pub key: String,
    pub role: Role,
    agent: String,
    native: Option<String>,
    seen: Option<DateTime<Utc>>,
    works: bool,
}

impl KeepWarm {
    pub(super) fn cache(&self, key: &str) -> Value {
        self.shown.get(key).cloned().unwrap_or(Value::Null)
    }

    pub(super) fn is_checking(&self, key: &str) -> bool {
        let asked = self.asked.get(key);
        asked.is_some_and(|asked| asked.finished.is_none())
    }

    #[cfg(test)]
    pub(super) fn is_reading(&self) -> bool {
        self.reading.is_some()
    }

    /// Another text would become part of that turn or be lost.
    pub(super) fn in_quiet_turn(&self, session: &str) -> bool {
        self.quiet.contains_key(session)
    }

    /// What was typed into the Terminal of an Agent.
    pub(super) fn note_input(&mut self, session: &str, bytes: &[u8], submits: bool) {
        let pasted = bytes.windows(6).any(|part| part == b"\x1b[200~");
        // Keys such as arrows, and what a Terminal reports by itself.
        if !submits && !pasted && bytes.first() == Some(&0x1b) {
            return;
        }
        if submits || !pasted && bytes.contains(&b'\r') {
            self.drafts.remove(session);
            self.user_wrote = Some(Utc::now());
        } else if !pasted && bytes.iter().any(|byte| matches!(byte, 0x03 | 0x15)) {
            self.drafts.remove(session);
        } else if bytes.iter().any(|byte| *byte >= b' ' && *byte != 0x7f) {
            self.drafts.insert(session.to_owned());
        }
    }

    pub(super) fn ask(&mut self, key: &str, now: DateTime<Utc>) {
        let known = self.known.get(key);
        let reading = known.and_then(|known| known.source.reading.as_ref());
        let asked = Asked {
            at: now,
            finished: None,
            before: reading.and_then(|reading| reading.last_request),
        };
        self.asked.insert(key.to_owned(), asked);
    }

    pub(super) fn finish(&mut self, key: &str, now: DateTime<Utc>) {
        if let Some(asked) = self.asked.get_mut(key) {
            asked.finished.get_or_insert(now);
        }
        self.answered.insert(key.to_owned(), now);
        self.look_again(key);
    }

    pub(super) fn fail(&mut self, key: &str, now: DateTime<Utc>) {
        self.asked.remove(key);
        self.quiet.remove(key);
        let count = self.failures.get(key).map_or(0, |(count, _)| *count);
        self.failures.insert(key.to_owned(), (count + 1, now));
    }

    fn look_again(&mut self, key: &str) {
        if let Some(known) = self.known.get_mut(key) {
            known.looked_at = DateTime::<Utc>::MIN_UTC;
        }
    }

    fn reading(&self, key: &str) -> Option<&CacheReading> {
        self.known.get(key)?.source.reading.as_ref()
    }

    /// Whether the check kept the cache, and whether a real request came since
    /// it did not.
    fn judge(&mut self, key: &str, now: DateTime<Utc>) {
        let reading = self.reading(key).cloned();
        let last = reading.as_ref().and_then(|reading| reading.last_request);
        if let Some(asked) = self.asked.get(key) {
            let ready = asked.finished.is_some_and(|at| {
                let known = self.known.get(key);
                now - at >= JUDGE_AFTER && known.is_none_or(|k| k.looked_at - at >= JUDGE_AFTER)
            });
            if ready {
                // The record shows no request, so nothing was kept.
                if last.is_some() && last <= asked.before {
                    self.fail(key, now);
                    return;
                }
                if reading.is_some_and(|read| read.hit() == Some(false)) {
                    self.missed.insert(key.to_owned(), last);
                }
                self.failures.remove(key);
                self.asked.remove(key);
            }
            return;
        }
        if self.missed.get(key).is_some_and(|missed| last > *missed) {
            self.missed.remove(key);
        }
        let failed = self.failures.get(key).map(|(_, at)| *at);
        if failed.is_some_and(|at| last.is_some_and(|last| last > at)) {
            self.failures.remove(key);
        }
    }
}

/// `minutes` of null takes the entered ones back.
fn choose(settings: &mut KeepWarmSettings, payload: &Value) -> Result<(), String> {
    let number = |value: &Value, from: i64, to: i64, what: &str| {
        let number = value.as_i64().filter(|n| (from..=to).contains(n));
        number.ok_or_else(|| format!("Choose {what} from {from} to {to}."))
    };
    let switch = |value: &Value| value.as_bool().ok_or("A switch is on or off.".to_owned());
    for (key, value) in payload.as_object().into_iter().flatten() {
        match key.as_str() {
            "enabled" => settings.enabled = switch(value)?,
            "idleHours" => settings.idle_hours = number(value, 1, 24, "hours")?,
            "silentMinutes" => settings.silent_minutes = number(value, 5, 120, "minutes")?,
            "agents" => {
                let agents = value.as_object().ok_or("Agents are missing.".to_owned())?;
                for (agent, change) in agents {
                    let known = AGENT_DESCRIPTORS.iter().find(|known| known.id == agent);
                    let known = known.ok_or(format!("Unknown Agent: {agent}."))?;
                    let change = change.as_object().ok_or("Agents are missing.".to_owned())?;
                    let chosen = settings.agents.entry(agent.clone()).or_default();
                    for (key, value) in change {
                        match key.as_str() {
                            "enabled" => chosen.enabled = Some(switch(value)?),
                            "minutes" if value.is_null() => chosen.minutes = None,
                            "minutes" => chosen.minutes = Some(number(value, 2, 240, "minutes")?),
                            _ => return Err(format!("Unknown setting: {key}.")),
                        }
                    }
                    let blank = chosen.minutes.is_none() && default_warm_minutes(agent).is_none();
                    if blank && change.get("enabled") == Some(&Value::Bool(true)) {
                        let name = known.display_name;
                        return Err(format!("Enter the minutes for {name} first."));
                    }
                }
            }
            _ => return Err(format!("Unknown setting: {key}.")),
        }
    }
    Ok(())
}

impl ServerActor {
    pub(super) async fn show_keep_warm(&self) -> HostResult<Value> {
        let store = &self.runtime_store;
        let settings = store.keep_warm_settings().await.map_err(stored)?;
        let checks = store.keep_warm_checks(today(Utc::now())).await;
        let agents = AGENT_DESCRIPTORS.iter().map(|agent| {
            let (now, first) = (settings.of(agent.id), default_warm_minutes(agent.id));
            json!({"agentType":agent.id,"name":agent.display_name,"enabled":now.enabled,
                "minutes":now.minutes,"defaultEnabled":first.is_some(),
                "defaultMinutes":first,"known":first.is_some()})
        });
        Ok(
            json!({"enabled":settings.enabled,"idleHours":settings.idle_hours,
            "silentMinutes":settings.silent_minutes,"checksToday":checks.map_err(stored)?,
            "agents":agents.collect::<Vec<_>>()}),
        )
    }

    pub(super) async fn set_keep_warm(&mut self, payload: &Value) -> HostResult<Value> {
        let store = self.runtime_store.clone();
        let mut settings = store.keep_warm_settings().await.map_err(stored)?;
        choose(&mut settings, payload).map_err(HostError::state)?;
        store
            .save_keep_warm_settings(&settings)
            .await
            .map_err(stored)?;
        self.notice_room(None);
        let _ = self.inbox.send(ServerCommand::BotWakeTick);
        Ok(json!({"saved":true}))
    }

    /// Call when an app shows caches. Nothing is read while nobody looks and
    /// nothing is due.
    pub(super) fn look_at_caches(&mut self, chat: Option<&str>) {
        let now = Utc::now();
        let warm = &mut self.rooms.warm;
        if let Some(chat) = chat {
            warm.watched.insert(chat.to_owned(), now);
        }
        let fresh = |known: &Known| now - known.looked_at < LOOK_EVERY;
        let new = chat.is_some_and(|chat| !warm.known.contains_key(chat));
        let nothing = warm.known.is_empty() && chat.is_none();
        if self.bot_wakes.enabled && (new || !nothing && !warm.known.values().all(fresh)) {
            let _ = self.inbox.send(ServerCommand::BotWakeTick);
        }
    }

    async fn conversations(&self, now: DateTime<Utc>) -> Result<Vec<Conversation>> {
        let store = &self.runtime_store;
        let mut found = Vec::new();
        let open = store.open_bot_assignments().await?;
        let lead = store.room_state().await?.lead_bot_id;
        let chats = store.room_chats().await?;
        let lead_chat = chats
            .iter()
            .find(|chat| chat.project_id.is_none() && Some(&chat.bot_id) == lead.as_ref());
        let shown = self.rooms.warm.watched.iter();
        let shown = shown.filter(|(_, at)| now - **at < WATCHED_FOR);
        let shown = shown.map(|(chat, _)| chat.as_str());
        let mut named: Vec<&str> = lead_chat
            .map(|chat| chat.chat_id.as_str())
            .into_iter()
            .collect();
        named.extend(shown.filter(|chat| lead_chat.is_none_or(|lead| lead.chat_id != *chat)));
        for id in named {
            let Some(record) = store.management_session(id).await?.filter(|r| !r.archived) else {
                continue;
            };
            let bot = lead
                .as_ref()
                .filter(|_| lead_chat.is_some_and(|lead| lead.chat_id == id));
            found.push(Conversation {
                key: id.to_owned(),
                role: bot.map_or(Role::Shown, |bot| Role::Lead { bot: bot.clone() }),
                agent: json!(record.provider)
                    .as_str()
                    .unwrap_or_default()
                    .to_owned(),
                native: record.native_session_id,
                seen: None,
                works: bot.is_some_and(|bot| {
                    let mut own = open.iter().filter(|item| item.bot_id == *bot);
                    own.any(|item| item.state != BotAssignmentState::Stopped)
                }),
            });
        }
        for item in open {
            let Some(session) = item.session_id.clone() else {
                continue;
            };
            if !can_be_told(&item) || !self.can_reach(&item) {
                continue;
            }
            let works = item.state != BotAssignmentState::Stopped;
            if let Some(same) = found.iter_mut().find(|known| known.key == session) {
                if works && !same.works {
                    same.works = true;
                    same.role = Role::Worker(Box::new(item));
                }
                continue;
            }
            let tab = match &item.tab_id {
                Some(tab) => store.find_workspace_tab(tab).await?,
                None => None,
            };
            let title = tab.as_ref().and_then(AgentTitleState::read);
            let agent = canonical_agent_id(&item.agent_type).unwrap_or(&item.agent_type);
            found.push(Conversation {
                agent: agent.to_owned(),
                native: title.and_then(|title| title.native_id),
                seen: self
                    .agent_presence
                    .get(&session)
                    .map(|seen| seen.updated_at),
                key: session,
                role: Role::Worker(Box::new(item)),
                works,
            });
        }
        Ok(found)
    }

    /// Returns when to look again. Without an end that comes nearer nothing is
    /// timed.
    pub(super) async fn keep_warm(&mut self, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
        match self.keep_conversations_warm(now).await {
            Ok(next) => next,
            Err(error) => {
                tracing::warn!("the prompt caches were not looked after: {error}");
                None
            }
        }
    }

    async fn keep_conversations_warm(
        &mut self,
        now: DateTime<Utc>,
    ) -> Result<Option<DateTime<Utc>>> {
        let store = self.runtime_store.clone();
        let settings = store.keep_warm_settings().await?;
        let all = self.conversations(now).await?;
        let mut next: Option<DateTime<Utc>> = None;
        let mut again = |at: DateTime<Utc>| next = Some(next.map_or(at, |known| known.min(at)));
        self.forget_conversations(&all, now);
        self.follow_checks(&all, now);
        self.read_caches(&all, now).await?;
        let user = store.last_message_of_the_user().await?;
        let user = user.max(self.rooms.warm.user_wrote);
        let idle = user.is_none_or(|at| now - at >= Duration::hours(settings.idle_hours));
        let mut shown = HashMap::new();
        let mut kept_lead = None;
        for one in &all {
            let key = one.key.as_str();
            self.rooms.warm.judge(key, now);
            let warm = &self.rooms.warm;
            if let Some(asked) = warm.asked.get(key) {
                again(asked.finished.map_or(now + LOOK_EVERY, |at| {
                    (at + JUDGE_AFTER).max(now + Duration::seconds(1))
                }));
            }
            let seen = one.seen.max(warm.answered.get(key).copied());
            let choice = settings.of(&one.agent);
            let reading = warm.reading(key);
            let plan = plan(reading, seen, choice);
            let failed = warm
                .failures
                .get(key)
                .is_some_and(|(n, _)| *n >= MAX_FAILURES);
            let kept = !matches!(one.role, Role::Shown);
            let stopped = if !kept {
                None
            } else if !settings.enabled || !choice.enabled {
                Some("off")
            } else if !one.works {
                Some("noOpenWork")
            } else if warm.missed.contains_key(key) {
                Some("missed")
            } else if idle {
                Some("idleUser")
            } else {
                None
            };
            let ask = plan
                .and_then(|plan| plan.ask)
                .filter(|(_, end)| kept && stopped.is_none() && !failed && now < *end);
            if let (Role::Lead { bot }, Some(_)) = (&one.role, ask) {
                kept_lead = Some(bot.clone());
            }
            let mut value = Value::Null;
            if plan.is_some() || reading.is_some() {
                value = json!({"keeping":ask.is_some()});
                let mut set = |key: &str, field: Value| {
                    if !field.is_null() {
                        value[key] = field;
                    }
                };
                set("expiresAt", json!(plan.map(|plan| plan.expires_at)));
                set("basis", json!(plan.map(|plan| plan.basis)));
                set("nextCheckAt", json!(ask.map(|(due, _)| due)));
                set("stopped", json!(stopped));
                set("ttlSeconds", json!(reading.and_then(|r| r.ttl_seconds)));
                set(
                    "contextTokens",
                    json!(reading.and_then(|r| r.context_tokens)),
                );
                set("cachedTokens", json!(reading.and_then(|r| r.cached_tokens)));
            }
            let known = warm.known.get(key);
            let fresh = known.is_none_or(|known| now - known.looked_at < LOOK_EVERY);
            shown.insert(one.key.clone(), value);
            let Some((due, _)) = ask else { continue };
            if due > now {
                again(due);
            } else if !fresh || self.rooms.warm.asked.contains_key(key) {
                // Reading the file looks again.
                again(now + LOOK_EVERY);
            } else {
                let asked = self.ask_to_check(one, now).await?;
                again(now + if asked { LOOK_EVERY } else { TRY_AGAIN });
            }
        }
        self.rooms.warm.kept_lead = kept_lead;
        if shown != self.rooms.warm.shown {
            self.rooms.warm.shown = shown;
            self.notice_room(None);
        }
        Ok(next)
    }

    fn forget_conversations(&mut self, all: &[Conversation], now: DateTime<Utc>) {
        let sessions = &self.sessions;
        let warm = &mut self.rooms.warm;
        let there = |key: &String| all.iter().any(|one| one.key == *key);
        warm.known.retain(|key, _| there(key));
        warm.asked.retain(|key, _| there(key));
        warm.answered.retain(|key, _| there(key));
        warm.missed.retain(|key, _| there(key));
        warm.failures.retain(|key, _| there(key));
        warm.watched.retain(|_, at| now - *at < WATCHED_FOR);
        warm.drafts.retain(|key| sessions.contains_key(key));
        warm.quiet.retain(|key, _| sessions.contains_key(key));
    }

    /// Notices the end of a check of the lead, and gives up on one without.
    fn follow_checks(&mut self, all: &[Conversation], now: DateTime<Utc>) {
        for one in all {
            let Some(asked) = self.rooms.warm.asked.get(&one.key) else {
                continue;
            };
            if let Some(at) = asked.finished {
                let known = self.rooms.warm.known.get(&one.key);
                let early = known.is_some_and(|known| known.looked_at - at < JUDGE_AFTER);
                if early && now - at >= JUDGE_AFTER {
                    self.rooms.warm.look_again(&one.key);
                }
                continue;
            }
            let late = now - asked.at >= GIVE_UP;
            match one.role {
                Role::Lead { .. } => {
                    let live = self.management_agent.named_status(&one.key);
                    match live.as_ref().map(|live| live["phase"] == "ready") {
                        Some(true) => self.rooms.warm.finish(&one.key, now),
                        Some(false) => {}
                        None => self.rooms.warm.fail(&one.key, now),
                    }
                }
                _ if late => {
                    self.agent_presence.forget_mobile_steer(&one.key);
                    self.rooms.warm.fail(&one.key, now);
                }
                _ => {}
            }
        }
    }

    /// Reads what may have grown, off this actor. The result looks again.
    async fn read_caches(&mut self, all: &[Conversation], now: DateTime<Utc>) -> Result<()> {
        let warm = &mut self.rooms.warm;
        if warm.reading.is_some_and(|since| now - since < GIVE_UP) {
            return Ok(());
        }
        let mut old = Vec::new();
        for one in all {
            let Some(native) = &one.native else {
                warm.known.remove(&one.key);
                continue;
            };
            let known = warm
                .known
                .get(&one.key)
                .filter(|known| known.source.native == *native && known.source.agent == one.agent);
            match known {
                Some(known) if now - known.looked_at < LOOK_EVERY => {}
                Some(known) => old.push((one.key.clone(), known.source.clone())),
                None => old.push((one.key.clone(), CacheSource::new(&one.agent, native))),
            }
        }
        if old.is_empty() {
            return Ok(());
        }
        warm.reading = Some(now);
        let roots = self.cache_roots().await?;
        let inbox = self.inbox.clone();
        tokio::spawn(async move {
            let read = tokio::task::spawn_blocking(move || {
                let look = |(key, source): (String, CacheSource)| (key, source.look(&roots));
                old.into_iter().map(look).collect::<Vec<_>>()
            });
            let read = read.await.unwrap_or_default();
            let _ = inbox.send(ServerCommand::CachesRead(read));
        });
        Ok(())
    }

    pub(super) async fn handle_caches_read(
        &mut self,
        read: Vec<(String, CacheSource)>,
        now: DateTime<Utc>,
    ) {
        self.rooms.warm.reading = None;
        for (key, source) in read {
            let known = Known {
                source,
                looked_at: now,
            };
            self.rooms.warm.known.insert(key, known);
        }
        self.handle_bot_wake_tick(now).await;
    }

    /// A test names its own folders and never reads those of the user.
    #[cfg(test)]
    async fn cache_roots(&self) -> Result<Vec<ProviderHistoryRoot>> {
        Ok(self.rooms.warm.roots.clone())
    }

    #[cfg(not(test))]
    async fn cache_roots(&self) -> Result<Vec<ProviderHistoryRoot>> {
        let settings = self.runtime_store.agent_quota_settings().await?;
        let mut roots = crate::agent_history_sync::search_roots(&settings).await;
        let home = std::env::var_os("COPILOT_HOME")
            .map(std::path::PathBuf::from)
            .or_else(|| Some(dirs::home_dir()?.join(".copilot")));
        roots.extend(home.map(|home| ProviderHistoryRoot {
            provider: "copilot",
            account_id: "default".into(),
            path: home.join("session-state"),
        }));
        Ok(roots)
    }
}
