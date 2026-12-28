//! Follows the workers of Bots through the status their Agents already report.
//! A failure here is only logged: it must never affect Agent status, titles or
//! notifications.
use super::{ServerActor, ServerCommand};
use crate::agent_status::AgentHookEvent;
use crate::terminal_host::orchestration::agent_presence::AgentPresenceState;
use alera_core::runtime::{BotAssignment, BotAssignmentEvent, BotAssignmentState, HeldTurn, RoomQuestion};
use anyhow::Result;
use chrono::{DateTime, Utc};
use std::time::Duration;

/// Many approvals are answered within seconds, and each notice costs a turn.
const ASK_AFTER: Duration = Duration::from_secs(60);

/// One status an Agent reported from its own Terminal.
pub(super) struct WorkerStatus<'a> {
    pub session: &'a str,
    pub conversation: Option<&'a str>,
    pub state: AgentPresenceState,
    pub interrupted: bool,
    /// Whether the Agent was busy before this status. Some Agents report that
    /// they are idle before they have received their task.
    pub was_busy: bool,
    pub report: Option<String>,
    /// The question with choices its Terminal shows.
    pub questions: Option<Vec<RoomQuestion>>,
    /// The ID and the kind of what still runs at the end of the turn.
    pub background: Vec<(String, String)>,
    /// Messages it got but has not read yet.
    pub waiting: Vec<String>,
    /// The turn ended with an error of the provider. The user did not end it.
    pub failed: bool,
    /// Said by a subagent, while its Agent may be idle.
    pub beside: bool,
}

impl ServerActor {
    pub(super) async fn track_bot_worker(&self, status: WorkerStatus<'_>, now: DateTime<Utc>) {
        let begins = status.state == AgentPresenceState::Working && !status.was_busy;
        let session = status.session;
        if let Err(error) = self.follow_bot_worker(status, now).await {
            tracing::warn!("the status of a worker was not recorded: {error}");
        }
        if begins {
            self.note_shared_changes(session).await;
            self.notice_shared_worktree(session, now).await;
        }
    }

    pub(super) async fn bot_worker(&self, session: &str) -> Result<Option<BotAssignment>> {
        let Some(instance) = self.sessions.get(session).map(|live| live.instance_id()) else {
            return Ok(None);
        };
        self.runtime_store
            .bot_assignment_of_session(session, instance)
            .await
    }

    async fn follow_bot_worker(&self, status: WorkerStatus<'_>, now: DateTime<Utc>) -> Result<()> {
        let Some(item) = self.bot_worker(status.session).await? else {
            return Ok(());
        };
        let store = &self.runtime_store;
        match (&item.conversation_id, status.conversation) {
            // Another conversation in the same Terminal is not this work.
            (Some(known), Some(other)) if known != other => return Ok(()),
            (None, Some(new)) => store.bind_bot_assignment(&item.id, new).await?,
            _ => {}
        }
        use BotAssignmentState as State;
        if item.state == State::Accepted {
            return self.follow_accepted_work(&item, &status, now).await;
        }
        let under_way = matches!(item.state, State::Running | State::NeedsInput);
        match (&status.questions, status.state) {
            (Some(items), AgentPresenceState::Waiting | AgentPresenceState::Blocked)
                if under_way =>
            {
                self.show_worker_question(&item, items, now).await?;
            }
            // Only a worker that waited can have asked something.
            (_, AgentPresenceState::Working | AgentPresenceState::Done)
                if item.waiting_since.is_some() || item.state == State::NeedsInput =>
            {
                self.hide_worker_question(&item, now).await?;
            }
            _ => {}
        }
        if status.state == AgentPresenceState::Working
            && item.background_until.is_some()
            && !status.beside
        {
            store.release_bot_report(&item.id).await?;
        }
        if status.state == AgentPresenceState::Done && under_way && !status.interrupted {
            // The same end can be told again.
            if item.background_until.is_some() && !status.was_busy && !status.background.is_empty() {
                return Ok(());
            }
            if (status.was_busy || status.report.is_some())
                && self.hold_worker(&item, &status, now).await?
            {
                return Ok(());
            }
        }
        if status.state == AgentPresenceState::Done && under_way && status.failed {
            store
                .note_failed_turn(&item.id, status.report.as_deref())
                .await?;
        }
        let event = match status.state {
            AgentPresenceState::Working if item.state == State::Running => {
                if item.waiting_since.is_some() {
                    store.set_bot_assignment_waiting(&item.id, None).await?;
                }
                return Ok(());
            }
            AgentPresenceState::Working => BotAssignmentEvent::Resumed,
            AgentPresenceState::Waiting | AgentPresenceState::Blocked => {
                if item.state == State::Running && item.waiting_since.is_none() {
                    self.expect_bot_worker(&item.id, now).await?;
                }
                return Ok(());
            }
            AgentPresenceState::Done if !under_way => return Ok(()),
            AgentPresenceState::Done if status.interrupted => BotAssignmentEvent::Stopped,
            AgentPresenceState::Done if status.was_busy || status.report.is_some() => {
                BotAssignmentEvent::Reported {
                    report: status.report,
                }
            }
            AgentPresenceState::Done => return Ok(()),
        };
        let (now_at, new) = store.advance_bot_assignment(&item.id, event, now).await?;
        self.notice_bot_work(&item.bot_id);
        match (item.state, now_at.state) {
            (_, State::Reported) if new => self.show_work_changes(&now_at).await,
            (State::Reported | State::Stopped, State::Running) => {
                self.remember_work_start(&now_at).await
            }
            _ => {}
        }
        Ok(())
    }

