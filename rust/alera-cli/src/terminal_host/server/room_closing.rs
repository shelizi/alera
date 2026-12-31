//! Closes an Agent together with its tab, and opens it again later. Only what
//! the user named is closed, and work that is under way only ends after the user
//! agreed to it. What is not committed stays in the worktree, so that is only
//! told afterwards.
use super::management_action_requests::action_error;
use super::room_requests::{check_text, stored};
use super::runtime_mutations::RuntimeMutationEffect;
use super::terminal_startup_commands::{
    configure_provider_resume, initial_command, initial_delivery_mechanism,
    initial_managed_agent_launch, provider_resume_id, replays_initial_prompt_on_restart,
    resume_bare_agent_command, terminal_session_id, user_agent_recovery_allowed,
    uses_exact_local_terminal_recovery,
};
use super::terminal_tab_transfer::has_transfer_recovery_evidence;
use super::{ServerActor, ServerCommand};
use crate::management_agent::ManagementSearchLease;
use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::orchestration::agent_presence::AgentPresenceState;
use crate::terminal_host::orchestration::agent_profile_launch_snapshot::AgentInitialDeliveryMechanismV1;
use alera_core::agent_descriptor::agent_descriptor;
use alera_core::git::uncommitted_count;
use alera_core::runtime::{
    BotAssignment, BotAssignmentEvent, BotAssignmentState, ClosingAgent, NewRoomMessage,
    RoomMessage, RoomOption, RoomQuestion, WorkspaceTabRecord,
};
use chrono::Utc;
use serde::Deserialize;
use serde_json::{json, Value};
use std::time::Duration;

const COUNT_DEADLINE: Duration = Duration::from_secs(10);
const MAX_NAME_CHARS: usize = 80;
pub(super) const OPEN_ELSEWHERE: &str = "This conversation is already open in another tab.";
pub(super) const CANNOT_REOPEN: &str = "This Agent cannot be opened again.";
pub(super) const WORKTREE_GONE: &str = "The worktree does not exist any more.";
pub(super) const STARTING: &str = "The Agent is still starting. Try again in a moment.";
const ENDED: &str = "This Agent has already ended, so nothing was closed.";
const BUSY_ELSEWHERE: &str =
    "This Agent has started other work since it was asked about, so it was not closed.";
