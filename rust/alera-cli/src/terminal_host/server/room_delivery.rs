//! Carries messages from the group chats to Bots and workers, and posts what
//! the Bots answer. A message is marked before it is sent, so a crash can
//! leave it unknown but never sends it twice.
use super::bot_chat_delivery::{waits_for_user, ChatDelivery, DeliveryProgress};
use super::management_bot_requests::can_continue;
use super::room_prompt::{compose, TurnReader};
use super::room_requests::can_be_told;
use super::room_worker_start::AFTER_INTERRUPT;
use super::{ServerActor, ServerCommand};
use crate::management_actions::Outcome;
use alera_core::runtime::{
    BotAssignment, BotAssignmentState, ManagementBots, RoomAnswer, RoomChat, RoomDelivery,
    RoomMessage, RoomTargetKind,
};
use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use std::collections::{HashMap, HashSet};
use std::time::Duration;

/// Marks a Terminal write as one from a room instead of a chat.
pub(super) const ROOM_GENERATION: &str = "room";
const WATCH_EVERY: Duration = Duration::from_secs(1);
const LOOK_AGAIN_AFTER: Duration = Duration::from_secs(30);
const THREAD: usize = 6;
const NEEDS_YOU: &str = "The Bot waits for your answer in its chat.";
const BUSY_WORKER: &str = "Waits until the worker is free.";

#[derive(Default)]
pub(super) struct RoomCourier {
    /// On once this Host has settled what the last one left.
    pub(super) enabled: bool,
    pub(super) keeps_host: bool,
    opening: HashMap<String, ChatDelivery>,
    timer: Option<tokio::task::JoinHandle<()>>,
}

impl Drop for RoomCourier {
    fn drop(&mut self) {
        if let Some(timer) = self.timer.take() {
            timer.abort();
        }
    }
}

impl ServerActor {
    /// Call after something a room waits for may have changed.
    pub(super) fn look_at_rooms(&self) {
        if self.rooms.enabled {
            let _ = self.inbox.send(ServerCommand::RoomTick);
        }
    }

    pub(super) async fn start_rooms(&mut self) {
        if let Err(error) = self.runtime_store.settle_interrupted_room_messages().await {
            // Without this step a message could be sent twice.
            tracing::error!("the group chats were not recovered: {error}");
            return;
        }
        self.rooms.enabled = true;
        self.handle_room_tick(Utc::now()).await;
    }

    pub(super) async fn handle_room_tick(&mut self, now: DateTime<Utc>) {
        if self.disposed || !self.rooms.enabled {
            return;
        }
        let watch = match self.carry_room_messages(now).await {
            Ok(watch) => watch.then_some(WATCH_EVERY),
            Err(error) => {
                tracing::warn!("the group chats could not go on: {error}");
                Some(LOOK_AGAIN_AFTER)
            }
        };
        self.rooms.keeps_host = watch.is_some();
        self.schedule_shutdown_if_idle();
        if let Some(timer) = self.rooms.timer.take() {
            timer.abort();
        }
        if let Some(wait) = watch {
            let inbox = self.inbox.clone();
            self.rooms.timer = Some(tokio::spawn(async move {
                tokio::time::sleep(wait).await;
                let _ = inbox.send(ServerCommand::RoomTick);
            }));
        }
    }

    /// Whether anything is still under way.
    async fn carry_room_messages(&mut self, now: DateTime<Utc>) -> Result<bool> {
        let store = self.runtime_store.clone();
        let mut open = store.open_room_messages().await?;
        for chat in store.room_chats_with_news().await? {
            if !self.is_in_turn(&chat.chat_id) {
                self.post_room_turns(chat, &open, now).await?;
            }
        }
        open = store.open_room_messages().await?;
        let all = self
            .bots()
            .await
            .map_err(|error| anyhow::anyhow!("{error}"))?;
        let mut busy = HashSet::new();
        for message in open {
            let Some(target) = message.target.clone() else {
                continue;
            };
            // One message at a time, in the order they were written.
            if !busy.insert((message.project_id.clone(), target.id.clone())) {
                continue;
            }
            match (target.kind, message.delivery) {
                (RoomTargetKind::Bot, Some(RoomDelivery::Queued)) => {
                    self.tell_room_bot(&all, &message, now).await?;
                }
                (RoomTargetKind::Bot, Some(RoomDelivery::Answering)) => {
                    self.watch_room_bot(&message, &target.id).await?;
                }
                (RoomTargetKind::Assignment, Some(RoomDelivery::Queued)) => {
                    self.tell_room_worker(&message, &target.id).await?;
                }
                (RoomTargetKind::Assignment, Some(RoomDelivery::Sending)) => {
                    // The write is confirmed on its own, unless the Terminal
                    // closed before that.
                    if self.live_room_worker(&target.id).await?.is_none() {
                        self.settle_room_message(
                            &message,
                            RoomDelivery::Sending,
                            RoomDelivery::Uncertain,
                            "The Terminal closed while it was sent.",
                        )
                        .await?;
                    }
                }
                _ => {}
            }
        }
        let chats = store.room_chats().await?;
        self.rooms
            .opening
            .retain(|chat, _| chats.iter().any(|known| known.chat_id == *chat));
        Ok(!store.open_room_messages().await?.is_empty()
            || chats.iter().any(|chat| {
                self.is_in_turn(&chat.chat_id) || !self.is_history_saved(&chat.chat_id)
            }))
    }

