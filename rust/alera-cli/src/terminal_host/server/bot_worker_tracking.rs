//! Follows the workers of Bots through the status their Agents already report.
//! A failure here is only logged: it must never affect Agent status, titles or
//! notifications.
use super::quota_screen::report_is_quota_stop;
use super::{ServerActor, ServerCommand};
use crate::agent_status::AgentHookEvent;
use crate::terminal_host::orchestration::agent_presence::AgentPresenceState;
use alera_core::runtime::{
    BotAssignment, BotAssignmentEvent, BotAssignmentState, ContinuedTurn, HeldTurn, RoomQuestion,
    Unanswered,
};
use anyhow::Result;
use chrono::{DateTime, Utc};
use std::time::Duration;

/// Many approvals are answered within seconds, and each notice costs a turn.
pub(super) const ASK_AFTER: Duration = Duration::from_secs(60);
/// Claude Code tells itself in a prompt when background work is done. What it
/// does then is new work only when it takes longer than a closing remark.
const REMARK: chrono::Duration = chrono::Duration::minutes(2);

fn is_background_notice(prompt: &str) -> bool {
    prompt.trim_start().starts_with("<task-notification>")
}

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
    /// What this status itself says the Agent was asked.
    pub prompt: Option<&'a str>,
    /// Whether its Terminal was idle, or not heard of, before it works now.
    pub began: bool,
    /// The question with choices its Terminal shows.
    pub questions: Option<Vec<RoomQuestion>>,
    /// The ID and the kind of what still runs at the end of the turn.
    pub background: Vec<(String, String)>,
    /// The IDs of messages the end of this turn does not answer for certain.
    pub waiting: Vec<String>,
    /// The IDs of messages to accepted work that were read before this turn.
    pub read_before: Vec<String>,
    /// The turn ended with an error of the provider. The user did not end it.
    pub failed: bool,
    /// Said by a subagent, while its Agent may be idle.
    pub beside: bool,
}

