//! When the lead goes on in a new conversation of its Agent, so that its context
//! does not pile up. The chat stays the same one, so reports, reminders and
//! queued messages reach the new conversation by themselves.
//!
//! It is "due" after many compactions or when a compacted context stays large.
//! It is then renewed once the context is nearly full again, so that the new
//! conversation takes the place of that compaction, or once the prompt cache
//! has expired, and never during a turn. "Nearly full" is measured against
//! where the program really compacted, or else where its settings say.
use super::lead_compaction_limits::{self, Compaction};
use super::room_requests::stored;
use super::{ServerActor, ServerCommand};
use crate::management_agent::handoff;
use crate::management_bot_instructions::conversation_folder;
use crate::terminal_host::host_error::{HostError, HostResult};
use alera_core::runtime::{BotAssignmentState, RoomDelivery};
use anyhow::Result;
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const KEY: &str = "management.leadFreshChat.v1";
const NOTE: &str = "The lead started a new conversation.";
const LOOK_EVERY: std::time::Duration = std::time::Duration::from_secs(60);
const QUIET_MINUTES: i64 = 10;
const KEPT_EARLIER: usize = 10;

#[derive(Default)]
pub(super) struct FreshChat {
    timer: Option<tokio::task::JoinHandle<()>>,
    /// What the apps were told about last.
    shown: Value,
}