    fn is_history_saved(&self, chat: &str) -> bool {
        self.management_agent.named_status(chat).is_none_or(|live| {
            live["historyError"] == true
                || live["historySavedThroughCursor"] == live["latestCursor"]
        })
    }

    pub(super) async fn live_room_worker(&self, assignment: &str) -> Result<Option<BotAssignment>> {
        let item = self.runtime_store.bot_assignment(assignment).await?;
        Ok(item.filter(|item| {
            let live = item
                .session_id
                .as_deref()
                .and_then(|id| self.sessions.get(id));
            can_be_told(item)
                && live.is_some_and(|live| {
                    live.running() && Some(live.instance_id()) == item.session_instance
                })
        }))
    }

    fn is_in_turn(&self, chat: &str) -> bool {
        self.management_agent
            .named_status(chat)
            .is_some_and(|live| matches!(live["phase"].as_str(), Some("running" | "cancelling")))
    }

    /// Posts every turn that ended since the last look. Turns the user started
    /// in that chat itself stay there.
    async fn post_room_turns(
        &mut self,
        mut chat: RoomChat,
        open: &[RoomMessage],
        now: DateTime<Utc>,
    ) -> Result<()> {
        let store = self.runtime_store.clone();
        let bots = self
            .bots()
            .await
            .map_err(|error| anyhow::anyhow!("{error}"))?;
        let Some(bot_name) = bots.bot(&chat.bot_id).map(|bot| bot.name.clone()) else {
            return Ok(());
        };
        let mut question = open
            .iter()
            .find(|message| {
                message.delivery == Some(RoomDelivery::Answering)
                    && message.project_id == chat.project_id
                    && message
                        .target
                        .as_ref()
                        .is_some_and(|target| target.id == chat.bot_id)
            })
            .map(|message| message.id.clone());
        let mut reader = TurnReader::default();
        let mut after = chat.posted_sequence;
        loop {
            let page = store
                .management_history_page(&chat.chat_id, after, 128)
                .await?;
            for item in page["items"].as_array().into_iter().flatten() {
                let sequence = item["sequence"].as_i64().unwrap_or_default();
                let Some(turn) = reader.read(sequence, &item["event"]) else {
                    continue;
                };
                let of_room = turn.origin.as_deref() == Some("room");
                let answered = question.take_if(|_| of_room);
                let state = if turn.complete {
                    RoomDelivery::Answered
                } else {
                    RoomDelivery::Interrupted
                };
                let answer = (turn.origin.is_some() && !turn.text.is_empty()).then(|| RoomAnswer {
                    bot_name: bot_name.clone(),
                    text: turn.text,
                });
                let posted = store
                    .post_room_answer(
                        &chat,
                        turn.until,
                        answer,
                        answered.as_deref().map(|id| (id, state)),
                        now,
                    )
                    .await?;
                if !posted {
                    return Ok(());
                }
                chat.posted_sequence = turn.until;
                self.notice_room(&chat.project_id);
            }
            after = page["nextSequence"].as_i64().unwrap_or(after);
            if page["hasMore"] != true {
                return Ok(());
            }
        }
    }

    /// The chat of the Bot in this room, made when it is first needed.
    async fn room_chat(&mut self, project: &str, bot: &str) -> Result<String> {
        let store = self.runtime_store.clone();
        let known = store
            .room_chats()
            .await?
            .into_iter()
            .find(|chat| chat.project_id == project && chat.bot_id == bot);
        if let Some(chat) = known {
            let record = store.management_session(&chat.chat_id).await?;
            let live = self.management_agent.named_is_active(&chat.chat_id);
            if record.is_some_and(|record| !record.archived && (live || can_continue(&record))) {
                return Ok(chat.chat_id);
            }
        }
        let name = store
            .find_project(project)
            .await?
            .context("The project was removed.")?
            .name;
        let chat = uuid::Uuid::new_v4().to_string();
        let title: String = format!("Group: {name}").chars().take(80).collect();
        self.create_room_chat(bot, &chat, title)
            .await
            .map_err(|error| anyhow::anyhow!("{error}"))?;
        store.set_room_chat(project, bot, &chat).await?;
        Ok(chat)
    }

