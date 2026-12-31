//! Taking a message of the group chat back. For a moment the Host holds it, so
//! an undo is certain. Afterwards its reader can only be asked to ignore it,
//! by the same rules every message follows.
use super::room_delivery::ROOM_GENERATION;
use super::room_page::start_of;
use super::room_prompt::{quoted, ONLY_FILES};
use super::room_requests::{can_be_told, parse, stored};
use super::room_worker_start::AFTER_INTERRUPT;
use super::ServerActor;
use crate::management_actions::Outcome;
use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::session::NOT_TYPED;
use alera_core::runtime::{
    BotAssignmentState, ManagementBots, NewRoomMessage, RoomAuthor, RoomDelivery,
    RoomDeliveryEvent, RoomMessage, RoomTargetKind,
};
use anyhow::Result;
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{json, Value};

/// Before the ID of the message, in the receipt of a Terminal write.
pub(super) const RECALL: &str = "recall:";
const MAX_START: usize = 200;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Undo {
    enabled: bool,
}

fn recall_text(message: &RoomMessage) -> String {
    let start = match message.text.as_str() {
        "" => ONLY_FILES.to_owned(),
        text => start_of(text, MAX_START),
    };
    format!(
        "[Alera] The user takes back a message you got from them. Please ignore it. It begins with:\n{}If you did not begin with it, do nothing about it. If you did, stop that work now and say in one sentence what you already changed. Go on with everything else you were asked for.",
        quoted(&start)
    )
}

impl ServerActor {
    pub(super) async fn set_room_undo(&self, payload: &Value) -> HostResult<Value> {
        let request: Undo = parse(payload)?;
        let store = &self.runtime_store;
        store.set_room_undo(request.enabled).await.map_err(stored)?;
        self.notice_room(None);
        Ok(json!({"saved":true}))
    }

    /// Only plain words to someone wait. A command and an answer to a question
    /// are meant for right now.
    pub(super) async fn can_be_undone(&self, new: &NewRoomMessage) -> HostResult<bool> {
        if new.target.is_none() || new.text.starts_with('/') {
            return Ok(false);
        }
        let store = &self.runtime_store;
        if let Some(reply) = &new.reply_to {
            if store.room_questions(reply).await.map_err(stored)?.is_some() {
                return Ok(false);
            }
        }
        Ok(store.room_state().await.map_err(stored)?.undo_seconds > 0)
    }

    /// Of several Bots, those that can still be asked are.
    pub(super) async fn recall_room_message(&mut self, id: &str) -> HostResult<RoomMessage> {
        let mut refused = None;
        let mut asked = false;
        for each in self.room_message_and_copies(id).await? {
            match self.recall_from_one(&each).await {
                Ok(()) => asked = true,
                Err(error) => refused = refused.or(Some(error)),
            }
        }
        match refused.filter(|_| !asked) {
            Some(error) => Err(error),
            None => {
                let message = self.runtime_store.room_message(id).await.map_err(stored)?;
                message.ok_or_else(|| HostError::state("Message not found."))
            }
        }
    }

    async fn recall_from_one(&mut self, id: &str) -> HostResult<()> {
        use RoomDelivery::{Cancelled, Failed, Queued};
        let store = self.runtime_store.clone();
        let missing = || HostError::state("Message not found.");
        let find = || async {
            store
                .room_message(id)
                .await
                .map_err(stored)?
                .ok_or_else(missing)
        };
        let message = find().await?;
        let target = message
            .target
            .clone()
            .filter(|_| message.author == RoomAuthor::User)
            .ok_or_else(|| {
                HostError::state("Only your own message to an Agent can be taken back.")
            })?;
        let cancelled = store
            .change_room_delivery(id, RoomDeliveryEvent::TakenBack.change().problem(None))
            .await;
        if !cancelled.map_err(stored)? {
            // It may have left since it was read above.
            if matches!(find().await?.delivery, None | Some(Cancelled | Failed)) {
                return Err(HostError::state(
                    "This message never arrived, so there is nothing to take back.",
                ));
            }
            let there = match target.kind {
                RoomTargetKind::Bot => {
                    let bots = self.bots().await?;
                    bots.bot(&target.id).is_some_and(|bot| !bot.archived)
                }
                RoomTargetKind::Assignment => {
                    let item = store.bot_assignment(&target.id).await.map_err(stored)?;
                    // One that starts gets its Terminal in a moment.
                    item.is_some_and(|item| {
                        item.state == BotAssignmentState::Preparing || can_be_told(&item)
                    })
                }
            };
            if !there {
                return Err(HostError::state(
                    "The Agent has finished, so it cannot be asked any more.",
                ));
            }
            if !store.ask_to_ignore(id, Utc::now()).await.map_err(stored)? {
                return Err(HostError::state(
                    "The Agent was already asked to ignore this message.",
                ));
            }
        }
        self.notice_room(message.project_id.as_deref());
        self.look_at_rooms();
        Ok(())
    }

