//! The check itself. The lead looks after its Agents, and a worker only says
//! the agreed word. That turn of a worker is no news to anybody, so the Host
//! holds back what its Agent reports until it is clear that it was only that.
use super::bot_chat_delivery::waits_for_user;
use super::bot_wake_queue::today;
use super::keep_warm::{Conversation, Quiet, Role};
use super::room_delivery::ROOM_GENERATION;
use super::ServerActor;
use crate::agent_status::{normalize_hook_event, AgentHookEvent};
use crate::management_actions::Outcome;
use crate::terminal_host::orchestration::agent_presence::AgentPresenceState;
use crate::terminal_host::session::NOT_TYPED;
use alera_core::runtime::{BotAssignment, BotAssignmentState, RoomDelivery, RoomTargetKind};
use anyhow::Result;
use chrono::{DateTime, Utc};

/// Before the Terminal, in the receipt of a write.
pub(super) const CHECK: &str = "check:";
/// How such a message begins, for the Host to know it again.
pub(super) const CHECK_TITLE: &str = "[Alera] Automatic check";
const ALL_WELL: &str = "ALERA_OK";

fn for_the_lead() -> String {
    format!("{CHECK_TITLE}\nNobody wrote this, and the user does not see it. Look with your Alera tools at the Agents you gave work to. If one is stuck, failed or waits for the user, say so in one or two sentences. Do not start, change or accept anything. If the user has nothing to do or to know, answer only with: {ALL_WELL}")
}

fn for_a_worker() -> String {
    format!("{CHECK_TITLE}\nThis only keeps your conversation ready while your work waits for a decision. Use no tools and change nothing. Answer only with: {ALL_WELL}")
}

pub(super) fn is_all_well(text: &str) -> bool {
    text.trim_matches(|c: char| !c.is_alphanumeric())
        .eq_ignore_ascii_case(ALL_WELL)
}

/// The same while it is still being written.
pub(super) fn begins_all_well(text: &str) -> bool {
    let text = text.trim();
    !text.is_empty() && ALL_WELL.starts_with(text)
}

enum Heard {
    /// Nobody else needs to hear of it.
    Quiet,
    /// With what was held back before it.
    Ordinary(Option<Box<AgentHookEvent>>),
}

impl ServerActor {
    /// Returns whether it was asked. Otherwise it is tried again while the
    /// cache is still there.
    pub(super) async fn ask_to_check(
        &mut self,
        one: &Conversation,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let asked = match &one.role {
            Role::Lead { bot } => self.ask_the_lead(bot, &one.key, now).await?,
            Role::Worker(item) => self.ask_a_worker(item, &one.key).await?,
            Role::Shown => false,
        };
        if asked {
            self.rooms.warm.ask(&one.key, now);
        }
        Ok(asked)
    }

    async fn has_message_on_its_way(&self, kind: RoomTargetKind, id: &str) -> Result<bool> {
        let store = &self.runtime_store;
        let waits = |target: &Option<alera_core::runtime::RoomTarget>| {
            let mut target = target.iter();
            target.any(|target| target.kind == kind && target.id == id)
        };
        let open = store.open_room_messages().await?;
        let recalls = store.open_room_recalls().await?;
        Ok(open.iter().any(|message| {
            waits(&message.target) && message.delivery != Some(RoomDelivery::Delivered)
        }) || recalls.iter().any(|(message, _)| waits(&message.target)))
    }

    async fn ask_the_lead(&mut self, bot: &str, chat: &str, now: DateTime<Utc>) -> Result<bool> {
        let store = self.runtime_store.clone();
        let Some(live) = self.management_agent.named_status(chat) else {
            return Ok(false);
        };
        let Some(generation) = live["generation"].as_str() else {
            return Ok(false);
        };
        if live["phase"] != "ready"
            || waits_for_user(&live)
            || self.bot_schedules.uses(chat)
            || store.bot_dispatch_state(bot).await?.paused_reason.is_some()
            || self
                .has_message_on_its_way(RoomTargetKind::Bot, bot)
                .await?
        {
            return Ok(false);
        }
        let mut text = for_the_lead();
        let agent_changes = match self.prepare_lead_agent_changes(bot, chat).await {
            Ok(prepared) => prepared,
            Err(error) => {
                tracing::warn!("Agent changes were not added to the automatic check: {error}");
                None
            }
        };
        if let Some(prepared) = &agent_changes {
            super::agent_changes_note::append(&mut text, prepared);
        }
        let about = super::wake_summary::wake(vec![serde_json::json!({"kind":"autoCheck"})]);
        let sent = self.management_agent.prompt_wake(generation, text, about);
        if sent.is_err() {
            self.rooms.warm.fail(chat, now);
            return Ok(false);
        }
        if let Some(prepared) = agent_changes {
            if let Err(error) = self.commit_lead_agent_changes(prepared).await {
                tracing::warn!("Agent changes were sent but their snapshot was not saved: {error}");
            }
        }
        store.count_keep_warm_check(chat, today(now)).await?;
        self.notice_management_session(chat).await;
        self.notice_room(None);
        self.look_at_rooms();
        Ok(true)
    }