    async fn tell_room_bot(
        &mut self,
        all: &ManagementBots,
        message: &RoomMessage,
        now: DateTime<Utc>,
    ) -> Result<()> {
        let target = message.target.as_ref().context("No target")?;
        let queued = RoomDelivery::Queued;
        let Some(bot) = all.bot(&target.id).filter(|bot| !bot.archived) else {
            return self
                .settle_room_message(
                    message,
                    queued,
                    RoomDelivery::Failed,
                    "The Bot is archived.",
                )
                .await;
        };
        let chat = match self.room_chat(&message.project_id, &bot.id).await {
            Ok(chat) => chat,
            Err(error) => {
                return self
                    .settle_room_message(message, queued, RoomDelivery::Failed, &error.to_string())
                    .await
            }
        };
        let mut delivery = match self.rooms.opening.remove(&chat) {
            Some(delivery) => delivery,
            None => {
                if !self.management_agent.named_is_active(&chat) {
                    if let Err(error) = self.instruct(bot, &chat).await {
                        let error = error.to_string();
                        return self
                            .settle_room_message(message, queued, RoomDelivery::Failed, &error)
                            .await;
                    }
                }
                ChatDelivery::opening(bot.id.clone(), chat.clone())
            }
        };
        match self.continue_chat_delivery(&mut delivery, now).await {
            DeliveryProgress::Ready { generation } => {
                let live = self.management_agent.named_status(&chat);
                if live.as_ref().is_some_and(waits_for_user) {
                    self.explain_room_message(message, NEEDS_YOU).await?;
                } else {
                    return self.send_to_room_bot(message, &generation).await;
                }
            }
            DeliveryProgress::NotSent(error) => {
                return self
                    .settle_room_message(message, queued, RoomDelivery::Failed, &error)
                    .await;
            }
            _ => {
                let live = self.management_agent.named_status(&chat);
                if live.as_ref().is_some_and(waits_for_user) {
                    self.explain_room_message(message, NEEDS_YOU).await?;
                }
            }
        }
        self.rooms.opening.insert(chat, delivery);
        Ok(())
    }

    async fn send_to_room_bot(&mut self, message: &RoomMessage, generation: &str) -> Result<()> {
        use RoomDelivery::{Answering, Queued, Sending};
        let store = self.runtime_store.clone();
        let project = store.find_project(&message.project_id).await?;
        let worktree = match &message.workspace_id {
            Some(id) => store.find_workspace(id).await?.map(|found| found.name),
            None => None,
        };
        let thread = store.room_thread(&message.id, THREAD).await?;
        let project = project.map_or_else(String::new, |project| project.name);
        let text = compose(&project, worktree.as_deref(), &thread);
        if !store
            .move_room_message(&message.id, Queued, Sending, None)
            .await?
        {
            return Ok(());
        }
        let sent = self
            .management_agent
            .prompt_with(generation, text, Vec::new(), Some("room"));
        let problem = sent.as_ref().err().map(ToString::to_string);
        // A refused message was never sent, so the next look tries again.
        let next = if sent.is_ok() { Answering } else { Queued };
        store
            .move_room_message(&message.id, Sending, next, problem.as_deref())
            .await?;
        self.notice_room(&message.project_id);
        Ok(())
    }

    async fn watch_room_bot(&mut self, message: &RoomMessage, bot: &str) -> Result<()> {
        let chats = self.runtime_store.room_chats().await?;
        let chat = chats
            .iter()
            .find(|chat| chat.project_id == message.project_id && chat.bot_id == bot);
        let live = chat.and_then(|chat| self.management_agent.named_status(&chat.chat_id));
        let phase = live.as_ref().and_then(|live| live["phase"].as_str());
        // Its answer was looked for just before, and the history of a stopped
        // Agent is complete.
        let saved = chat.is_none_or(|chat| self.is_history_saved(&chat.chat_id));
        if matches!(phase, None | Some("stopped" | "failed")) && saved {
            let unread = self.runtime_store.room_chats_with_news().await?;
            let at_end = self.room_history_ended(chat, &unread).await?;
            if at_end {
                return self
                    .settle_room_message(
                        message,
                        RoomDelivery::Answering,
                        RoomDelivery::Interrupted,
                        "The Agent stopped before it finished.",
                    )
                    .await;
            }
            return Ok(());
        }
        let waits = live.as_ref().is_some_and(waits_for_user);
        self.explain_room_message(message, if waits { NEEDS_YOU } else { "" })
            .await
    }