const MOVED: &str = "This Terminal was moved from another worktree. Close its tab instead.";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Close {
    assignment_id: String,
    #[serde(default)]
    confirmed: bool,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Reopen {
    assignment_id: String,
}

/// Who waits while the open changes of a worktree are counted.
pub(crate) enum Closing {
    User {
        assignment: String,
    },
    Lead {
        generation: String,
        lease: ManagementSearchLease,
        agent: ClosingAgent,
    },
}

/// Whether the saved tab goes on in its own conversation. A launch that could
/// not would give the Agent its first task again.
pub(super) fn goes_on(tab: &WorkspaceTabRecord) -> bool {
    if !user_agent_recovery_allowed(tab) || has_transfer_recovery_evidence(tab) {
        return false;
    }
    if uses_exact_local_terminal_recovery(tab) {
        return true;
    }
    let typed_again = replays_initial_prompt_on_restart(tab).unwrap_or(true)
        && initial_delivery_mechanism(tab)
            .is_ok_and(|how| how == Some(AgentInitialDeliveryMechanismV1::TerminalAfterReady));
    let Some((agent, conversation)) = provider_resume_id(tab).filter(|_| !typed_again) else {
        return false;
    };
    match initial_managed_agent_launch(tab) {
        Ok(Some(mut launch)) => configure_provider_resume(&mut launch, agent, &conversation),
        Ok(None) => initial_command(tab).ok().flatten().is_some_and(|command| {
            resume_bare_agent_command(&command, agent, &conversation, "").is_some()
        }),
        Err(_) => false,
    }
}

/// The tab as it is opened again: with its conversation, without anything that
/// was still to be typed.
fn for_reopening(mut tab: WorkspaceTabRecord) -> WorkspaceTabRecord {
    let session = terminal_session_id(&tab);
    if let Some(payload) = tab.payload.as_object_mut() {
        payload.remove("pendingAgentPrompt");
        payload.remove("pendingOrchestration");
        payload.insert("spawnOnCreate".into(), json!(true));
        payload.insert("terminalSessionId".into(), json!(session));
    }
    tab
}

fn short(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let line: String = line.chars().filter(|c| !c.is_control()).collect();
    line.chars().take(MAX_NAME_CHARS).collect()
}

/// The apps translate these sentences, so they know each of them by heart, see
/// `management_close_question.dart` and `rooms_close_question.rs`.
fn question(
    name: &str,
    title: &str,
    working: bool,
    waiting: bool,
    changes: Option<usize>,
) -> RoomQuestion {
    let mut text = if title.is_empty() {
        format!("Close {name}?")
    } else {
        format!("Close {name} \"{title}\"?")
    };
    if waiting {
        text.push_str(" It waits for an answer in its Terminal.");
    } else if working {
        text.push_str(" It is still working.");
    }
    match changes {
        Some(0) => {}
        Some(1) => text.push_str(" Its worktree has 1 change that is not committed."),
        Some(n) => text.push_str(&format!(
            " Its worktree has {n} changes that are not committed."
        )),
        None => text.push_str(" Git could not tell whether its worktree has open changes."),
    }
    RoomQuestion {
        question: text,
        multiple: false,
        options: vec![
            RoomOption {
                label: "Close".into(),
                description: "Ends the Agent and closes its tab. Files and the conversation stay."
                    .into(),
            },
            RoomOption {
                label: "Keep".into(),
                description: "Nothing changes.".into(),
            },
        ],
    }
}

/// What the lead tells the user after it closed an Agent.
fn left_behind(changes: Option<usize>) -> String {
    match changes {
        Some(0) => String::new(),
        Some(1) => {
            " 1 file in its worktree is not committed and stays as it is. Tell the user.".into()
        }
        Some(n) => {
            format!(
                " {n} files in its worktree are not committed and stay as they are. Tell the user."
            )
        }
        None => " Git could not tell whether its worktree has uncommitted changes. Tell the user."
            .into(),
    }
}

impl ServerActor {
    fn is_there(&self, session: &str, instance: Option<u64>) -> bool {
        self.sessions
            .get(session)
            .is_some_and(|live| live.running() && Some(live.instance_id()) == instance)
    }

    pub(super) fn has_terminal(&self, item: &BotAssignment) -> bool {
        item.session_id
            .as_deref()
            .is_some_and(|session| self.is_there(session, item.session_instance))
    }

    pub(super) fn can_close(&self, item: &BotAssignment) -> bool {
        item.state != BotAssignmentState::Preparing
            && !item.is_of_a_bot()
            && (item.state == BotAssignmentState::Reported || self.has_terminal(item))
    }

    pub(super) fn can_reopen(&self, tab: Option<&WorkspaceTabRecord>) -> bool {
        tab.is_some_and(|tab| {
            goes_on(tab) && !self.sessions.contains_key(&terminal_session_id(tab))
        })
    }

    /// What the Agent works on, or None when it is idle. One that never said
    /// anything may be at work.
    fn working_on(&self, session: &str, state: Option<BotAssignmentState>) -> Option<String> {
        use BotAssignmentState as State;
        match self.agent_presence.get(session) {
            Some(seen) if seen.state == AgentPresenceState::Done => None,
            Some(seen) => Some(seen.prompt.clone()),
            None if matches!(
                state,
                Some(State::Reported | State::Stopped | State::Accepted)
            ) =>
            {
                None
            }
            None => Some(String::new()),
        }
    }

    /// The Agent of a Terminal that sent no report to this Host, as
    /// `alera.list_agents` shows it: its process is below the shell, or it was
    /// just launched there. A Host that takes over Terminals hears nothing
    /// from an idle Agent.
    fn silent_agent(&self, session: &str) -> Option<&'static str> {
        let live = self.sessions.get(session)?;
        live.unreported_agent()
            .or_else(|| Self::restored_unreported_agent(live))
    }

    /// Whether only the shell is left in a Terminal without work of a Bot.
    fn holds_no_agent(&self, session: &str) -> bool {
        self.agent_presence.get(session).is_none()
            && self.silent_agent(session).is_none()
            && self
                .sessions
                .get(session)
                .is_some_and(|live| live.agent_identity.detected.is_none())
    }

    async fn closable(&self, id: &str) -> HostResult<BotAssignment> {
        let item = self
            .runtime_store
            .bot_assignment(id)
            .await
            .map_err(stored)?
            .ok_or_else(|| HostError::state("Assignment not found"))?;
        if item.state == BotAssignmentState::Preparing {
            return Err(HostError::state(STARTING));
        }
        if !self.can_close(&item) {
            return Err(HostError::state(ENDED));
        }
        Ok(item)
    }

    /// Without `confirmed` the open changes are counted first, on another
    /// thread, and `finish_closing` answers.
    pub(super) async fn start_closing(
        &mut self,
        client_id: u64,
        request_id: i64,
        payload: &Value,
    ) -> HostResult<()> {
        self.require_desktop_app(client_id)?;
        let request: Close = super::room_requests::parse(payload)?;
        let item = self.closable(&request.assignment_id).await?;
        let closing = Closing::User {
            assignment: item.id.clone(),
        };
        // Nothing is ended when its Terminal is already gone.
        let workspace = self.has_terminal(&item).then_some(item.workspace_id);
        self.count_changes(client_id, request_id, workspace, closing)
            .await
    }

    /// The lead can only name an Agent. Whether it is closed at once or the
    /// user is asked is decided here.
    pub(super) async fn start_lead_closing(
        &mut self,
        client_id: u64,
        request_id: i64,
        generation: &str,
        lease: ManagementSearchLease,
        (workspace_id, tab_id, handle): (String, String, String),
    ) -> HostResult<()> {
        let agent = self
            .agent_to_close(generation, workspace_id, tab_id, handle)
            .await?;
        let workspace = Some(agent.workspace_id.clone());
        let closing = Closing::Lead {
            generation: generation.to_owned(),
            lease,
            agent,
        };
        self.count_changes(client_id, request_id, workspace, closing)
            .await
    }

    pub(super) async fn agent_to_close(
        &self,
        generation: &str,
        workspace_id: String,
        tab_id: String,
        session_id: String,
    ) -> HostResult<ClosingAgent> {
        self.group_chat_of(generation).await?;
        let session = self
            .sessions
            .get(&session_id)
            .filter(|live| {
                live.running() && live.workspace_id == workspace_id && live.tab_id == tab_id
            })
            .ok_or_else(|| HostError::state("This Terminal is not running there."))?;
        let session_instance = session.instance_id();
        let work = self.work_of(&session_id, session_instance).await?;
        if work.is_empty()
            && self.agent_presence.get(&session_id).is_none()
            && self.silent_agent(&session_id).is_none()
        {
            return Err(HostError::state(
                "This Terminal has not reported an Agent, so it is not closed.",
            ));
        }
        let working_on = self.working_on(&session_id, work.first().map(|item| item.state));
        Ok(ClosingAgent {
            workspace_id,
            tab_id,
            session_id,
            session_instance,
            working_on,
        })
    }

    async fn group_chat_of(&self, generation: &str) -> HostResult<alera_core::runtime::RoomChat> {
        let chat = self
            .management_agent
            .mcp_session_owner(generation)
            .map_err(action_error)?;
        let rooms = self.runtime_store.room_chats().await.map_err(stored)?;
        rooms
            .into_iter()
            .find(|room| Some(&room.chat_id) == chat.as_ref())
            .ok_or_else(|| {
                HostError::state("Only a chat of the group chat can close an Agent for the user.")
            })
    }

    async fn work_of(&self, session: &str, instance: u64) -> HostResult<Vec<BotAssignment>> {
        self.runtime_store
            .bot_assignments_of_terminal(session, instance)
            .await
            .map_err(stored)
    }

    async fn count_changes(
        &mut self,
        client_id: u64,
        request_id: i64,
        workspace: Option<String>,
        closing: Closing,
    ) -> HostResult<()> {
        let folder = match workspace {
            Some(id) => {
                let found = self.runtime_store.find_workspace(&id).await;
                found.map_err(stored)?.map(|workspace| workspace.path)
            }
            None => None,
        };
        self.deferred_request_scheduler().schedule_typed(
            client_id,
            request_id,
            "managementAgent.closeRoomWorker",
            async move {
                let Some(folder) = folder else {
                    return Ok(Some(0));
                };
                let count = tokio::task::spawn_blocking(move || uncommitted_count(&folder));
                Ok(match tokio::time::timeout(COUNT_DEADLINE, count).await {
                    Ok(Ok(Ok(count))) => Some(count),
                    Ok(Ok(Err(error))) => {
                        tracing::warn!("the open changes of a worktree were not read: {error}");
                        None
                    }
                    _ => None,
                })
            },
            move |client_id, request_id, changes| ServerCommand::AgentChangesCounted {
                client_id,
                request_id,
                closing,
                changes: changes.ok().flatten(),
            },
        )
    }

    pub(super) async fn finish_closing(
        &mut self,
        client_id: u64,
        request_id: i64,
        closing: Closing,
        changes: Option<usize>,
    ) {
        if self.require_auth(client_id).is_err() {
            return;
        }
        let result = match closing {
            Closing::User { assignment } => self.close_for_user(&assignment, changes).await,
            Closing::Lead {
                generation,
                lease,
                agent,
            } if lease.is_current() => self.close_for_lead(&generation, agent, changes).await,
            Closing::Lead { .. } => Err(HostError::unauthorized(
                "A live management MCP capability is required.",
            )),
        };
        self.finish_deferred_request(client_id, request_id, result);
    }

    pub(super) async fn close_for_user(
        &mut self,
        id: &str,
        changes: Option<usize>,
    ) -> HostResult<Value> {
        let item = self.closable(id).await?;
        let there = self.has_terminal(&item);
        let session = item.session_id.as_deref().filter(|_| there);
        let working =
            session.is_some_and(|session| self.working_on(session, Some(item.state)).is_some());
        if working {
            return Ok(json!({"closed":false,"working":true,"changes":changes.unwrap_or(0)}));
        }
        self.close_worker(&item).await?;
        // Not known is different from none.
        Ok(json!({"closed":true,"changes":changes}))
    }

    /// The user already agreed to leave open changes and running work behind.
    pub(super) async fn close_confirmed(&mut self, request: Close) -> HostResult<Value> {
        if !request.confirmed {
            return Err(HostError::format("Invalid room request field."));
        }
        let item = self.closable(&request.assignment_id).await?;
        self.close_worker(&item).await?;
        Ok(json!({"closed":true}))
    }

    async fn close_worker(&mut self, item: &BotAssignment) -> HostResult<()> {
        match (&item.tab_id, &item.session_id, item.session_instance) {
            (Some(tab), Some(session), Some(instance)) if self.has_terminal(item) => {
                let agent = ClosingAgent {
                    workspace_id: item.workspace_id.clone(),
                    tab_id: tab.clone(),
                    session_id: session.clone(),
                    session_instance: instance,
                    working_on: None,
                };
                self.close_agent_tab(&agent).await
            }
            _ => self.end_closed_work(item).await,
        }
    }

    pub(super) async fn close_for_lead(
        &mut self,
        generation: &str,
        mut agent: ClosingAgent,
        changes: Option<usize>,
    ) -> HostResult<Value> {
        let room = self.group_chat_of(generation).await?;
        let tab = self.tab_to_close(&agent).await?;
        let work = self
            .work_of(&agent.session_id, agent.session_instance)
            .await?;
        let work = work.first();
        agent.working_on = self.working_on(&agent.session_id, work.map(|item| item.state));
        let reviews = !self
            .runtime_store
            .management_preferences()
            .await
            .map_err(stored)?
            .preferences
            .mcp_auto_approve;
        if agent.working_on.is_none() && !reviews {
            self.close_agent_tab(&agent).await?;
            if let Err(error) = self
                .suppress_lead_closed_agent_change(&agent.workspace_id, &agent.tab_id)
                .await
            {
                tracing::warn!("the group-lead close was not suppressed: {error}");
            }
            let note = "The Agent has ended and its tab is closed. Its conversation stays.";
            return Ok(json!({"kind":"agentClosed","tabId":agent.tab_id,
                "uncommittedFiles":changes,"note":format!("{note}{}", left_behind(changes))}));
        }
        let title = work.map(|item| item.title.clone());
        let title = title.unwrap_or_else(|| {
            tab.as_ref()
                .map_or_else(String::new, |tab| tab.title.clone())
        });
        let agent_type = self
            .agent_presence
            .get(&agent.session_id)
            .map(|seen| seen.agent_type.clone())
            .or_else(|| self.silent_agent(&agent.session_id).map(str::to_owned));
        let name = match (work, agent_type) {
            (Some(item), _) => item.profile_name.clone(),
            (None, Some(agent_type)) => agent_descriptor(&agent_type)
                .map_or_else(|| agent_type.clone(), |known| known.display_name.into()),
            (None, None) => "this Agent".into(),
        };
        let asked = question(
            &short(&name),
            &short(&title),
            agent.working_on.is_some(),
            self.agent_presence.asks_the_user(&agent.session_id),
            changes,
        );
        let bots = self.bots().await?;
        let bot = bots
            .bot(&room.bot_id)
            .ok_or_else(|| HostError::state("Bot not found"))?;
        let (id, new) = self
            .runtime_store
            .ask_to_close(&room, &bot.name, &asked, &agent, Utc::now())
            .await
            .map_err(stored)?;
        if new {
            self.announce_question(&id).await;
        }
        self.notice_room(None);
        Ok(json!({"kind":"closeQuestionAsked","questionId":id,
            "note":"The Agent still works, waits for the user, or every action needs an approval, so Alera asked the user in the group chat whether to close it. Only the user can answer, and Alera then closes it itself. End your turn without repeating the question."}))
    }

    /// None when the session has no tab left.
    async fn tab_to_close(&self, agent: &ClosingAgent) -> HostResult<Option<WorkspaceTabRecord>> {
        if !self.is_there(&agent.session_id, Some(agent.session_instance)) {
            return Err(HostError::state(ENDED));
        }
        let store = &self.runtime_store;
        let tab = store
            .find_workspace_tab(&agent.tab_id)
            .await
            .map_err(stored)?;
        if tab.as_ref().is_some_and(has_transfer_recovery_evidence) {
            return Err(HostError::state(MOVED));
        }
        let free = self
            .mutation_queue
            .permits_workspace_execution(store, &agent.workspace_id, None)
            .await;
        if !free {
            return Err(HostError::state("The worktree is being changed."));
        }
        Ok(tab)
    }

    /// Its work counts as stopped before the process ends, so nobody is told
    /// that it was lost.
    async fn close_agent_tab(&mut self, agent: &ClosingAgent) -> HostResult<()> {
        self.tab_to_close(agent).await?;
        let store = self.runtime_store.clone();
        for item in self
            .work_of(&agent.session_id, agent.session_instance)
            .await?
        {
            self.end_closed_work(&item).await?;
        }
        // The store keeps it for the work that was done there.
        store
            .remove_workspace_tab(&agent.tab_id)
            .await
            .map_err(stored)?;
        self.rooms.reopened.remove(&agent.session_id);
        self.apply_runtime_mutation_effect(RuntimeMutationEffect::TabRemoved {
            tab_id: agent.tab_id.clone(),
            workspace_id: Some(agent.workspace_id.clone()),
        })
        .await;
        self.notice_room(None);
        self.look_at_rooms();
        Ok(())
    }

    async fn end_closed_work(&self, item: &BotAssignment) -> HostResult<()> {
        use BotAssignmentState as State;
        let store = &self.runtime_store;
        if matches!(
            item.state,
            State::Running | State::NeedsInput | State::Uncertain | State::Reported
        ) {
            store
                .advance_bot_assignment(&item.id, BotAssignmentEvent::Stopped, Utc::now())
                .await
                .map_err(stored)?;
        }
        store
            .consume_ended_bot_wakes(&item.id)
            .await
            .map_err(stored)?;
        self.hide_worker_question(item, Utc::now())
            .await
            .map_err(stored)?;
        self.notice_bot_work(&item.bot_id);
        self.notice_room(Some(&item.project_id));
        Ok(())
    }

    /// The first choice closes the Agent, as long as it is still the one the
    /// question was about.
    pub(super) async fn answer_close_question(
        &mut self,
        message_id: String,
        question: RoomMessage,
        choices: Vec<Vec<usize>>,
        agent: ClosingAgent,
    ) -> HostResult<RoomMessage> {
        let store = self.runtime_store.clone();
        let text = store
            .room_answer_text(&question.id, &choices, &[])
            .await
            .map_err(stored)?;
        let text = check_text(&message_id, &text)?;
        let known = store.room_message(&message_id).await.map_err(stored)?;
        let open = store.room_questions(&question.id).await.map_err(stored)?;
        let closes = known.is_none() && choices[0] == [0];
        if closes && open.is_some_and(|question| question.open) {
            let refused = match self.tab_to_close(&agent).await {
                Err(error) => Some(error),
                Ok(_) => {
                    let work = self
                        .work_of(&agent.session_id, agent.session_instance)
                        .await?;
                    let now =
                        self.working_on(&agent.session_id, work.first().map(|item| item.state));
                    if work.is_empty() && self.holds_no_agent(&agent.session_id) {
                        Some(HostError::state(ENDED))
                    } else {
                        (now.is_some() && now != agent.working_on)
                            .then(|| HostError::state(BUSY_ELSEWHERE))
                    }
                }
            };
            if let Some(error) = refused {
                store
                    .close_room_question(&question.id, Utc::now())
                    .await
                    .map_err(stored)?;
                self.notice_room(question.project_id.as_deref());
                return Err(error);
            }
        }
        let (message, new) = store
            .answer_room_question(
                NewRoomMessage {
                    id: message_id,
                    project_id: question.project_id,
                    workspace_id: question.workspace_id,
                    text,
                    reply_to: Some(question.id),
                    // The Host acts on it, so it costs the lead no turn.
                    target: None,
                    ..Default::default()
                },
                &choices,
                &[],
                Utc::now(),
            )
            .await
            .map_err(stored)?;
        self.notice_room(message.project_id.as_deref());
        if new && closes {
            self.close_agent_tab(&agent).await?;
        }
        Ok(message)
    }

    /// Opens the same tab again, in which the Agent resumes its conversation.
    /// It gets no text and waits for the next message.
    pub(super) async fn reopen_worker(&mut self, request: Reopen) -> HostResult<Value> {
        let store = self.runtime_store.clone();
        let id = request.assignment_id.as_str();
        let item = store
            .bot_assignment(id)
            .await
            .map_err(stored)?
            .ok_or_else(|| HostError::state("Assignment not found"))?;
        let (session, instance) = self.open_closed_tab(&item).await?;
        let item = self.bind_reopened(&item, &session, instance).await?;
        self.notice_bot_work(&item.bot_id);
        self.notice_room(Some(&item.project_id));
        self.look_at_rooms();
        Ok(json!({"assignment":self.show_assignment(&item, None)}))
    }

    /// Accepted work stays as it is. What its Agent does next is work of its own.
    pub(super) async fn bind_reopened(
        &self,
        item: &BotAssignment,
        session: &str,
        instance: u64,
    ) -> HostResult<BotAssignment> {
        let store = &self.runtime_store;
        if item.state == BotAssignmentState::Accepted {
            let bound = store.reopen_accepted_assignment(&item.id, session, instance);
            return bound.await.map_err(stored);
        }
        // What happened there meanwhile is not its work.
        store.drop_work_baseline(&item.id).await.map_err(stored)?;
        store
            .reopen_bot_assignment(&item.id, session, instance, Utc::now())
            .await
            .map_err(stored)
    }

    /// Opens the tab in which this work was done, after it was closed. Returns
    /// its Terminal and the process that runs there now.
    pub(super) async fn open_closed_tab(
        &mut self,
        item: &BotAssignment,
    ) -> HostResult<(String, u64)> {
        let store = self.runtime_store.clone();
        let id = item.id.as_str();
        let tab = store.closed_tabs(&[id]).await.map_err(stored)?.remove(id);
        let tab = tab
            .filter(|tab| self.can_reopen(Some(tab)))
            .map(for_reopening)
            .ok_or_else(|| HostError::state(CANNOT_REOPEN))?;
        let workspace = self.management_workspace_target(&tab.workspace_id).await?;
        if workspace.instance_id != item.workspace_instance_id {
            return Err(HostError::state(WORKTREE_GONE));
        }
        let free = self
            .mutation_queue
            .permits_workspace_execution(&store, &tab.workspace_id, None)
            .await;
        if !free {
            return Err(HostError::state("The worktree is being changed."));
        }
        // Two processes must not write to one conversation.
        let conversation = provider_resume_id(&tab).map(|(_, id)| id);
        let open = store
            .list_workspace_tabs(&tab.workspace_id)
            .await
            .map_err(stored)?;
        if open.iter().any(|other| {
            other.id == tab.id
                || conversation.is_some()
                    && provider_resume_id(other).map(|(_, id)| id) == conversation
        }) {
            return Err(HostError::state(OPEN_ELSEWHERE));
        }
        let session = terminal_session_id(&tab);
        self.upsert_workspace_tab_and_spawn(tab).await?;
        let instance = self
            .sessions
            .get(&session)
            .map(|live| live.instance_id())
            .ok_or_else(|| HostError::state("The Terminal of the Agent did not open."))?;
        self.rooms.reopened.insert(session.clone(), None);
        Ok((session, instance))
    }

    /// Whether a message can be typed: a reopened Agent has to say first that
    /// it is there, or the text could land in the shell.
    pub(super) fn is_ready_again(&mut self, session: &str) -> bool {
        let ready = match self.rooms.reopened.get(session) {
            None => return true,
            Some(since) => since
                .is_some_and(|since| since.elapsed() >= super::room_worker_start::AFTER_INTERRUPT),
        };
        if ready {
            self.rooms.reopened.remove(session);
        }
        ready
    }

    /// Returns whether this only says that a reopened Agent has started, which
    /// some Agents report as if they worked.
    pub(super) fn note_reopened(&mut self, session: &str, event: Option<&str>) -> bool {
        let Some(since) = self.rooms.reopened.get_mut(session) else {
            return false;
        };
        since.get_or_insert_with(tokio::time::Instant::now);
        event.is_some_and(|name| name.replace('_', "").eq_ignore_ascii_case("sessionstart"))
    }
}

#[cfg(test)]
pub(super) fn resumable(tab: &WorkspaceTabRecord) -> bool {
    goes_on(tab)
}