    /// Pi, OpenCode and others say their reply before the Hook that ends the
    /// turn, which then has none.
    pub(super) fn words_of_turn(
        &mut self,
        event: &AgentHookEvent,
        state: AgentPresenceState,
        was_busy: bool,
        fresh: Option<String>,
    ) -> Option<String> {
        let said = &mut self.rooms.said;
        let session = &event.terminal_session_id;
        if state == AgentPresenceState::Done {
            let earlier = said.remove(session).filter(|_| was_busy);
            return fresh.or(earlier);
        }
        if !was_busy {
            said.remove(session);
        }
        if let Some(text) = &fresh {
            said.insert(session.clone(), text.clone());
        }
        fresh
    }

    /// What was accepted stays accepted. Only a further turn that really ended
    /// is news, and it is told as work of its own.
    async fn follow_accepted_work(
        &self,
        item: &BotAssignment,
        status: &WorkerStatus<'_>,
        now: DateTime<Utc>,
    ) -> Result<()> {
        if status.state == AgentPresenceState::Working && !status.was_busy {
            self.remember_work_start(item).await;
        }
        // An end that is told again was not busy before.
        let ended = status.state == AgentPresenceState::Done && !status.interrupted;
        if !ended || !status.was_busy {
            return Ok(());
        }
        // Claude Code tells itself in a prompt when background work is done.
        let asked = self
            .agent_presence
            .get(status.session)
            .filter(|seen| !seen.prompt.trim_start().starts_with("<task-notification>"));
        let (tasks, until) = self
            .note_background_work(item, &status.background, now)
            .await?;
        let held = until.map(|until| HeldTurn {
            tasks: &tasks,
            until,
            waiting: &status.waiting,
        });
        let next = self
            .runtime_store
            .continue_accepted_assignment(
                &item.id,
                asked.map(|seen| seen.prompt.as_str()),
                status.report.as_deref(),
                held,
                now,
            )
            .await?;
        if let Some(next) = next {
            if next.state == BotAssignmentState::Reported {
                self.show_work_changes(&next).await;
            }
            self.notice_bot_work(&next.bot_id);
            self.notice_room(Some(&next.project_id));
        }
        Ok(())
    }

    /// Counts the worker as waiting until its Agent says that it works. A new
    /// worker starts like this, because a question before the first turn, such
    /// as whether to trust the folder, reaches no Hook.
    pub(super) async fn expect_bot_worker(&self, id: &str, now: DateTime<Utc>) -> Result<()> {
        self.runtime_store
            .set_bot_assignment_waiting(id, Some(now))
            .await?;
        self.check_waiting_bot_worker(id.to_owned());
        Ok(())
    }

    pub(super) fn check_waiting_bot_worker(&self, id: String) {
        let inbox = self.inbox.clone();
        tokio::spawn(async move {
            tokio::time::sleep(ASK_AFTER).await;
            let _ = inbox.send(ServerCommand::BotWorkerStillWaiting(id));
        });
    }

    pub(super) async fn handle_bot_worker_still_waiting(&self, id: &str, now: DateTime<Utc>) {
        let result: Result<()> = async {
            let Some(item) = self.runtime_store.bot_assignment(id).await? else {
                return Ok(());
            };
            let waited = item
                .waiting_since
                .and_then(|since| (now - since).to_std().ok())
                .is_some_and(|waited| waited >= ASK_AFTER);
            // A worker that went on and asked again has a later timer.
            if item.state == BotAssignmentState::Running && waited {
                self.runtime_store
                    .advance_bot_assignment(id, BotAssignmentEvent::NeedsInput, now)
                    .await?;
                self.notice_bot_work(&item.bot_id);
            }
            Ok(())
        }
        .await;
        if let Err(error) = result {
            tracing::warn!("a waiting worker was not recorded: {error}");
        }
    }

    /// Call while the Terminal is still known, before it is removed.
    pub(super) async fn lose_bot_worker(&self, session: &str, reason: &str) {
        self.notice_room_agents();
        let result: Result<()> = async {
            let Some(item) = self.bot_worker(session).await? else {
                return Ok(());
            };
            if matches!(
                item.state,
                BotAssignmentState::Running | BotAssignmentState::NeedsInput
            ) {
                // A followed Agent belongs to the user, who may close it.
                let event = if item.is_followed() {
                    BotAssignmentEvent::Stopped
                } else {
                    BotAssignmentEvent::Lost {
                        error: format!("The Terminal closed before the Agent reported: {reason}"),
                    }
                };
                let (lost, new) = self
                    .runtime_store
                    .advance_bot_assignment(&item.id, event, Utc::now())
                    .await?;
                if new {
                    self.announce_work(&lost);
                }
                self.notice_bot_work(&item.bot_id);
            }
            self.hide_worker_question(&item, Utc::now()).await
        }
        .await;
        if let Err(error) = result {
            tracing::warn!("a closed worker was not recorded: {error}");
        }
    }
}
