//! Carries messages from the group chats to Bots and workers, and posts what
//! the Bots answer. A message is marked before it is sent, so a crash can
//! leave it unknown but never sends it twice.
use super::bot_chat_delivery::{waits_for_user, ChatDelivery, DeliveryProgress};
use super::keep_warm_asking::{is_all_well, CHECK};
use super::lead_settings_requests::provider_of;
use super::management_bot_requests::can_continue;
use super::room_attachments::{for_a_bot, with_files};
use super::room_commands::Meaning;
use super::room_outline::name_other_computers;
use super::room_prompt::{compose, Place, TurnReader, ABOUT, NO_ANSWER};
use super::room_undo::RECALL;
use super::room_worker_start::AFTER_INTERRUPT;
use super::{ServerActor, ServerCommand};
use crate::management_actions::Outcome;
use crate::management_room_mcp::message_link;
use crate::terminal_host::session::NOT_TYPED;
use alera_core::runtime::{
    group_chat_title, BotAssignment, BotAssignmentState, ManagementBots, RoomAnswer,
    RoomAnswerPostOptions, RoomAuthor, RoomChat, RoomDelivery, RoomDeliveryChange,
    RoomDeliveryEvent, RoomMessage, RoomTargetKind,
};
use anyhow::Result;
use chrono::{DateTime, Utc};
use std::collections::{HashMap, HashSet};
use std::time::Duration;

/// Marks a Terminal write as one from a room instead of a chat.
pub(super) const ROOM_GENERATION: &str = "room";
const WATCH_EVERY: Duration = Duration::from_secs(1);
/// While nothing else goes on, only an approval can still expire.
const WATCH_WAITING_EVERY: Duration = Duration::from_secs(20);
const LOOK_AGAIN_AFTER: Duration = Duration::from_secs(30);
const THREAD: usize = 6;
const NEEDS_YOU: &str = "The Bot waits for your answer in its chat.";
const WITHDRAWN: &str = "Stopped before the Agent read it.";
const OWN_TURN: &str = "A command runs on its own, so it is sent when the turn is done.";
const TURN_OF_ITS_OWN: &str = "Waits until the Bot has finished what it does now.";
const BUSY_WORKER: &str = "Waits until the worker is free.";
const CHANGING_WORKTREE: &str = "Waits until the change of the worktree is done.";
pub(super) const UNHEARD_WORKER: &str = "Not sent yet: no Agent has reported from this Terminal since Alera connected to it, so Alera cannot tell whether it takes a message. It is sent as soon as the Agent reports.";
const INTERRUPTED_WORKER: &str = "Not sent yet: the Agent was interrupted, and its input may still hold text. The message is sent after the next turn in its Terminal.";
pub(super) const SELF_STOPPED_UNVERIFIED: &str = "Not sent yet: the Agent stopped on its own, and Alera cannot confirm that its input is empty. Check its Terminal.";
const TYPING_WORKER: &str = "Waits until another message to this Agent is typed.";
const MOVING_WORKER: &str =
    "Not sent yet: this Terminal is being moved to another worktree or device.";
pub(super) const OPENING_WORKER: &str = "Waits until the reopened Agent says that it is ready.";
pub(super) const PHONE_WRITES: &str = "Not sent yet: a phone uses this Terminal and has text there that was not sent. The message goes out when that text is sent or the phone leaves the Terminal.";
const ASKING_WORKER: &str = "Not sent yet: the worker shows a question or an approval in its Terminal. It is sent after you answered there.";

/// Names a step after its place in the history.
fn step_id(chat: &str, sequence: i64) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(format!("{chat}:{sequence}"));
    let mut bytes = [0; 16];
    bytes.copy_from_slice(&digest[..16]);
    uuid::Builder::from_random_bytes(bytes)
        .into_uuid()
        .to_string()
}

#[cfg(test)]
type DispatchProfileLookup =
    std::sync::Arc<dyn Fn(&str) -> Option<alera_core::runtime::AgentProfile> + Send + Sync>;