    /// Goes before the messages that wait: it is about an earlier one.
    pub(super) async fn carry_room_recalls(
        &mut self,
        all: &ManagementBots,
        now: DateTime<Utc>,
    ) -> Result<()> {
        use RoomDelivery::{Answering, Cancelled, Failed, Queued, Sending, Uncertain};
        let store = self.runtime_store.clone();
        for (message, state) in store.open_room_recalls().await? {
            let Some(target) = &message.target else {
                continue;
            };
            match message.delivery {
                // Its reader does not have it yet.
                Some(Sending) => continue,
                // It was refused after all, so it need not leave again.
                Some(Queued) => {
                    self.settle_room_message(
                        &message,
                        RoomDeliveryEvent::TakenBack.change().problem(None),
                    )
                    .await?;
                    store.drop_room_recall(&message.id).await?;
                    continue;
                }
                Some(Failed | Cancelled) => {
                    store.drop_room_recall(&message.id).await?;
                    self.notice_room(message.project_id.as_deref());
                    continue;
                }
                _ => {}
            }
            let work = self.lead_work_of(&message.id).await?;
            let (kind, reader) = match work.as_ref().and_then(|work| work.worker_bot_id.as_ref()) {
                Some(bot) => (RoomTargetKind::Bot, bot),
                None => (target.kind, &target.id),
            };
            match (kind, state) {
                (RoomTargetKind::Bot, Queued) => {
                    let working = self.working_room_bot(reader).await?;
                    if let Some((chat, generation)) = working {
                        if message.chat_id.as_ref() == Some(&chat) {
                            self.recall_from_bot(&message, &generation, true).await?;
                        } else {
                            self.refuse_room_errand(&message, true, "").await?;
                        }
                        continue;
                    }
                    // Another program takes nothing until its turn ends.
                    let open = store.open_room_messages().await?;
                    let answers = open.iter().any(|other| {
                        other.delivery == Some(Answering) && other.target.as_ref() == Some(target)
                    });
                    if !answers {
                        self.tell_room_bot(all, reader, &message, true, now).await?;
                    }
                }
                (RoomTargetKind::Assignment, Queued) => {
                    self.recall_from_worker(&message, &target.id).await?;
                }
                (RoomTargetKind::Assignment, _) => {
                    if self.room_worker_on_the_way(&target.id).await?.is_none() {
                        self.move_recall(&message, Sending, Uncertain).await?;
                    }
                }
                (RoomTargetKind::Bot, _) => {}
            }
        }
        Ok(())
    }

    async fn move_recall(
        &self,
        message: &RoomMessage,
        from: RoomDelivery,
        to: RoomDelivery,
    ) -> Result<bool> {
        let store = &self.runtime_store;
        let moved = store.move_room_recall(&message.id, from, to).await?;
        if moved {
            self.notice_room(message.project_id.as_deref());
        }
        Ok(moved)
    }

    /// Nothing was sent and nothing will be.
    pub(super) async fn refuse_room_errand(
        &self,
        message: &RoomMessage,
        recall: bool,
        problem: &str,
    ) -> Result<()> {
        let (from, to) = (RoomDelivery::Queued, RoomDelivery::Failed);
        if recall {
            self.move_recall(message, from, to).await.map(|_| ())
        } else {
            let change = RoomDeliveryEvent::Unreachable.change();
            let change = change.problem(Some(problem).filter(|problem| !problem.is_empty()));
            self.settle_room_message(message, change).await
        }
    }