impl ServerActor {
    pub(super) async fn track_bot_worker(&mut self, status: WorkerStatus<'_>, now: DateTime<Utc>) {
        // Comes back once the transcripts are read.
        let Some(status) = self.park_until_linked(status, now).await else {
            return;
        };
        let begins = status.state == AgentPresenceState::Working && !status.was_busy;
        // So that an end nobody records is still looked at.
        if status.state == AgentPresenceState::Done && self.bot_wakes.enabled {
            self.ask_for_bot_wake_tick();
        }
        let session = status.session;
        let typed = self.rooms.typed.of_status(&status);
        let typed = match self.only_typed(session, typed).await {
            Ok(typed) => typed,
            Err(error) => {
                tracing::warn!("the words typed in a Terminal were not compared: {error}");
                None
            }
        };
        if let Err(error) = self.follow_bot_worker(status, now).await {
            tracing::warn!("the status of a worker was not recorded: {error}");
        }
        // Afterwards, so words after accepted work go to the work they began.
        if let Some(typed) = typed {
            if let Err(error) = self.record_terminal_input(session, typed, now).await {
                tracing::warn!("what the user did in a Terminal was not recorded: {error}");
            }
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

    /// The messages to the worker in this Terminal that the turn which ends
    /// here did not answer for certain.
    pub(super) async fn unanswered_messages(&self, event: &AgentHookEvent) -> Vec<String> {
        let store = &self.runtime_store;
        let sent = async {
            match self.bot_worker(&event.terminal_session_id).await? {
                Some(item) => store.delivered_assignment_messages(&item.id).await,
                None => Ok(Vec::new()),
            }
        };
        match sent.await {
            // Most turns end without a message, and then no file is read.
            Ok(sent) if sent.is_empty() => Vec::new(),
            Ok(sent) => super::agent_context_transcript::unanswered(store, event, &sent).await,
            Err(error) => {
                tracing::warn!("the messages to a worker were not looked for: {error}");
                Vec::new()
            }
        }
    }

    /// The messages to accepted work in this Terminal that its Agent read before
    /// the turn which goes on now.
    pub(super) async fn messages_read_before(&self, event: &AgentHookEvent) -> Vec<String> {
        let store = &self.runtime_store;
        let found = async {
            let item = self.bot_worker(&event.terminal_session_id).await?;
            let Some(item) = item.filter(|item| item.state == BotAssignmentState::Accepted) else {
                return Ok(Vec::new());
            };
            let sent = store.delivered_assignment_messages(&item.id).await?;
            let end = store.last_turn_end(&event.tab_id).await?;
            let Some(end) = end.filter(|_| !sent.is_empty()) else {
                return Ok(Vec::new());
            };
            anyhow::Ok(super::agent_context_transcript::read_before(store, event, &sent, end).await)
        };
        found.await.unwrap_or_else(|error| {
            tracing::warn!("the messages to accepted work were not looked for: {error}");
            Vec::new()
        })
    }

    /// Words nobody sent through Alera were typed by the user of this computer.
    async fn look_for_terminal_takeover(&self, assignment: &str, prompt: &str) -> Result<()> {
        let prompt = prompt.trim();
        // A command changes the Agent, not its work.
        if prompt.is_empty() || prompt.starts_with('/') || is_background_notice(prompt) {
            return Ok(());
        }
        let store = &self.runtime_store;
        if store.peer_control(assignment).await?.is_none()
            || store.was_told_through_alera(assignment, prompt).await?
        {
            return Ok(());
        }
        self.note_peer_takeover(assignment).await;
        Ok(())
    }

    async fn follow_bot_worker(&self, status: WorkerStatus<'_>, now: DateTime<Utc>) -> Result<()> {
        let Some(item) = self.bot_worker(status.session).await? else {
            return Ok(());
        };
        let store = &self.runtime_store;
        match (&item.conversation_id, status.conversation) {
            // Another conversation in the same Terminal is not this work. One
            // that the work goes on in was followed before this.
            (Some(known), Some(other)) if known != other => return Ok(()),
            (None, Some(new)) => store.bind_bot_assignment(&item.id, new).await?,
            _ => {}
        }
        // Handed over work is ended. Its reopened conversation is no longer
        // that work, but the lead has to hear that two may be at it.
        if store.quota_handover_of(&item.id).await?.is_some() {
            if status.state != AgentPresenceState::Done || status.report.is_some() {
                store.note_handed_over_resumed(&item, now).await?;
                self.notice_bot_work(&item.bot_id);
            }
            return Ok(());
        }
        use BotAssignmentState as State;
        if item.state == State::Accepted {
            return self.follow_accepted_work(&item, &status, now).await;
        }
        let under_way = matches!(item.state, State::Running | State::NeedsInput);
        if status.began && !status.beside && item.state != State::Preparing {
            if let Some(prompt) = status.prompt {
                self.look_for_terminal_takeover(&item.id, prompt).await?;
            }
        }
        // Work beside the followed Agent can update its activity, but it is not
        // the beginning or end of the parent conversation's turn.
        if status.beside && !under_way {
            return Ok(());
        }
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
        if status.state == AgentPresenceState::Working && !status.beside {
            if let Some(pause) = store.bot_quota_pause(&item.id).await? {
                // Keep a recently claimed auto-resume record so consecutiveAutoResumes
                // survives if the worker immediately hits quota again.
                let prompt = status.prompt.as_deref().map(str::trim).unwrap_or("");
                let is_resume_start = pause.resumed_at.is_some_and(|at| {
                    now - at <= chrono::Duration::seconds(60)
                        && (prompt.is_empty()
                            || prompt.starts_with(super::bot_quota_recovery::RESUME_PROMPT))
                });
                if !is_resume_start {
                    store.clear_bot_quota_pause(&item.id).await?;
                }
                store.set_bot_assignment_last_error(&item.id, None).await?;
            }
        }
        if status.state == AgentPresenceState::Done && under_way && status.failed {
            store
                .note_failed_turn(&item.id, status.report.as_deref())
                .await?;
        }
        if status.state == AgentPresenceState::Done && under_way {
            let menu_open = self.session_has_quota_menu(status.session);
            let clean = !status.interrupted && !status.failed && !menu_open;
            let report = status
                .report
                .as_deref()
                .filter(|text| !text.trim().is_empty());
            // What the user interrupted is no quota stop. A clean end with a
            // report is one only when the report is that error itself. Some
            // Agents report nothing then, and only the screen tells.
            let may_pause = if clean {
                report.is_none_or(report_is_quota_stop)
            } else {
                status.failed || menu_open
            };
            let paused = may_pause
                && self
                    .detect_and_record_quota_pause(&item, report, now)
                    .await?;
            if paused {
                return Ok(());
            }
        }
        if status.state == AgentPresenceState::Done && under_way && !status.interrupted {
            // The same end can be told again.
            if item.background_until.is_some() && !status.was_busy && !status.background.is_empty()
            {
                return Ok(());
            }
            if (status.was_busy || status.report.is_some())
                && self.hold_worker(&item, &status, now).await?
            {
                return Ok(());
            }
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
            AgentPresenceState::Done if !under_way || status.beside => return Ok(()),
            AgentPresenceState::Done if status.interrupted => BotAssignmentEvent::Stopped,
            AgentPresenceState::Done if status.was_busy || status.report.is_some() => {
                BotAssignmentEvent::Reported {
                    report: status.report,
                }
            }
            AgentPresenceState::Done => return Ok(()),
        };
        let unanswered = Unanswered::Messages(&status.waiting);
        let (now_at, new) = store
            .advance_leaving_unanswered(&item.id, event, unanswered, now)
            .await?;
        self.notice_bot_work(&item.bot_id);
        match (item.state, now_at.state) {
            (_, State::Reported) if new => {
                // Real non-quota progress resets the consecutive auto-resume counter.
                let _ = store.clear_bot_quota_pause(&now_at.id).await;
                self.attach_assignment_report_pictures(&now_at.id).await;
                self.show_work_changes(&now_at).await;
            }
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

    /// What was accepted stays accepted. A further turn is work of its own,
    /// which is there from its beginning and told when it ends.
    async fn follow_accepted_work(
        &self,
        item: &BotAssignment,
        status: &WorkerStatus<'_>,
        now: DateTime<Utc>,
    ) -> Result<()> {
        if status.beside {
            return Ok(());
        }
        let seen = self.agent_presence.get(status.session);
        // Before the end of a turn it is still known what began it.
        let asked = match (status.prompt, seen) {
            (Some(prompt), _) => Some(prompt),
            (None, Some(seen)) if !status.began => Some(seen.prompt.as_str()),
            _ => None,
        };
        let remark = asked.is_some_and(is_background_notice)
            && (status.began || seen.is_some_and(|seen| now - seen.state_started_at < REMARK));
        let asked = asked.filter(|asked| !is_background_notice(asked));
        if status.state == AgentPresenceState::Working {
            // Subagent hooks and short background-work remarks do not start new work;
            // any other Working status on accepted work shows up right away.
            if status.beside {
                return Ok(());
            }
            if remark {
                if status.began {
                    self.remember_work_start(item).await;
                }
                return Ok(());
            }
            let next = self
                .runtime_store
                .continue_accepted_assignment(
                    &item.id,
                    asked,
                    ContinuedTurn::Begun(&status.read_before),
                    now,
                )
                .await?;
            if let Some(next) = next {
                self.remember_work_start(&next).await;
                self.notice_bot_work(&next.bot_id);
                self.notice_room(Some(&next.project_id));
            }
            return Ok(());
        }
        // An end that is told again was not busy before.
        let ended = status.state == AgentPresenceState::Done && !status.interrupted;
        if !ended || !status.was_busy {
            return Ok(());
        }
        let (tasks, until) = self
            .note_background_work(item, &status.background, now)
            .await?;
        let report = status.report.as_deref();
        if remark {
            let words = report.unwrap_or_default();
            self.runtime_store
                .post_accepted_words(&item.id, words, now)
                .await?;
            self.attach_assignment_report_pictures(&item.id).await;
            self.notice_room(Some(&item.project_id));
            return Ok(());
        }
        let turn = match until {
            Some(until) => ContinuedTurn::Held(
                report,
                HeldTurn {
                    tasks: &tasks,
                    until,
                    waiting: &status.waiting,
                },
            ),
            None => ContinuedTurn::Ended(report),
        };
        // Its beginning was not seen, for example because the Host started
        // in between.
        let next = self
            .runtime_store
            .continue_accepted_assignment(&item.id, asked, turn, now)
            .await?;
        if let Some(next) = next {
            if next.state == BotAssignmentState::Reported {
                self.attach_assignment_report_pictures(&next.id).await;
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

    /// Marks queued/sending messages to this Terminal's worker as undelivered
    /// and notifies its Bot. Skipped during Host shutdown so the queue survives
    /// restarts.
    pub(super) async fn fail_unsent_worker_messages(
        &self,
        session: &str,
        queued_reason: &str,
        sending_reason: &str,
    ) {
        if self.disposed {
            return;
        }
        let result: Result<()> = async {
            let Some(item) = self.bot_worker(session).await? else {
                return Ok(());
            };
            let count = self
                .runtime_store
                .fail_unsent_assignment_messages(
                    &item.id,
                    queued_reason,
                    sending_reason,
                    Utc::now(),
                )
                .await?;
            if count > 0 {
                self.notice_room(item.project());
                self.notice_bot_work(&item.bot_id);
            }
            Ok(())
        }
        .await;
        if let Err(error) = result {
            tracing::warn!("unsent messages for a closed worker were not recorded: {error}");
        }
    }

    /// Call while the Terminal is still known, before it is removed.
    pub(super) async fn lose_bot_worker(&self, session: &str, reason: &str) {
        self.fail_unsent_worker_messages(
            session,
            "Not sent: the Terminal closed before it could be delivered.",
            "The Terminal closed while it was sent.",
        )
        .await;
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