#[derive(Default)]
pub(super) struct RoomCourier {
    /// On once this Host has settled what the last one left.
    pub(super) enabled: bool,
    pub(super) keeps_host: bool,
    pub(super) next_look: Option<Duration>,
    pub(super) opening: HashMap<String, ChatDelivery>,
    /// Reopened Agents, and since when each one said that it is there.
    pub(super) reopened: HashMap<String, Option<tokio::time::Instant>>,
    /// Terminals whose Agent said that it went on with an earlier conversation.
    pub(super) resumed: std::collections::HashSet<String>,
    /// Tabs an open question points to.
    pub(super) question_tabs: std::collections::HashSet<String>,
    /// The keys of the user that no Hook has answered to yet.
    pub(super) typed: super::terminal_typing::TerminalTyping,
    /// What an Agent said in the turn that still runs.
    pub(super) said: HashMap<String, String>,
    /// Conversations whose first message was compared with older work.
    pub(super) read_beginnings: std::collections::HashSet<String>,
    /// Agents that did not name their commands yet, and since when.
    pub(super) unnamed: HashMap<String, tokio::time::Instant>,
    pub(super) warm: super::keep_warm::KeepWarm,
    pub(super) lead: super::room_lead_presence::LeadPresence,
    pub(super) fresh: super::lead_fresh_chat::FreshChat,
    pub(super) rotation: super::lead_rotation::Watch,
    pub(super) settings_news: super::lead_settings_requests::LeadSettingsNews,
    /// What a test says is free.
    #[cfg(test)]
    pub(super) memory: Option<super::bot_worker_limit::Memory>,
    /// Optional quota exhaustion source for dispatch order selection.
    pub(super) quota_lookup:
        Option<std::sync::Arc<dyn super::bot_dispatch_order::QuotaExhaustedLookup>>,
    /// Deterministic profile lookup override for dispatch order unit tests.
    #[cfg(test)]
    pub(super) dispatch_profile_lookup: Option<DispatchProfileLookup>,
    pub(super) live: super::room_live_replies::LiveReplies,
    pub(super) begun: super::attachment_content::Begun,
    pub(super) updates: super::room_updates::RoomUpdates,
    pub(super) files: super::named_file_looks::FileLooks,
    pub(super) work: super::work_places::WorkPlaces,
    pub(super) merges: super::merge_lane::MergeLane,
    /// How the other computers answered when a project was looked for.
    pub(super) remote_hosts: super::remote_room_work::RemoteHosts,
    pub(super) remote_checks: super::remote_room_work::RemoteChecks,
    pub(super) lost_orders: super::remote_lead_orders::LostOrders,
    /// Set only while the tool call they belong to goes on.
    pub(super) lead_files: Option<super::remote_lead_files::LeadFiles>,
    pub(super) peer_writes: super::peer_file_writing::PeerWrites,
    /// The Bots that waited for an approval at the last look.
    pub(super) waiting: Vec<serde_json::Value>,
    pub(super) models: super::agent_models::AgentModels,
    pub(super) reviews: super::room_review::ReviewScans,
    pub(super) fetches: super::remote_result_files::Fetches,
    pub(super) model_switches: super::agent_model_switch::PendingModelSwitches,
    pub(super) model_menus: super::terminal_model_menu::TerminalModelMenus,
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
        self.look_at_question_tabs().await;
        self.cleanup_orphan_report_pictures().await;
        self.cleanup_peer_files().await;
        self.handle_room_tick(Utc::now()).await;
    }

    pub(super) async fn handle_room_tick(&mut self, now: DateTime<Utc>) {
        if self.disposed || !self.rooms.enabled {
            return;
        }
        let watch = match self.carry_room_messages(now).await {
            Ok(watch) => watch,
            Err(error) => {
                tracing::warn!("the group chats could not go on: {error}");
                Some(LOOK_AGAIN_AFTER)
            }
        };
        self.show_live_replies().await;
        self.show_lead_changes().await;
        self.look_for_suggestion();
        self.rooms.keeps_host = watch.is_some() || self.rooms.rotation.held.is_some();
        let waits = self.show_waiting_bots().await;
        let watch = watch.or(waits.then_some(WATCH_WAITING_EVERY));
        let watch = watch.into_iter().chain(self.rooms.rotation.next).min();
        self.rooms.next_look = watch;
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

    /// When to look again. None when nothing is under way.
    async fn carry_room_messages(&mut self, now: DateTime<Utc>) -> Result<Option<Duration>> {
        let store = self.runtime_store.clone();
        let open = store.open_room_messages().await?;
        let live = store.room_state().await?.live_replies;
        for chat in store.room_chats_with_news().await? {
            if live || !self.is_in_turn(&chat.chat_id) || self.owes_a_reply(&chat, &open) {
                self.post_room_turns(chat, &open, live, now).await?;
            }
        }
        let mut all = self
            .bots()
            .await
            .map_err(|error| anyhow::anyhow!("{error}"))?;
        self.carry_room_recalls(&all, now).await?;
        let open = store.open_room_messages().await?;
        if self.rotate_lead(&open, now).await? {
            all = self
                .bots()
                .await
                .map_err(|error| anyhow::anyhow!("{error}"))?;
        }
        let holds = store.room_holds(now).await?;
        // Whoever still has an earlier message on its way.
        let mut busy = HashSet::new();
        let mut answering = HashSet::new();
        let of_bots = store.bot_work_with_messages().await?;
        for message in open {
            let Some(mut target) = message.target.clone() else {
                continue;
            };
            // Work of the lead is read by its Bot, in line with all else that
            // is meant for that Bot.
            let work = of_bots.get(&target.id).cloned();
            if let Some(bot) = work.as_ref().and_then(|work| work.worker_bot_id.clone()) {
                target.kind = RoomTargetKind::Bot;
                target.id = bot;
            }
            // The user may still undo it. What follows it waits too.
            if holds.contains_key(&message.id) {
                busy.insert(target.id);
                continue;
            }
            if target.kind == RoomTargetKind::Bot {
                if message.delivery == Some(RoomDelivery::Answering) {
                    self.watch_room_bot(&message).await?;
                    answering.insert(target.id);
                    continue;
                }
                if self.rooms.rotation.held.as_ref() == Some(&target.id) {
                    continue;
                }
                // An Agent that takes messages while it works gets them now
                // and decides itself what to do with them.
                if !busy.contains(&target.id) {
                    let working = self.working_room_bot(&target.id).await?;
                    if let Some((chat, generation)) = working {
                        // Only what belongs to the work of this turn joins it.
                        if let Some(work) = &work {
                            let now = self.lead_work_in_turn(&chat).await?;
                            if now.is_none_or(|now| now.id != work.id) {
                                self.explain_room_message(&message, TURN_OF_ITS_OWN).await?;
                                continue;
                            }
                        }
                        // It must not hold up what can be sent now.
                        match self.meaning_in(&message, &chat, work.is_some()) {
                            Meaning::Words => {}
                            Meaning::Unknown => continue,
                            Meaning::Command => {
                                self.explain_room_message(&message, OWN_TURN).await?;
                                continue;
                            }
                        }
                        self.send_to_room_bot(&target.id, &message, &chat, &generation)
                            .await?;
                        let now = store.room_message(&message.id).await?;
                        if now.is_some_and(|m| m.delivery == Some(RoomDelivery::Queued)) {
                            busy.insert(target.id);
                        }
                        continue;
                    }
                }
                if answering.contains(&target.id) {
                    self.explain_wait(&message, &target.id).await?;
                    busy.insert(target.id);
                    continue;
                }
            }
            // It goes to another computer. Its work is not here, which must
            // not read as work that is gone.
            if store.is_remote_message(&message.id).await? {
                continue;
            }
            // One message at a time, in the order they were written.
            if !busy.insert(target.id.clone()) {
                continue;
            }
            match (target.kind, message.delivery) {
                (RoomTargetKind::Bot, Some(RoomDelivery::Queued)) => {
                    self.tell_room_bot(&all, &target.id, &message, false, now)
                        .await?;
                }
                (RoomTargetKind::Assignment, Some(RoomDelivery::Queued)) => {
                    self.tell_room_worker(&message, &target.id).await?;
                }
                (RoomTargetKind::Assignment, Some(RoomDelivery::Sending)) => {
                    // The write is confirmed on its own, unless the Terminal
                    // closed before that.
                    let item = store.bot_assignment(&target.id).await?;
                    let terminal_is_open = item
                        .as_ref()
                        .is_some_and(|item| self.runs_in_its_terminal(item));
                    // Work of another computer is not given its task until its
                    // Agent is ready for it. That is not a closed Terminal.
                    if !terminal_is_open && !self.waits_for_peer_task(&target.id) {
                        if let Some(item) = item {
                            self.fail_room_worker_message(
                                &message,
                                &item,
                                RoomDeliveryEvent::SendUnknown,
                                "The Terminal closed while it was sent.",
                            )
                            .await?;
                        } else {
                            self.settle_room_message(
                                &message,
                                RoomDeliveryEvent::SendUnknown
                                    .change()
                                    .problem(Some("The Terminal closed while it was sent.")),
                            )
                            .await?;
                        }
                    }
                }
                _ => {}
            }
        }
        self.follow_lead_work().await?;
        self.tick_model_switches().await;
        self.tick_terminal_model_menus().await;
        self.look_at_titles_of_bots().await?;
        let chats = store.room_chats().await?;
        self.rooms.unnamed.retain(|chat, _| {
            let mut known = chats.iter();
            known.any(|known| known.chat_id == *chat) && self.management_agent.named_is_active(chat)
        });
        self.rooms
            .opening
            .retain(|chat, _| chats.iter().any(|known| known.chat_id == *chat));
        let open = store.open_room_messages().await?;
        // Another computer types these, on its own time.
        let mut elsewhere = std::collections::HashSet::new();
        for message in &open {
            if store.is_remote_message(&message.id).await? {
                elsewhere.insert(message.id.as_str());
            }
        }
        let active = open.iter().any(|message| {
            !elsewhere.contains(message.id.as_str())
                && !holds.contains_key(&message.id)
                && !(message.delivery == Some(RoomDelivery::Queued)
                    && message
                        .target
                        .as_ref()
                        .is_some_and(|t| self.rooms.rotation.held.as_ref() == Some(&t.id)))
        }) || !store.open_room_recalls().await?.is_empty()
            || !self.rooms.model_switches.is_empty()
            || !self.rooms.model_menus.is_empty()
            || chats.iter().any(|chat| {
                self.is_in_turn(&chat.chat_id) || !self.is_history_saved(&chat.chat_id)
            });
        let held = open.iter().filter_map(|message| holds.get(&message.id));
        let ends = held.min().map(|until| {
            let left = (*until - now).to_std().unwrap_or_default();
            left + Duration::from_millis(1)
        });
        // An open menu waits for the next key.
        let every = match self.rooms.model_menus.in_a_menu() {
            true => super::terminal_model_menu::MENU_LOOK_EVERY,
            false => WATCH_EVERY,
        };
        let watch = active.then_some(every);
        Ok(watch.into_iter().chain(ends).min())
    }

    fn is_history_saved(&self, chat: &str) -> bool {
        self.management_agent.named_status(chat).is_none_or(|live| {
            live["historyError"] == true
                || live["historySavedThroughCursor"] == live["latestCursor"]
        })
    }

    pub(super) async fn live_room_worker(&self, assignment: &str) -> Result<Option<BotAssignment>> {
        let item = self.runtime_store.bot_assignment(assignment).await?;
        Ok(item.filter(|item| self.can_reach(item)))
    }

    /// The worker while something is on its way to it. Work that is accepted in
    /// that moment cannot be told more, but its Terminal is still there.
    pub(super) async fn room_worker_on_the_way(
        &self,
        assignment: &str,
    ) -> Result<Option<BotAssignment>> {
        let item = self.runtime_store.bot_assignment(assignment).await?;
        Ok(item.filter(|item| self.can_reach(item) || self.runs_in_its_terminal(item)))
    }

    fn is_in_turn(&self, chat: &str) -> bool {
        self.management_agent
            .named_status(chat)
            .is_some_and(|live| matches!(live["phase"].as_str(), Some("running" | "cancelling")))
    }

    /// The chat and process of a Bot that takes messages while it works.
    pub(super) async fn working_room_bot(&self, bot: &str) -> Result<Option<(String, String)>> {
        let chats = self.runtime_store.room_chats().await?;
        Ok(chats
            .into_iter()
            .filter(|chat| chat.project_id.is_none() && chat.bot_id == bot)
            .find(|chat| self.management_agent.takes_more(&chat.chat_id))
            .and_then(|chat| {
                let live = self.management_agent.named_status(&chat.chat_id)?;
                Some((chat.chat_id, live["generation"].as_str()?.to_owned()))
            }))
    }

    /// Says why a Bot that works does not get the message yet.
    async fn explain_wait(&mut self, message: &RoomMessage, bot: &str) -> Result<()> {
        let chats = self.runtime_store.room_chats().await?;
        let chat = chats
            .iter()
            .find(|chat| chat.project_id.is_none() && chat.bot_id == bot);
        let Some(chat) = chat.map(|chat| chat.chat_id.as_str()) else {
            return Ok(());
        };
        let live = self.management_agent.named_status(chat);
        let why = if live.as_ref().is_some_and(waits_for_user) {
            NEEDS_YOU
        } else {
            self.management_agent.takes_none(chat).unwrap_or_default()
        };
        self.explain_room_message(message, why).await
    }

    /// Whether an Agent may have said something for the group chat although
    /// it goes on working: a finished turn, or about a message it read since.
    fn owes_a_reply(&self, chat: &RoomChat, open: &[RoomMessage]) -> bool {
        let began = self.management_agent.answers(&chat.chat_id);
        open.iter().any(|message| {
            message.delivery == Some(RoomDelivery::Answering)
                && message.chat_id.as_ref() == Some(&chat.chat_id)
                && Some(&message.id) != began.as_ref()
        })
    }

    /// Posts every turn that ended since the last look. Turns the user started
    /// in that chat itself stay there.
    async fn post_room_turns(
        &mut self,
        mut chat: RoomChat,
        open: &[RoomMessage],
        live: bool,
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
        // Only a turn from before messages were named in the history needs it.
        let mut question = open
            .iter()
            .find(|message| {
                message.delivery == Some(RoomDelivery::Answering)
                    && message.chat_id.as_ref() == Some(&chat.chat_id)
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
                let turn = reader.read(sequence, &item["event"]);
                for step in reader.take_steps().into_iter().filter(|_| live) {
                    let id = step_id(&chat.chat_id, step.until);
                    let said = RoomAnswer {
                        bot_name: bot_name.clone(),
                        text: step.text,
                        about: step.about,
                    };
                    let question = step.answers.as_deref();
                    if store
                        .post_room_step(&chat, &id, said, question, now)
                        .await?
                    {
                        self.attach_report_pictures(&id).await;
                        self.notice_room(None);
                    }
                }
                for reply in reader.take_early() {
                    let answer = RoomAnswer {
                        bot_name: bot_name.clone(),
                        text: self.with_shown_links(reply.text, &reply.answers).await?,
                        about: None,
                    };
                    // Read again until the turn ends, but posted once.
                    if let Some(ids) = store
                        .post_early_room_answer_ids(&chat, answer, &reply.answers, now)
                        .await?
                    {
                        for id in &ids {
                            self.attach_report_pictures(id).await;
                        }
                        self.notice_lead_work(&reply.answers).await?;
                        self.notice_room(None);
                    }
                }
                let Some(turn) = turn else {
                    continue;
                };
                let of_room = turn.origin.as_deref() == Some("room");
                let mut answered = turn.answers;
                if answered.is_empty() && of_room {
                    answered.extend(question.take());
                }
                if item["event"]["kind"] == "promptRejected"
                    && item["event"]["quotaExhausted"] == true
                    && self
                        .requeue_lead_turn(&chat, turn.until, &answered, now)
                        .await?
                {
                    chat.posted_sequence = turn.until;
                    self.notice_room(None);
                    continue;
                }
                let state = if turn.complete {
                    RoomDelivery::Answered
                } else {
                    RoomDelivery::Interrupted
                };
                let mut text = turn.text;
                if of_room && turn.complete && is_all_well(&text) {
                    // The card of a question answers the user without words.
                    let left = store.answer_with_questions(&chat.bot_id, &answered).await?;
                    match left {
                        Some(left) if left.len() < answered.len() => {
                            text.clear();
                            if !left.is_empty() {
                                let answer = RoomAnswer {
                                    bot_name: bot_name.clone(),
                                    text: NO_ANSWER.to_owned(),
                                    about: None,
                                };
                                // Posted once, also when this is read again.
                                store
                                    .post_early_room_answer_ids(&chat, answer, &left, now)
                                    .await?;
                                answered.retain(|id| !left.contains(id));
                            }
                        }
                        _ => text = NO_ANSWER.to_owned(),
                    }
                }
                if let Some(ran) = turn.command.filter(|_| turn.complete && text.is_empty()) {
                    text = format!("Ran {ran}.");
                }
                let text = self.with_shown_links(text, &answered).await?;
                let answer = (turn.origin.is_some() && !text.is_empty()).then(|| RoomAnswer {
                    bot_name: bot_name.clone(),
                    text,
                    about: turn.about,
                });
                let step = turn.step.map(|step| step_id(&chat.chat_id, step));
                let step = step.as_deref();
                let Some(ids) = store
                    .post_room_answer_ids(
                        &chat,
                        turn.until,
                        answer,
                        &answered,
                        RoomAnswerPostOptions { state, step, now },
                    )
                    .await?
                else {
                    return Ok(());
                };
                for id in &ids {
                    self.attach_report_pictures(id).await;
                }
                chat.posted_sequence = turn.until;
                self.notice_lead_work(&answered).await?;
                if turn.complete && chat.project_id.is_none() {
                    self.record_lead_turn_usage(&chat.chat_id, &chat.bot_id, now)
                        .await;
                    self.check_todos_after_turn(&chat.bot_id, &chat.chat_id, now)
                        .await;
                }
                self.notice_room(None);
            }
            after = page["nextSequence"].as_i64().unwrap_or(after);
            if page["hasMore"] != true {
                return Ok(());
            }
        }
    }

    /// A Bot knows its own copy of a message, which nobody else sees.
    async fn with_shown_links(&self, mut text: String, answered: &[String]) -> Result<String> {
        let ids: Vec<&str> = answered.iter().map(String::as_str).collect();
        for (copy, original) in self.runtime_store.room_originals(&ids).await? {
            text = text.replace(&message_link(&copy), &message_link(&original));
        }
        Ok(text)
    }

    /// The chat in which the Bot answers, made when it is first needed.
    pub(super) async fn room_chat(&mut self, bot: &str, name: &str) -> Result<String> {
        let store = self.runtime_store.clone();
        let known = store
            .room_chats()
            .await?
            .into_iter()
            .find(|chat| chat.project_id.is_none() && chat.bot_id == bot);
        if let Some(chat) = known {
            let record = store.management_session(&chat.chat_id).await?;
            let live = self.management_agent.named_is_active(&chat.chat_id);
            if record.is_some_and(|record| !record.archived && (live || can_continue(&record))) {
                return Ok(chat.chat_id);
            }
        }
        let chat = uuid::Uuid::new_v4().to_string();
        // Only the lead has one.
        let shared = Box::pin(self.shared_lead_agent(bot)).await;
        let provider = shared.as_ref().and_then(provider_of);
        // Its name tells it from the group chat itself in the list.
        self.create_room_chat(bot, &chat, group_chat_title(name), provider)
            .await
            .map_err(|error| anyhow::anyhow!("{error}"))?;
        store.set_room_chat(bot, &chat).await?;
        self.tell_tool_caller(&chat).await;
        if let Some(shared) = shared {
            Box::pin(self.choose_shared_lead_agent(bot, &chat, shared)).await;
        }
        Ok(chat)
    }

    /// `recall` asks to ignore the message instead of sending it.
    pub(super) async fn tell_room_bot(
        &mut self,
        all: &ManagementBots,
        reader: &str,
        message: &RoomMessage,
        recall: bool,
        now: DateTime<Utc>,
    ) -> Result<()> {
        let Some(bot) = all.bot(reader).filter(|bot| !bot.archived) else {
            return self
                .refuse_room_errand(message, recall, "The Bot is archived.")
                .await;
        };
        let chat = match self.room_chat(&bot.id, &bot.name).await {
            Ok(chat) => chat,
            Err(error) => {
                return self
                    .refuse_room_errand(message, recall, &error.to_string())
                    .await;
            }
        };
        // Another conversation never got it.
        if recall && message.chat_id.as_ref() != Some(&chat) {
            return self.refuse_room_errand(message, recall, "").await;
        }
        let mut delivery = match self.rooms.opening.remove(&chat) {
            Some(delivery) => delivery,
            None => {
                if !self.management_agent.named_is_active(&chat) {
                    if let Err(error) = self.instruct(bot, &chat).await {
                        let error = error.to_string();
                        return self.refuse_room_errand(message, recall, &error).await;
                    }
                }
                ChatDelivery::opening(bot.id.clone(), chat.clone())
            }
        };
        match self.continue_chat_delivery(&mut delivery, now).await {
            DeliveryProgress::Ready { generation } => {
                let live = self.management_agent.named_status(&chat);
                if live.as_ref().is_some_and(waits_for_user)
                    || live.as_ref().is_some_and(|l| l["signedOut"] == true)
                        && self.rooms.rotation.checking_chat.as_deref() == Some(&chat)
                {
                    if !recall {
                        self.explain_room_message(message, NEEDS_YOU).await?;
                    }
                } else if recall {
                    return self.recall_from_bot(message, &generation, false).await;
                } else {
                    return self
                        .send_to_room_bot(&bot.id, message, &chat, &generation)
                        .await;
                }
            }
            DeliveryProgress::NotSent(error) => {
                return self.refuse_room_errand(message, recall, &error).await;
            }
            _ => {
                let live = self.management_agent.named_status(&chat);
                if !recall
                    && (live.as_ref().is_some_and(waits_for_user)
                        || live.as_ref().is_some_and(|live| live["phase"] != "ready"))
                {
                    self.explain_wait(message, &bot.id).await?;
                }
            }
        }
        self.rooms.opening.insert(chat, delivery);
        Ok(())
    }

    async fn send_to_room_bot(
        &mut self,
        reader: &str,
        message: &RoomMessage,
        chat: &str,
        generation: &str,
    ) -> Result<()> {
        let store = self.runtime_store.clone();
        let work = self.lead_work_of(&message.id).await?;
        let continuing = message.problem.as_deref() == Some(super::lead_rotation::CONTINUATION);
        // Never replay a slash command against a different provider.
        let meaning = if continuing {
            Meaning::Words
        } else {
            self.meaning_in(message, chat, work.is_some())
        };
        if meaning == Meaning::Unknown {
            return Ok(());
        }
        let project = match &message.project_id {
            Some(id) => store.find_project(id).await?.map(|found| found.name),
            None => None,
        };
        let worktree = match &message.workspace_id {
            Some(id) => store.find_workspace(id).await?.map(|found| found.name),
            None => None,
        };
        let mut thread = store.room_thread(&message.id, THREAD).await?;
        name_other_computers(&store, &mut thread).await?;
        let working = self.management_agent.takes_more(chat);
        let command = meaning == Meaning::Command;
        let (outline, until) = match command {
            true => Default::default(),
            false => self.outline_for(reader, chat, &thread).await?,
        };
        let asked = match command {
            true => Default::default(),
            false => self.question_note(reader).await?,
        };
        let mut outline = outline + &asked.text;
        if continuing {
            outline.push_str("\nThe previous Agent exhausted its quota on this message. Continue only unfinished work. Check the handoff, existing assignments and actual effects first. Never repeat a completed action or retry an uncertain operation.\n");
        }
        let mut text = if command {
            message.text.clone()
        } else {
            let others = self.others_asked(&message.id).await?;
            let handoffs = store.room_handoffs(&[&message.id]).await?;
            let place = Place {
                handoff: handoffs.get(&message.id),
                others: &others,
                project: project.as_deref(),
                worktree: worktree.as_deref(),
                work: work.as_ref(),
            };
            compose(working, place, &thread, &outline)
        };
        // A slash command must remain the exact payload understood by the Agent.
        let agent_changes = if command {
            None
        } else {
            match self.prepare_lead_agent_changes(reader, chat).await {
                Ok(prepared) => prepared,
                Err(error) => {
                    tracing::warn!(
                        "Agent changes were not added to the group-chat message: {error}"
                    );
                    None
                }
            }
        };
        if let Some(prepared) = &agent_changes {
            super::agent_changes_note::append(&mut text, prepared);
        }
        let files = for_a_bot(self.files_of(&message.id).await?);
        if !store.send_room_message_to(&message.id, chat).await? {
            return Ok(());
        }
        let quiet = if !command && message.author == RoomAuthor::User {
            self.append_pending_wakes(&mut text, chat, Some(reader), Utc::now())
                .await
        } else {
            None
        };
        let sent =
            self.management_agent
                .tell_from_room(generation, text, files, command, &message.id);
        if let Some(claim) = quiet {
            if let Err(error) = self.finish_wake_batch(claim, sent.is_ok()).await {
                tracing::warn!(
                    "Quiet notices in the group-chat message could not be settled: {error}"
                );
            }
        }
        let problem = sent.as_ref().err().map(|error| {
            self.management_agent
                .takes_none(chat)
                .map_or_else(|| error.to_string(), str::to_owned)
        });
        // A refused message was never sent, so the next look tries again.
        let next = if sent.is_ok() {
            RoomDeliveryEvent::BotTook
        } else {
            RoomDeliveryEvent::NotSent
        };
        let problem = if continuing && sent.is_err() {
            message.problem.clone()
        } else {
            problem
        };
        store
            .change_room_delivery(&message.id, next.change().problem(problem.as_deref()))
            .await?;
        if sent.is_ok() && !command {
            store.mark_room_outline(chat, until).await?;
            store
                .mark_question_ends_told(&asked.told, Utc::now())
                .await?;
        }
        if sent.is_ok() {
            if let Some(prepared) = agent_changes {
                if let Err(error) = self.commit_lead_agent_changes(prepared).await {
                    tracing::warn!(
                        "Agent changes were sent but their snapshot was not saved: {error}"
                    );
                }
            }
        }
        self.notice_room(message.project_id.as_deref());
        Ok(())
    }

    /// The names of the other Bots that got the same message.
    async fn others_asked(&self, id: &str) -> Result<Vec<String>> {
        let store = &self.runtime_store;
        let original = store.room_originals(&[id]).await?.remove(id);
        let original = original.unwrap_or_else(|| id.to_owned());
        let copies = store.room_copies(&[&original]).await?;
        let first = store.room_message(&original).await?;
        let all = first.into_iter().chain(copies.into_values().flatten());
        Ok(all
            .filter(|message| message.id != id)
            .filter_map(|message| Some(format!("Bot {}", message.target?.name)))
            .collect())
    }

    /// Work of the lead is never a command, however it begins.
    fn meaning_in(&mut self, message: &RoomMessage, chat: &str, work: bool) -> Meaning {
        match work {
            true => Meaning::Words,
            false => self.meaning_of(message, chat),
        }
    }

    async fn watch_room_bot(&mut self, message: &RoomMessage) -> Result<()> {
        let chats = self.runtime_store.room_chats().await?;
        let chat = chats
            .iter()
            .find(|chat| message.chat_id.as_ref() == Some(&chat.chat_id));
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
                        RoomDeliveryEvent::TurnBroke
                            .change()
                            .problem(Some("The Agent stopped before it finished.")),
                    )
                    .await;
            }
            return Ok(());
        }
        let waits = live.as_ref().is_some_and(waits_for_user);
        let withdrawn = chat.is_some_and(|chat| {
            self.management_agent
                .is_withdrawn(&chat.chat_id, &message.id)
        });
        let why = match (withdrawn, waits) {
            (true, _) => WITHDRAWN,
            (_, true) => NEEDS_YOU,
            _ => "",
        };
        self.explain_room_message(message, why).await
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

    /// The message of the group chat because of which a Bot acts right now, for
    /// what it does with `assignment` or with a new worker. None when nothing
    /// says so for certain.
    pub(super) async fn message_behind(
        &self,
        chat: &str,
        assignment: Option<&str>,
    ) -> Result<Option<String>> {
        let Some(read) = self.management_agent.reads(chat) else {
            return Ok(None);
        };
        if let Some(message) = read["message"].as_str() {
            return Ok(Some(message.to_owned()));
        }
        if read["origin"] != "wake" {
            return Ok(None);
        }
        let text = read["text"].as_str().unwrap_or_default();
        let named: Vec<&str> = text
            .lines()
            .filter_map(|line| line.strip_prefix(ABOUT))
            .collect();
        let about = match (assignment, named.as_slice()) {
            (Some(id), named) if named.contains(&id) => id,
            (None, [only]) => only,
            _ => return Ok(None),
        };
        self.runtime_store.last_room_event(about).await
    }

    pub(super) async fn tell_room_worker(
        &mut self,
        message: &RoomMessage,
        assignment: &str,
    ) -> Result<()> {
        use super::background_agent_opening::is_temporary_bring_back_error;
        let store = self.runtime_store.clone();
        // Its work is on another computer, which gets it from the courier.
        if store.is_remote_message(&message.id).await? {
            return Ok(());
        }
        let Some(item) = store.bot_assignment(assignment).await? else {
            return self
                .settle_room_message(
                    message,
                    RoomDeliveryEvent::Unreachable
                        .change()
                        .problem(Some("The worker is no longer there.")),
                )
                .await;
        };
        // The work moved on, and the next look sends it there.
        if store
            .retarget_handed_over_message(&message.id, assignment)
            .await?
        {
            self.notice_room(message.project_id.as_deref());
            return Ok(());
        }
        // Before its Terminal is opened again.
        if !self.peer_message_may_go(message).await? {
            return Ok(());
        }
        let session = item.session_id.clone().unwrap_or_default();
        let item = match self.bring_back_worker(item.clone()).await {
            Ok(item) => item,
            Err(_) if self.agent_presence.asks_the_user(&session) => {
                return self.explain_room_message(message, ASKING_WORKER).await;
            }
            Err(error) if is_temporary_bring_back_error(&error) => {
                return self.explain_room_message(message, &error.to_string()).await;
            }
            Err(error) => {
                let error = error.to_string();
                return self
                    .fail_room_worker_message(
                        message,
                        &item,
                        RoomDeliveryEvent::Unreachable,
                        &error,
                    )
                    .await;
            }
        };
        let (Some(tab), Some(session)) = (&item.tab_id, &item.session_id) else {
            return Ok(());
        };
        if !self.is_ready_again(session) {
            if self.agent_presence.get(session).is_none() {
                if let Some(live) = self.sessions.get(session) {
                    match live.first_message_provider() {
                        Ok(_) => {}
                        Err(why)
                            if super::first_agent_message::is_screen_blocker(why)
                                || live.agent_identity.first_message_sent =>
                        {
                            return self.explain_room_message(message, why).await;
                        }
                        Err(_) => {
                            return self.explain_room_message(message, OPENING_WORKER).await;
                        }
                    }
                } else {
                    return self.explain_room_message(message, OPENING_WORKER).await;
                }
            } else {
                return self.explain_room_message(message, OPENING_WORKER).await;
            }
        }
        let workspace = match self.management_workspace_target(&item.workspace_id).await {
            Ok(workspace) => workspace,
            Err(error) => {
                let error = error.to_string();
                return self
                    .fail_room_worker_message(
                        message,
                        &item,
                        RoomDeliveryEvent::Unreachable,
                        &error,
                    )
                    .await;
            }
        };
        let free = self
            .mutation_queue
            .permits_workspace_execution(&store, &item.workspace_id, None)
            .await;
        if !free {
            return self.explain_room_message(message, CHANGING_WORKTREE).await;
        }
        if self.may_be_a_plain_shell(session) {
            let live = self.sessions.get(session);
            let why = live
                .filter(|live| live.unreported_agent().is_some())
                .and_then(|live| live.first_message_provider().err())
                .filter(|why| {
                    super::first_agent_message::is_screen_blocker(why)
                        || live.is_some_and(|live| live.agent_identity.first_message_sent)
                })
                .unwrap_or(UNHEARD_WORKER);
            return self.explain_room_message(message, why).await;
        }
        if let Some(why) = self.quota_block_reason(session, &item).await {
            return self.explain_room_message(message, why).await;
        }
        // Before new work, a conversation that is too long may be replaced.
        if Box::pin(self.renew_before(message, &item)).await? {
            self.notice_room(message.project_id.as_deref());
            return Ok(());
        }
        let is_resume = self.is_claimed_quota_resume(&item.id, &message.id).await;
        let (has_presence, is_interrupted, is_self_stopped, interrupted_send_used) =
            match self.agent_presence.get(session) {
                Some(seen) => (
                    true,
                    seen.interrupted == Some(true),
                    self.agent_presence.is_self_stopped(session),
                    self.agent_presence.interrupted_send_used(session),
                ),
                None => (false, false, false, false),
            };
        if is_interrupted && !is_resume {
            if interrupted_send_used {
                return self.explain_room_message(message, INTERRUPTED_WORKER).await;
            }
            if is_self_stopped {
                if let Some(why) = self.self_stopped_wait_reason(session) {
                    return self.explain_room_message(message, why).await;
                }
                if store
                    .change_room_delivery(
                        &message.id,
                        RoomDeliveryEvent::Taken.change().problem(None),
                    )
                    .await?
                {
                    self.type_to_room_worker(message, &item).await?;
                    self.notice_room(message.project_id.as_deref());
                }
                return Ok(());
            }
            if matches!(
                item.state,
                BotAssignmentState::Running
                    | BotAssignmentState::Reported
                    | BotAssignmentState::Accepted
            ) {
                if let Some(why) =
                    self.interrupted_empty_composer_wait_reason(session, false, INTERRUPTED_WORKER)
                {
                    return self.explain_room_message(message, why).await;
                }
                if store
                    .change_room_delivery(
                        &message.id,
                        RoomDeliveryEvent::Taken.change().problem(None),
                    )
                    .await?
                {
                    self.type_to_room_worker(message, &item).await?;
                    self.notice_room(message.project_id.as_deref());
                }
                return Ok(());
            }
        }
        // Not every Agent reports that it was stopped. Only bypass the idle
        // gate once an Agent has reported (or this is a claimed quota resume
        // with a clean screen) and is not waiting on the user, a phone draft,
        // or another write.
        if item.state == BotAssignmentState::Stopped
            && (has_presence || (is_resume && self.session_screen_safe_to_resume(session)))
            && !self.agent_presence.asks_the_user(session)
            && !self.phone_is_writing(session)
            && !self.is_being_typed_into(session)
        {
            if self.session_has_quota_menu(session) {
                return self
                    .explain_room_message(message, super::bot_quota_recovery::QUOTA_MENU_WORKER)
                    .await;
            }
            let since = (Utc::now() - item.updated_at).to_std().unwrap_or_default();
            if !is_resume && since < AFTER_INTERRUPT {
                return self.explain_room_message(message, INTERRUPTED_WORKER).await;
            }
            if !is_resume {
                if let Some(why) = self.stopped_worker_screen_wait_reason(session) {
                    return self.explain_room_message(message, why).await;
                }
            }
            if store
                .change_room_delivery(&message.id, RoomDeliveryEvent::Taken.change().problem(None))
                .await?
            {
                self.type_to_room_worker(message, &item).await?;
                self.notice_room(message.project_id.as_deref());
            }
            return Ok(());
        }
        // The Agent decides itself when it reads a message that comes while it
        // works. One that asks something must not get it as the answer.
        let files = self.files_of(&message.id).await?;
        let Ok(target) = self.capture_management_agent_input(workspace, tab, session) else {
            let why = self.why_worker_waits(session);
            return self.explain_room_message(message, why).await;
        };
        if !store
            .change_room_delivery(&message.id, RoomDeliveryEvent::Taken.change().problem(None))
            .await?
        {
            return Ok(());
        }
        let handover = self.handover_before(message, tab).await;
        let sent = self.queue_management_agent_message(
            ROOM_GENERATION,
            &message.id,
            &target,
            &(handover + &with_files(&message.text, &files)),
        );
        if let Outcome::Failed(refused) = &sent {
            let why = refused["message"].as_str().unwrap_or(BUSY_WORKER);
            return self
                .settle_room_message(
                    message,
                    RoomDeliveryEvent::NotSent
                        .change()
                        .problem(Some(why).filter(|why| !why.is_empty())),
                )
                .await;
        }
        self.notice_room(message.project_id.as_deref());
        Ok(())
    }

    /// In the order in which `capture_management_agent_input` refuses.
    pub(super) fn why_worker_waits(&self, session: &str) -> &'static str {
        let presence = self.agent_presence.get(session);
        let moving = self.sessions.get(session).is_some_and(|live| {
            !live.moved_workspace_fence.is_empty() || live.portable_prepare.is_some()
        });
        if presence.is_none() {
            let live = self.sessions.get(session);
            let err = live
                .filter(|live| live.unreported_agent().is_some())
                .and_then(|live| live.first_message_provider().err());
            match err {
                Some(why)
                    if super::first_agent_message::is_screen_blocker(why)
                        || !self.may_be_a_plain_shell(session)
                        || live.is_some_and(|live| live.agent_identity.first_message_sent) =>
                {
                    why
                }
                _ => UNHEARD_WORKER,
            }
        } else if moving {
            MOVING_WORKER
        } else if self.phone_is_writing(session) {
            PHONE_WRITES
        } else if self.agent_presence.asks_the_user(session) {
            ASKING_WORKER
        } else if self.session_has_quota_menu(session) {
            super::bot_quota_recovery::QUOTA_MENU_WORKER
        } else if self.is_being_typed_into(session) {
            TYPING_WORKER
        } else if presence.is_some_and(|seen| seen.interrupted == Some(true)) {
            if self.agent_presence.interrupted_send_used(session) {
                INTERRUPTED_WORKER
            } else if self.agent_presence.is_self_stopped(session) {
                self.self_stopped_wait_reason(session)
                    .unwrap_or(SELF_STOPPED_UNVERIFIED)
            } else {
                self.interrupted_empty_composer_wait_reason(session, false, INTERRUPTED_WORKER)
                    .unwrap_or(INTERRUPTED_WORKER)
            }
        } else {
            BUSY_WORKER
        }
    }

    /// Returns `None` only when a self-stopped Agent shows a verified empty
    /// composer with no blocking menu, draft, or pending write.
    pub(super) fn self_stopped_wait_reason(&self, session: &str) -> Option<&'static str> {
        self.interrupted_empty_composer_wait_reason(session, true, SELF_STOPPED_UNVERIFIED)
    }

    fn interrupted_empty_composer_wait_reason(
        &self,
        session: &str,
        allow_osc_error: bool,
        unverified_reason: &'static str,
    ) -> Option<&'static str> {
        let Some(presence) = self.agent_presence.get(session) else {
            return Some(UNHEARD_WORKER);
        };
        let moving = self.sessions.get(session).is_some_and(|live| {
            !live.moved_workspace_fence.is_empty() || live.portable_prepare.is_some()
        });
        if moving {
            return Some(MOVING_WORKER);
        }
        if self.phone_is_writing(session) {
            return Some(PHONE_WRITES);
        }
        if self.agent_presence.asks_the_user(session) {
            return Some(ASKING_WORKER);
        }
        if self.session_has_quota_menu(session) {
            return Some(super::bot_quota_recovery::QUOTA_MENU_WORKER);
        }
        if self.is_being_typed_into(session) {
            return Some(TYPING_WORKER);
        }
        if presence.state
            != crate::terminal_host::orchestration::agent_presence::AgentPresenceState::Done
        {
            return Some(BUSY_WORKER);
        }
        if presence
            .conversation_id
            .as_deref()
            .is_none_or(|id| id.trim().is_empty())
        {
            return Some(unverified_reason);
        }
        let Some(live) = self.sessions.get(session) else {
            return Some(unverified_reason);
        };
        let Ok(raw) = live.recent_screen_tail(None) else {
            return Some(unverified_reason);
        };
        let agent = alera_core::agent_descriptor::canonical_agent_id(&presence.agent_type)
            .unwrap_or(&presence.agent_type);
        let check = if allow_osc_error {
            super::first_agent_message::check_idle_prompt_after_agent_error(
                agent,
                &raw,
                live.current_dims,
            )
        } else {
            super::first_agent_message::check_idle_prompt(agent, &raw, live.current_dims)
        };
        match check {
            Ok(()) => None,
            Err(why) if super::first_agent_message::is_screen_blocker(why) => Some(why),
            Err(_) => Some(unverified_reason),
        }
    }

    /// Guards the legacy `Stopped` bypass against menus and confirmed drafts
    /// while leaving unrecognizable screens allowed to send.
    fn stopped_worker_screen_wait_reason(&self, session: &str) -> Option<&'static str> {
        let live = self.sessions.get(session)?;
        let Ok(raw) = live.recent_screen_tail(None) else {
            return None;
        };
        let agent = self
            .agent_presence
            .get(session)
            .map(|seen| {
                alera_core::agent_descriptor::canonical_agent_id(&seen.agent_type)
                    .unwrap_or(&seen.agent_type)
            })
            .unwrap_or("");
        match super::first_agent_message::check_stopped_worker_screen(
            agent,
            &raw,
            live.current_dims,
        ) {
            Ok(()) => None,
            Err(why) if super::first_agent_message::is_screen_blocker(why) => Some(why),
            Err(_) => Some(INTERRUPTED_WORKER),
        }
    }

    /// The Terminal took the message, or refused it before it was typed.
    pub(super) async fn finish_room_worker_message(&mut self, id: &str, error: Option<String>) {
        let result: Result<()> = async {
            if let Some(session) = id.strip_prefix(CHECK) {
                return self.finish_worker_check(session, error.as_deref()).await;
            }
            if let Some(id) = id.strip_prefix(RECALL) {
                return self.finish_worker_recall(id, error.as_deref()).await;
            }
            if let Some(id) = id.strip_prefix(super::agent_model_switch::MODEL_SWITCH) {
                self.finish_model_switch_write(id, error.as_deref()).await;
                return Ok(());
            }
            if let Some(session_id) =
                id.strip_prefix(super::terminal_model_menu::TERMINAL_MODEL_MENU)
            {
                self.finish_terminal_model_menu_write(session_id, error.as_deref())
                    .await;
                return Ok(());
            }
            let Some(message) = self.runtime_store.room_message(id).await? else {
                return Ok(());
            };
            let change = match &error {
                None => RoomDeliveryEvent::Written.change().problem(None),
                // Nothing was typed, so it can be tried again.
                Some(error) if error.contains(NOT_TYPED) => {
                    RoomDeliveryEvent::NotSent.change().problem(None)
                }
                // The write may have stopped in the middle.
                Some(error) => RoomDeliveryEvent::SendUnknown
                    .change()
                    .problem(Some(error.as_str()).filter(|error| !error.is_empty())),
            };
            self.settle_room_message(&message, change).await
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
        change: RoomDeliveryChange<'_>,
    ) -> Result<()> {
        if self
            .runtime_store
            .change_room_delivery(&message.id, change)
            .await?
        {
            self.notice_room(message.project_id.as_deref());
        }
        Ok(())
    }

    async fn fail_room_worker_message(
        &self,
        message: &RoomMessage,
        item: &BotAssignment,
        event: RoomDeliveryEvent,
        problem: &str,
    ) -> Result<()> {
        if self
            .runtime_store
            .settle_unsent_assignment_message(&message.id, event, problem, Utc::now())
            .await?
        {
            self.notice_room(message.project_id.as_deref());
            self.notice_bot_work(&item.bot_id);
        }
        Ok(())
    }

    /// Says why a message waits, once.
    pub(super) async fn explain_room_message(
        &self,
        message: &RoomMessage,
        problem: &str,
    ) -> Result<()> {
        let Some(state) = message.delivery else {
            return Ok(());
        };
        if message.problem.as_deref() == Some(super::lead_rotation::CONTINUATION)
            || message.problem.as_deref().unwrap_or_default() == problem
        {
            return Ok(());
        }
        let change = RoomDeliveryEvent::Explained.change().seen(state);
        let change = change.problem(Some(problem).filter(|problem| !problem.is_empty()));
        self.settle_room_message(message, change).await
    }
}

#[cfg(test)]
#[path = "room_delivery_accepted_tests.rs"]
mod room_delivery_accepted_tests;