impl Drop for FreshChat {
    fn drop(&mut self) {
        if let Some(timer) = self.timer.take() {
            timer.abort();
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Mode {
    Off,
    /// The user is shown a card and agrees to it.
    #[default]
    Remind,
    Auto,
}

/// Kept with the Host, so a restart forgets neither the counts nor a consent.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct Fresh {
    pub mode: Mode,
    pub compactions: u32,
    /// Of the context the conversation began with.
    pub growth_percent: u32,
    /// Of the size at which the program compacts by itself.
    pub fill_percent: u32,
    chat: String,
    native: Option<String>,
    generation: String,
    /// How much of the count of that Agent process is in `total`.
    counted: u32,
    pub total: u32,
    first_used: Option<u64>,
    /// The context before the latest automatic compactions.
    recent: Vec<u64>,
    /// The model and settings `recent` was measured with.
    basis: String,
    /// Compactions of the Agent process that belong to an earlier basis.
    stale: u32,
    after: Option<u64>,
    /// The user agreed to the next suitable moment.
    pub approved: bool,
    last_auto: Option<DateTime<Utc>>,
    earlier: Vec<Value>,
}

impl Default for Fresh {
    fn default() -> Self {
        Self {
            mode: Mode::Remind,
            compactions: 20,
            growth_percent: 150,
            fill_percent: 85,
            chat: String::new(),
            native: None,
            generation: String::new(),
            counted: 0,
            total: 0,
            first_used: None,
            recent: Vec::new(),
            basis: String::new(),
            stale: 0,
            after: None,
            approved: false,
            last_auto: None,
            earlier: Vec::new(),
        }
    }
}

impl Fresh {
    fn forget_conversation(&mut self) {
        self.generation.clear();
        self.counted = 0;
        self.total = 0;
        self.first_used = None;
        self.recent.clear();
        self.stale = 0;
        self.after = None;
        self.approved = false;
    }

    /// Adds what the Agent process saw. `live` is the status of the chat.
    pub(super) fn observe(&mut self, chat: &str, native: Option<&str>, live: Option<&Value>) {
        let other = self.chat != chat
            || matches!((&self.native, native), (Some(old), Some(new)) if old != new);
        if other {
            self.forget_conversation();
            self.chat = chat.to_owned();
            self.native = None;
        }
        if let Some(native) = native {
            self.native = Some(native.to_owned());
        }
        let Some(live) = live else { return };
        let generation = live["generation"].as_str().unwrap_or_default();
        if self.generation != generation {
            self.generation = generation.to_owned();
            self.counted = 0;
            self.stale = 0;
        }
        let seen = &live["compaction"];
        // What a process saw first is the start only before any compaction.
        if self.total == 0 {
            self.first_used = self.first_used.or(seen["firstUsed"].as_u64());
        }
        let count = seen["count"].as_u64().unwrap_or(0) as u32;
        if count > self.counted {
            self.total += count - self.counted;
            self.counted = count;
            let autos = seen["autos"].as_array().map_or(&[][..], Vec::as_slice);
            let fresh = count.saturating_sub(self.stale) as usize;
            let usable = &autos[autos.len().saturating_sub(fresh)..];
            if !usable.is_empty() {
                self.recent = usable.iter().filter_map(Value::as_u64).collect();
            }
            self.after = seen["after"].as_u64();
        } else if count > 0 {
            self.after = seen["after"].as_u64().or(self.after);
        }
    }

    /// What was measured with another model or setting says nothing now.
    pub(super) fn measured_with(&mut self, basis: String) {
        if self.basis != basis {
            self.basis = basis;
            self.recent.clear();
            self.stale = self.counted;
        }
    }

    /// Why it is time for a new conversation.
    pub(super) fn due(&self) -> Option<Value> {
        if self.total >= self.compactions {
            return Some(json!({"kind":"compactions","value":self.total}));
        }
        let (first, after) = (self.first_used?, self.after?);
        let percent = after.saturating_mul(100) / first.max(1);
        (self.total > 0 && percent >= u64::from(self.growth_percent))
            .then(|| json!({"kind":"growth","value":percent}))
    }

    /// Whether renewing now costs nothing extra: the context is about to be
    /// compacted, or the cache has to be built again anyway.
    pub(super) fn good_time(
        &self,
        usage: &Value,
        cache: &Value,
        program: Compaction,
        now: DateTime<Utc>,
    ) -> bool {
        let expired = cache["keeping"] != true
            && cache["expiresAt"]
                .as_str()
                .and_then(|at| DateTime::parse_from_rfc3339(at).ok())
                .is_some_and(|at| at <= now);
        let full = usage["used"].as_u64().is_some_and(|used| {
            // Without automatic compaction only the window ends a conversation.
            let size = if program.automatic {
                self.recent.iter().copied().min().or(program.limit)
            } else {
                usage["size"].as_u64()
            };
            size.is_some_and(|size| {
                used.saturating_mul(100) >= size.saturating_mul(u64::from(self.fill_percent))
            })
        });
        full || expired
    }

    fn auto_today(&self, now: DateTime<Utc>) -> bool {
        self.last_auto
            .is_some_and(|at| now - at < Duration::hours(24))
    }

    /// The Host renews by itself now, given that nothing else stands against it.
    fn wants(&self, now: DateTime<Utc>) -> bool {
        match self.mode {
            Mode::Off => false,
            Mode::Remind => self.approved,
            Mode::Auto => self.due().is_some() && (self.approved || !self.auto_today(now)),
        }
    }
}

impl ServerActor {
    async fn fresh(&self) -> Result<Fresh> {
        let saved = self.runtime_store.get_metadata(KEY).await?;
        Ok(saved
            .as_deref()
            .map(serde_json::from_str)
            .transpose()?
            .unwrap_or_default())
    }

    pub(super) async fn keep_fresh(&self, state: &Fresh) -> Result<()> {
        self.runtime_store
            .set_metadata(KEY, &serde_json::to_string(state)?)
            .await
    }

    /// The lead, its chat and the saved state brought up to date.
    pub(super) async fn looked_at_fresh(&self) -> Result<Option<(String, String, Fresh)>> {
        let Some(bot) = self.runtime_store.room_state().await?.lead_bot_id else {
            return Ok(None);
        };
        let known = self.lead_chat(&bot).await;
        let Some((chat, _, _)) = known.map_err(|error| anyhow::anyhow!("{error}"))? else {
            return Ok(None);
        };
        let record = self.runtime_store.management_session(&chat).await?;
        let native = record.and_then(|record| record.native_session_id);
        let live = self.management_agent.named_status(&chat);
        let old = self.fresh().await?;
        let mut state = old.clone();
        state.observe(&chat, native.as_deref(), live.as_ref());
        if let Some(live) = live.as_ref() {
            let program = self.compaction_of(&chat).await?;
            let options = live["configOptions"].as_array();
            let model = options.and_then(|all| all.iter().find(|option| option["id"] == "model"));
            if let Some(model) = model {
                state.measured_with(format!(
                    "{}|{}|{:?}",
                    model["currentValue"], program.automatic, program.limit
                ));
            }
        }
        if state != old {
            self.keep_fresh(&state).await?;
        }
        Ok(Some((bot, chat, state)))
    }

    async fn compaction_of(&self, chat: &str) -> Result<Compaction> {
        Ok(match self.runtime_store.management_session(chat).await? {
            Some(record) => lead_compaction_limits::read(record.provider).await,
            None => Compaction::default(),
        })
    }

    /// What stands against a new conversation. `asked` is the user pressing the
    /// button, which waits for nothing but what would get lost.
    pub(super) async fn fresh_blockers(
        &self,
        bot: &str,
        chat: &str,
        state: &Fresh,
        asked: bool,
    ) -> Result<Vec<&'static str>> {
        let store = &self.runtime_store;
        let mut found = Vec::new();
        let live = self.management_agent.named_status(chat);
        if let Some(live) = live
            .as_ref()
            .filter(|_| self.management_agent.named_is_active(chat))
        {
            let phase = live["phase"].as_str();
            if !matches!(phase, Some("ready" | "stopped" | "failed"))
                || live["turnId"].is_string()
                || live["configChangePending"] == true
                || live["backgroundTasks"].as_u64().is_some_and(|n| n > 0)
            {
                found.push("busy");
            }
        }
        let permission = live.as_ref().is_some_and(|live| {
            live["permissions"]
                .as_array()
                .is_some_and(|p| !p.is_empty())
        });
        let questions = store.open_room_questions(50).await?;
        if permission || questions.iter().any(|question| question.approval) {
            found.push("approval");
        }
        let work = store.open_bot_assignments().await?;
        let unchecked = work
            .iter()
            .any(|item| item.bot_id == bot && item.state == BotAssignmentState::Reported);
        let mut wakes = store.queued_bot_wakes().await?;
        wakes.extend(store.sending_bot_wakes().await?);
        if unchecked || wakes.iter().any(|wake| wake.chat_id == chat) {
            found.push("reports");
        }
        let open = store.open_room_messages().await?;
        let waiting = open.iter().any(|message| {
            (message.chat_id.as_deref() == Some(chat)
                || message.target.as_ref().is_some_and(|to| to.id == bot))
                && matches!(
                    message.delivery,
                    Some(RoomDelivery::Queued | RoomDelivery::Sending | RoomDelivery::Answering)
                )
        });
        if waiting || self.bot_wakes.is_telling(chat) {
            found.push("messages");
        }
        if !asked {
            let now = Utc::now();
            let said = store.last_message_of_the_user().await?;
            if said.is_some_and(|at| now - at < Duration::minutes(QUIET_MINUTES)) {
                found.push("recentUser");
            }
            let usage = live.map_or(Value::Null, |live| live["usage"].clone());
            let program = self.compaction_of(chat).await?;
            if !state.good_time(&usage, &self.rooms.warm.cache(chat), program, now) {
                found.push("notFull");
            }
            if state.mode == Mode::Auto && !state.approved && state.auto_today(now) {
                found.push("dailyLimit");
            }
        }
        Ok(found)
    }

    /// Looks whether to renew, and comes back in a while.
    pub(super) async fn look_for_fresh_chat(&mut self) {
        if let Err(error) = self.fresh_chat_tick().await {
            tracing::warn!("the lead's new conversation could not be looked after: {error}");
        }
    }

    async fn fresh_chat_tick(&mut self) -> Result<()> {
        let timer = &self.rooms.fresh.timer;
        if timer.as_ref().is_none_or(|timer| timer.is_finished()) {
            let inbox = self.inbox.clone();
            self.rooms.fresh.timer = Some(tokio::spawn(async move {
                tokio::time::sleep(LOOK_EVERY).await;
                let _ = inbox.send(ServerCommand::LeadTick);
            }));
        }
        let Some((bot, chat, state)) = self.looked_at_fresh().await? else {
            return Ok(());
        };
        if state.wants(Utc::now())
            && self
                .fresh_blockers(&bot, &chat, &state, false)
                .await?
                .is_empty()
        {
            let auto = state.mode == Mode::Auto && !state.approved;
            self.renew_lead_chat(&bot, &chat, auto)
                .await
                .map_err(|error| anyhow::anyhow!("{error}"))?;
            return Ok(());
        }
        // The card and the reasons on it are read again when they change.
        let shown = json!([state.due(), state.approved, state.total]);
        if self.rooms.fresh.shown != shown {
            let first = self.rooms.fresh.shown.is_null();
            self.rooms.fresh.shown = shown;
            if !first {
                self.notice_room(None);
            }
        }
        Ok(())
    }

    /// Gives the lead a new conversation in the same chat. When a step fails the
    /// chat keeps the conversation it had.
    pub(super) async fn renew_lead_chat(
        &mut self,
        bot: &str,
        chat: &str,
        auto: bool,
    ) -> HostResult<()> {
        let record = self.runtime_store.management_session(chat).await;
        let record = record
            .map_err(stored)?
            .filter(|record| !record.archived)
            .ok_or_else(|| HostError::state("The lead has no conversation."))?;
        let Some(native) = record.native_session_id.clone() else {
            return Err(HostError::state(
                "The conversation of the lead is new already.",
            ));
        };
        let brief = self.fresh_lead_brief(bot).await.map_err(stored)?;
        if !self.management_agent.release(chat).await {
            return Err(HostError::state(
                "Wait for the current response, or cancel it, before starting a new conversation.",
            ));
        }
        self.rooms.opening.remove(chat);
        self.hand_over(chat, None, Some(brief)).await?;
        let switched = self
            .runtime_store
            .switch_management_provider(chat, record.revision, record.provider)
            .await;
        if switched.is_err() {
            let folder = conversation_folder(&self.runtime_dir, chat);
            handoff::discard(&folder, chat);
            return Err(HostError::state(
                "A new conversation could not be started. The earlier one goes on.",
            ));
        }
        let mut state = self.fresh().await.map_err(stored)?;
        state.forget_conversation();
        state.native = None;
        if auto {
            state.last_auto = Some(Utc::now());
        }
        // The Agent keeps the earlier conversation under this id.
        state
            .earlier
            .push(json!({"provider":record.provider,"nativeSessionId":native,"at":Utc::now()}));
        let extra = state.earlier.len().saturating_sub(KEPT_EARLIER);
        state.earlier.drain(..extra);
        self.keep_fresh(&state).await.map_err(stored)?;
        let all = self.bots().await?;
        if let Some(lead) = all.bot(bot) {
            self.runtime_store
                .post_room_bot_note(bot, &lead.name, NOTE, Utc::now())
                .await
                .map_err(stored)?;
        }
        self.notice_management_session(chat).await;
        self.rooms.lead.forget_failures();
        self.look_at_lead_in(std::time::Duration::ZERO);
        self.notice_room(None);
        self.look_at_rooms();
        self.ask_for_bot_wake_tick();
        Ok(())
    }
}

#[cfg(test)]
#[path = "lead_fresh_chat_tests.rs"]
mod tests;