    /// Whether no finished turn is left that still has to be posted.
    async fn room_history_ended(
        &self,
        chat: Option<&RoomChat>,
        unread: &[RoomChat],
    ) -> Result<bool> {
        let Some(chat) = chat.filter(|chat| unread.contains(chat)) else {
            return Ok(true);
        };
        let mut reader = TurnReader::default();
        let mut after = chat.posted_sequence;
        loop {
            let page = self
                .runtime_store
                .management_history_page(&chat.chat_id, after, 128)
                .await?;
            for item in page["items"].as_array().into_iter().flatten() {
                if reader.read(0, &item["event"]).is_some() {
                    return Ok(false);
                }
            }
            after = page["nextSequence"].as_i64().unwrap_or(after);
            if page["hasMore"] != true {
                return Ok(true);
            }
        }
    }

    async fn tell_room_worker(&mut self, message: &RoomMessage, assignment: &str) -> Result<()> {
        use RoomDelivery::{Failed, Queued, Sending};
        let store = self.runtime_store.clone();
        let Some(item) = self.live_room_worker(assignment).await? else {
            return self
                .settle_room_message(message, Queued, Failed, "The worker is no longer there.")
                .await;
        };
        let (Some(tab), Some(session)) = (&item.tab_id, &item.session_id) else {
            return Ok(());
        };
        let workspace = match self.management_workspace_target(&item.workspace_id).await {
            Ok(workspace) => workspace,
            Err(error) => {
                let error = error.to_string();
                return self
                    .settle_room_message(message, Queued, Failed, &error)
                    .await;
            }
        };
        let free = self
            .mutation_queue
            .permits_workspace_execution(&store, &item.workspace_id, None)
            .await;
        if !free {
            return self.explain_room_message(message, BUSY_WORKER).await;
        }
        // Not every Agent reports that it was stopped.
        if item.state == BotAssignmentState::Stopped {
            let since = (Utc::now() - item.updated_at).to_std().unwrap_or_default();
            if since < AFTER_INTERRUPT {
                return Ok(());
            }
            if store
                .move_room_message(&message.id, Queued, Sending, None)
                .await?
            {
                self.type_to_room_worker(message, &item).await?;
                self.notice_room(&message.project_id);
            }
            return Ok(());
        }
        // Refused while the Agent works or shows a question of its own.
        let Ok(target) = self.capture_management_agent_input(workspace, tab, session) else {
            return self.explain_room_message(message, BUSY_WORKER).await;
        };
        if !store
            .move_room_message(&message.id, Queued, Sending, None)
            .await?
        {
            return Ok(());
        }
        let sent = self.queue_management_agent_message(
            ROOM_GENERATION,
            &message.id,
            &target,
            &message.text,
        );
        if !matches!(sent, Outcome::Queued(_)) {
            return self
                .settle_room_message(message, Sending, Queued, BUSY_WORKER)
                .await;
        }
        self.notice_room(&message.project_id);
        Ok(())
    }

    /// The Terminal took the message, or refused it before it was typed.
    pub(super) async fn finish_room_worker_message(&mut self, id: &str, error: Option<String>) {
        let result: Result<()> = async {
            let Some(message) = self.runtime_store.room_message(id).await? else {
                return Ok(());
            };
            let (next, problem) = match &error {
                None => (RoomDelivery::Delivered, ""),
                // The write may have stopped in the middle.
                Some(error) => (RoomDelivery::Uncertain, error.as_str()),
            };
            self.settle_room_message(&message, RoomDelivery::Sending, next, problem)
                .await
        }
        .await;
        if let Err(error) = result {
            tracing::warn!("a message to a worker was not recorded: {error}");
        }
        self.look_at_rooms();
    }

    pub(super) async fn settle_room_message(
        &self,
        message: &RoomMessage,
        from: RoomDelivery,
        to: RoomDelivery,
        problem: &str,
    ) -> Result<()> {
        let problem = Some(problem).filter(|problem| !problem.is_empty());
        if self
            .runtime_store
            .move_room_message(&message.id, from, to, problem)
            .await?
        {
            self.notice_room(&message.project_id);
        }
        Ok(())
    }

    /// Says why a message waits, once.
    async fn explain_room_message(&self, message: &RoomMessage, problem: &str) -> Result<()> {
        let Some(state) = message.delivery else {
            return Ok(());
        };
        if message.problem.as_deref().unwrap_or_default() == problem {
            return Ok(());
        }
        self.settle_room_message(message, state, state, problem)
            .await
    }
}
