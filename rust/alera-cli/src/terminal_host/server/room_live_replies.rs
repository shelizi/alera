//! What Agents say while they work, for a group chat that shows it at once.
//! Without that setting the chat only gets the answer of each turn.
use super::agent_context_transcript::AgentWords;
use super::keep_warm_asking::begins_all_well;
use super::{ServerActor, ServerCommand};
use crate::agent_status::{hook_event_brings_prompt, AgentHookEvent};
use crate::terminal_host::host_error::HostResult;
use alera_core::runtime::{BotAssignment, BotAssignmentState};
use anyhow::Result;
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::Duration;
use tokio::time::Instant;

/// Reading a transcript is not free, and tools may follow each other quickly.
const READ_EVERY: Duration = Duration::from_secs(3);

#[derive(Default)]
pub(super) struct LiveReplies {
    /// What the apps were told about last.
    shown: Value,
    read: HashMap<String, Instant>,
}

#[cfg(test)]
impl LiveReplies {
    /// Whether anything was read just now. The next Hook reads again.
    pub(super) fn forget_reads(&mut self) -> bool {
        let any = !self.read.is_empty();
        self.read.clear();
        any
    }
}

impl ServerActor {
    /// The words of each Bot that works on something of the group chat.
    pub(super) async fn live_replies(&self) -> HostResult<Vec<Value>> {
        let chats = self.runtime_store.room_chats().await;
        let bots = self.bots().await?;
        Ok(chats
            .map_err(super::room_requests::stored)?
            .iter()
            .filter(|chat| !self.rooms.warm.is_checking(&chat.chat_id))
            .filter_map(|chat| {
                let (text, tool) = self.management_agent.live_words(&chat.chat_id)?;
                // The word for nothing to say is not shown.
                let text = Some(text).filter(|text| !begins_all_well(text)).unwrap_or_default();
                let name = &bots.bot(&chat.bot_id)?.name;
                Some(json!({"botId":chat.bot_id,"name":name,"text":text,"tool":tool}))
            })
            .collect())
    }

    /// Tells the apps when more was said.
    pub(super) async fn show_live_replies(&mut self) {
        let state = self.runtime_store.room_state().await;
        let shown = if state.is_ok_and(|state| state.live_replies) {
            json!(self.live_replies().await.unwrap_or_default())
        } else {
            Value::Null
        };
        if shown != self.rooms.live.shown {
            self.rooms.live.shown = shown;
            self.notice_room(None);
        }
    }

    /// Looks for new words of a worker after its Agent reported anything.
    pub(super) async fn read_worker_step(&mut self, event: &AgentHookEvent) {
        // The transcript still ends with the turn before.
        if hook_event_brings_prompt(event) {
            return;
        }
        let now = Instant::now();
        let read = &mut self.rooms.live.read;
        read.retain(|_, at| now.duration_since(*at) < READ_EVERY);
        if read.contains_key(&event.terminal_session_id) {
            return;
        }
        let live = self.runtime_store.room_state().await;
        if !live.is_ok_and(|state| state.live_replies) {
            return;
        }
        let Ok(Some(item)) = self.bot_worker(&event.terminal_session_id).await else {
            return;
        };
        self.rooms
            .live
            .read
            .insert(event.terminal_session_id.clone(), now);
        let (store, inbox, event) = (
            self.runtime_store.clone(),
            self.inbox.clone(),
            event.clone(),
        );
        tokio::spawn(async move {
            let words = super::agent_context_transcript::latest_words(&store, &event).await;
            if let Some(AgentWords { text, said_at: Some(said_at) }) = words {
                let _ = inbox.send(ServerCommand::RoomWorkerStep {
                    assignment: item.id,
                    text,
                    said_at,
                });
            }
        });
    }

    pub(super) async fn handle_room_worker_step(
        &mut self,
        assignment: &str,
        text: &str,
        said_at: DateTime<Utc>,
    ) {
        let result: Result<Option<String>> = async {
            let item = self.runtime_store.bot_assignment(assignment).await?;
            // Its report may have come first.
            let works = |item: &BotAssignment| {
                matches!(
                    item.state,
                    BotAssignmentState::Running | BotAssignmentState::NeedsInput
                )
            };
            match item.filter(works) {
                Some(item) => {
                    self.runtime_store
                        .post_worker_step_id(&item, text, said_at, Utc::now())
                        .await
                }
                None => Ok(None),
            }
        }
        .await;
        match result {
            Ok(Some(id)) => {
                self.attach_report_pictures(&id).await;
                self.notice_room(None);
            }
            Ok(None) => {}
            Err(error) => tracing::warn!("the words of a worker were not posted: {error}"),
        }
    }
}

#[cfg(test)]
#[path = "room_live_replies_tests.rs"]
mod room_live_replies_tests;
