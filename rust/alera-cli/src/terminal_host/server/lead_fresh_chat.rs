//! When the lead goes on in a new conversation of its Agent, so that its context
//! does not pile up. The chat stays the same one, so reports, reminders and
//! queued messages reach the new conversation by themselves.
//!
//! It is "due" after many compactions or when a compacted context stays large.
//! It is then renewed once the context is nearly full again, so that the new
//! conversation takes the place of that compaction, or once the prompt cache
//! has expired, and never during a turn. "Nearly full" is measured against
//! where the program really compacted, or else where its settings say.
use super::bot_wake_queue::batch::quiet_wake;
use super::lead_compaction_limits::{self, Compaction};
pub(super) use super::lead_fresh_state::{Fresh, Mode};
use super::room_requests::stored;
use super::{ServerActor, ServerCommand};
use crate::management_agent::handoff;
use crate::management_bot_instructions::conversation_folder;
use crate::terminal_host::host_error::{HostError, HostResult};
use alera_core::runtime::RoomDelivery;
use anyhow::Result;
use chrono::{Duration, Utc};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

const KEY: &str = "management.leadFreshChat.v1";
const NOTE: &str = "The lead started a new conversation.";
const LOOK_EVERY: std::time::Duration = std::time::Duration::from_secs(60);
const QUIET_MINUTES: i64 = 10;
const KEPT_EARLIER: usize = 10;

#[derive(Default)]
pub(super) struct FreshChat {
    timer: Option<tokio::task::JoinHandle<()>>,
    /// What the apps get, until something changes.
    view: Mutex<Option<Value>>,
    stale: AtomicBool,
    /// The settings of the lead's program, read again at each look.
    program: Mutex<Option<(String, Compaction)>>,
}

impl FreshChat {
    /// Something in the group chat changed.
    pub(super) fn changed(&self) {
        self.stale.store(true, Ordering::Relaxed);
    }

    /// Returns what was kept before.
    fn keep_view(&self, view: Value) -> Option<Value> {
        self.stale.store(false, Ordering::Relaxed);
        let mut kept = self.view.lock().unwrap_or_else(PoisonError::into_inner);
        kept.replace(view)
    }

    fn kept_view(&self) -> Option<Value> {
        if self.stale.load(Ordering::Relaxed) {
            return None;
        }
        let kept = self.view.lock().unwrap_or_else(PoisonError::into_inner);
        kept.clone()
    }

    fn kept_program(&self, chat: &str) -> Option<Compaction> {
        let kept = self.program.lock().unwrap_or_else(PoisonError::into_inner);
        kept.as_ref()
            .filter(|(of, _)| of == chat)
            .map(|(_, program)| *program)
    }

    fn keep_program(&self, program: Option<(String, Compaction)>) {
        *self.program.lock().unwrap_or_else(PoisonError::into_inner) = program;
    }
}

impl Drop for FreshChat {
    fn drop(&mut self) {
        if let Some(timer) = self.timer.take() {
            timer.abort();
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
        if let Some(program) = self.rooms.fresh.kept_program(chat) {
            return Ok(program);
        }
        let program = match self.runtime_store.management_session(chat).await? {
            Some(record) => lead_compaction_limits::read(record.provider).await,
            None => Compaction::default(),
        };
        let kept = Some((chat.to_owned(), program));
        self.rooms.fresh.keep_program(kept);
        Ok(program)
    }

    /// The view for the apps. They ask often, so it is only read again after
    /// something changed.
    pub(super) async fn cached_fresh_view(&self) -> Result<Value> {
        if let Some(view) = self.rooms.fresh.kept_view() {
            return Ok(view);
        }
        let view = self.fresh_chat_view().await?;
        self.rooms.fresh.keep_view(view.clone());
        Ok(view)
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
        // A question to the user does not block, the new conversation is told it.
        if permission {
            found.push("approval");
        }
        // A report that waits for a stated reason is told as well.
        let unchecked = !store.unaccepted_bot_work(Some(bot)).await?.is_empty();
        // A notice that can wait is told to the new conversation later. It may
        // sit for half an hour, which is no reason to keep the old one.
        let mut wakes = store.queued_bot_wakes().await?;
        wakes.retain(|wake| !quiet_wake(wake, true));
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
    /// `told` when the apps were just told to read the chat again.
    pub(super) async fn look_for_fresh_chat(&mut self, told: bool) {
        if let Err(error) = self.fresh_chat_tick(told).await {
            tracing::warn!("the lead's new conversation could not be looked after: {error}");
        }
    }

    async fn fresh_chat_tick(&mut self, told: bool) -> Result<()> {
        let timer = &self.rooms.fresh.timer;
        if timer.as_ref().is_none_or(|timer| timer.is_finished()) {
            let inbox = self.inbox.clone();
            self.rooms.fresh.timer = Some(tokio::spawn(async move {
                tokio::time::sleep(LOOK_EVERY).await;
                let _ = inbox.send(ServerCommand::LeadTick);
            }));
        }
        self.rooms.fresh.keep_program(None);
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
            if let Err(error) = self.renew_lead_chat(&bot, &chat, auto).await {
                let mut state = self.fresh().await?;
                state.failed(Utc::now(), error.to_string());
                self.keep_fresh(&state).await?;
                // It may have been released already.
                self.look_at_lead_in(std::time::Duration::ZERO);
                self.notice_room(None);
                anyhow::bail!("{error}");
            }
            return Ok(());
        }
        // The card and the reasons on it are read again when they change.
        let view = self.fresh_chat_view().await?;
        let before = self.rooms.fresh.keep_view(view.clone());
        if !told && before.is_some_and(|before| before != view) {
            self.notice_room(None);
            self.rooms.fresh.keep_view(view);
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
        state.renewed_at = Some(Utc::now());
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