    async fn ask_a_worker(&mut self, item: &BotAssignment, session: &str) -> Result<bool> {
        let store = self.runtime_store.clone();
        let idle = self
            .agent_presence
            .get(session)
            .is_some_and(|seen| seen.state == AgentPresenceState::Done);
        let Some(tab) = &item.tab_id else {
            return Ok(false);
        };
        if item.state != BotAssignmentState::Reported
            || !idle
            || self.rooms.warm.drafts.contains(session)
            || !self.is_ready_again(session)
            || self
                .has_message_on_its_way(RoomTargetKind::Assignment, &item.id)
                .await?
            || !self
                .mutation_queue
                .permits_workspace_execution(&store, &item.workspace_id, None)
                .await
        {
            return Ok(false);
        }
        let Ok(workspace) = self.management_workspace_target(&item.workspace_id).await else {
            return Ok(false);
        };
        let Ok(target) = self.capture_management_agent_input(workspace, tab, session) else {
            return Ok(false);
        };
        let id = format!("{CHECK}{session}");
        let sent =
            self.queue_management_agent_message(ROOM_GENERATION, &id, &target, &for_a_worker());
        if !matches!(sent, Outcome::Queued(_)) {
            return Ok(false);
        }
        let quiet = &mut self.rooms.warm.quiet;
        quiet.insert(session.to_owned(), Quiet::default());
        Ok(true)
    }

    /// The Terminal took the text, or did not.
    pub(super) async fn finish_worker_check(
        &mut self,
        session: &str,
        error: Option<&str>,
    ) -> Result<()> {
        let Some(error) = error else {
            let day = today(Utc::now());
            return self.runtime_store.count_keep_warm_check(session, day).await;
        };
        self.agent_presence.forget_mobile_steer(session);
        if error.contains(NOT_TYPED) {
            self.rooms.warm.asked.remove(session);
            self.rooms.warm.quiet.remove(session);
        } else {
            // A part of it may stand there, and must not be sent by the next.
            self.rooms.warm.drafts.insert(session.to_owned());
            self.rooms.warm.fail(session, Utc::now());
        }
        Ok(())
    }

    pub(in crate::terminal_host) async fn handle_agent_hook_event(
        &mut self,
        event: AgentHookEvent,
    ) {
        let Heard::Ordinary(began) = self.hear_check(&event).await else {
            return;
        };
        if let Some(began) = began {
            self.follow_agent_hook_event(*began).await;
        }
        self.follow_agent_hook_event(event).await;
    }

    async fn hear_check(&mut self, event: &AgentHookEvent) -> Heard {
        let session = event.terminal_session_id.as_str();
        let known = self.sessions.get(session);
        if !known.is_some_and(|known| known.tab_id == event.tab_id) {
            return Heard::Ordinary(None);
        }
        let Some(status) = normalize_hook_event(event, None) else {
            return Heard::Ordinary(None);
        };
        let now = Utc::now();
        let working = status.state == AgentPresenceState::Working;
        // Also one of an earlier Host, or one that waited behind another turn.
        if working && status.prompt.trim_start().starts_with(CHECK_TITLE) {
            let quiet = self.rooms.warm.quiet.entry(session.to_owned());
            quiet.or_default().began = Some(Box::new(event.clone()));
            return Heard::Quiet;
        }
        let Some(quiet) = self.rooms.warm.quiet.get(session) else {
            return Heard::Ordinary(None);
        };
        // The user wrote at the same moment, so it is their turn.
        if working && !status.prompt.trim().is_empty() && status.tool_name.is_none() {
            if quiet.began.is_some() {
                self.rooms.warm.quiet.remove(session);
                self.rooms.warm.asked.remove(session);
            }
            return Heard::Ordinary(None);
        }
        if status.state == AgentPresenceState::Done && status.interrupted != Some(true) {
            let words = match status.last_assistant_message {
                Some(words) => Some(words),
                None => {
                    super::agent_context_transcript::completed_hook_report(
                        &self.runtime_store,
                        event,
                        None,
                    )
                    .await
                }
            };
            if words.is_some_and(|words| is_all_well(&words)) {
                self.rooms.warm.quiet.remove(session);
                self.agent_presence.forget_mobile_steer(session);
                self.rooms.warm.finish(session, now);
                let _ = self.inbox.send(super::ServerCommand::BotWakeTick);
                return Heard::Quiet;
            }
        }
        // It does something else, so this is a turn like any other.
        self.agent_presence.forget_mobile_steer(session);
        self.rooms.warm.asked.remove(session);
        let quiet = self.rooms.warm.quiet.remove(session);
        Heard::Ordinary(quiet.and_then(|quiet| quiet.began))
    }
}