    /// `joins` a turn that is running.
    pub(super) async fn recall_from_bot(
        &mut self,
        message: &RoomMessage,
        generation: &str,
        joins: bool,
    ) -> Result<()> {
        use RoomDelivery::{Delivered, Queued, Sending};
        if !self.move_recall(message, Queued, Sending).await? {
            return Ok(());
        }
        let mut text = format!(
            "{} What you say is posted in the group chat.",
            recall_text(message)
        );
        let agent_changes = match (
            message
                .target
                .as_ref()
                .filter(|target| target.kind == RoomTargetKind::Bot),
            message.chat_id.as_deref(),
        ) {
            (Some(target), Some(chat)) => {
                match self.prepare_lead_agent_changes(&target.id, chat).await {
                    Ok(prepared) => prepared,
                    Err(error) => {
                        tracing::warn!(
                            "Agent changes were not added to the recalled message: {error}"
                        );
                        None
                    }
                }
            }
            _ => None,
        };
        if let Some(prepared) = &agent_changes {
            super::agent_changes_note::append(&mut text, prepared);
        }
        let sent =
            self.management_agent
                .tell_from_room(generation, text, Vec::new(), false, &message.id);
        // A refused one was never sent, so the next look tries again.
        let next = if sent.is_ok() { Delivered } else { Queued };
        self.move_recall(message, Sending, next).await?;
        if sent.is_ok() {
            if let Some(prepared) = agent_changes {
                if let Err(error) = self.commit_lead_agent_changes(prepared).await {
                    tracing::warn!(
                        "Agent changes were sent but their snapshot was not saved: {error}"
                    );
                }
            }
        }
        // What was said before in a running turn is read again until it ends,
        // and must not count as the answer a second time.
        if sent.is_ok() && !joins {
            self.runtime_store.wait_for_room_answer(&message.id).await?;
        }
        Ok(())
    }

    async fn recall_from_worker(&mut self, message: &RoomMessage, assignment: &str) -> Result<()> {
        use RoomDelivery::{Failed, Queued, Sending};
        let store = self.runtime_store.clone();
        let Some(item) = self.live_room_worker(assignment).await? else {
            return self.refuse_room_errand(message, true, "").await;
        };
        let (Some(tab), Some(session)) = (&item.tab_id, &item.session_id) else {
            return Ok(());
        };
        let free = self
            .mutation_queue
            .permits_workspace_execution(&store, &item.workspace_id, None)
            .await;
        if !self.is_ready_again(session) || !free {
            return Ok(());
        }
        let id = format!("{RECALL}{}", message.id);
        let text = recall_text(message);
        // Not every Agent reports that it was stopped.
        if item.state == BotAssignmentState::Stopped {
            let since = (Utc::now() - item.updated_at).to_std().unwrap_or_default();
            if since < AFTER_INTERRUPT || self.agent_presence.asks_the_user(session) {
                return Ok(());
            }
            let Ok(session) = self.room_worker_input(&item).await else {
                return Ok(());
            };
            if self.move_recall(message, Queued, Sending).await?
                && self.queue_room_text(&session, &id, &text).is_err()
            {
                self.move_recall(message, Sending, Failed).await?;
            }
            return Ok(());
        }
        let Ok(workspace) = self.management_workspace_target(&item.workspace_id).await else {
            return Ok(());
        };
        // Refused while the Agent asks something, or another text is typed.
        let Ok(target) = self.capture_management_agent_input(workspace, tab, session) else {
            return Ok(());
        };
        if self.move_recall(message, Queued, Sending).await? {
            let sent = self.queue_management_agent_message(ROOM_GENERATION, &id, &target, &text);
            if !matches!(sent, Outcome::Queued(_)) {
                self.move_recall(message, Sending, Queued).await?;
            }
        }
        Ok(())
    }

    pub(super) async fn finish_worker_recall(&self, id: &str, error: Option<&str>) -> Result<()> {
        let Some(message) = self.runtime_store.room_message(id).await? else {
            return Ok(());
        };
        let next = match error {
            None => RoomDelivery::Delivered,
            // Nothing was typed, so it can be tried again.
            Some(error) if error.contains(NOT_TYPED) => RoomDelivery::Queued,
            // The write may have stopped in the middle.
            Some(_) => RoomDelivery::Uncertain,
        };
        self.move_recall(&message, RoomDelivery::Sending, next)
            .await?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "room_undo_tests.rs"]
mod room_undo_tests;
