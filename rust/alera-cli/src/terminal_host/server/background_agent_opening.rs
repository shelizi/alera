//! Reaches an Agent whose Terminal is not open yet, or was only just opened,
//! without anybody looking at its tab. The Host starts the same tab into its own
//! conversation and tells no client to show it. The message is held until the
//! Agent takes one, and is then sent exactly once.
use std::time::Duration;

use alera_core::runtime::{BotAssignment, BotAssignmentState, WorkspaceTabRecord};
use serde_json::Value;
use tokio::time::Instant;

use crate::management_actions::TerminalInputMode;
use crate::management_mcp::ExtraRequest;
use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::session::Session;

use super::room_closing::{goes_on, CANNOT_REOPEN, OPEN_ELSEWHERE, STARTING, WORKTREE_GONE};
use super::room_requests::stored;
use super::terminal_spawn::spawns_on_create;
use super::terminal_startup_commands::{provider_resume_id, terminal_session_id};
use super::workspace_tab_requests::WorkspaceTabStoreHandler;
use super::{ServerActor, ServerCommand};

/// Below the shortest limit an Agent sets for a tool, 60 seconds.
pub(super) const HOLD: Duration = Duration::from_secs(45);
const LOOK_AGAIN: Duration = Duration::from_millis(300);
const GONE: &str = "The worker is no longer there.";
const NEVER_STARTED: &str = "This Agent did not start, so there is no conversation to go on with.";
const ARCHIVED: &str = "The worktree of this Agent is archived.";
const MOVED: &str = "The Terminal of this Agent was moved to another worktree.";
pub(super) const ASKS: &str = "The Agent shows a question or an approval in its Terminal, which only the user answers. Nothing was sent.";
pub(super) const CHANGING: &str = "The worktree is being changed.";
const NOT_READY: &str = "The Terminal of this Agent is open, but the Agent has not said yet that it takes a message. It may ask something there first, or report only after its first prompt. Nothing was sent.";

pub(super) fn is_temporary_bring_back_error(error: &HostError) -> bool {
    let reason = error.to_string();
    matches!(reason.as_str(), STARTING | CHANGING | ASKS)
}

pub(super) fn can_open_in_background(tab: &WorkspaceTabRecord) -> bool {
    spawns_on_create(tab) && goes_on(tab)
}

/// The Terminal a request wants to give a whole message to.
fn recipient(payload: &Value) -> Option<(String, String, String)> {
    let request = ExtraRequest::parse(payload["tool"].as_str()?, &payload["arguments"]).ok()?;
    match request {
        ExtraRequest::AgentMessage {
            workspace_id,
            tab_id,
            handle,
            ..
        } => Some((workspace_id, tab_id, handle)),
        ExtraRequest::TerminalInput {
            workspace_id,
            tab_id,
            handle,
            mode: TerminalInputMode::Submit,
            text,
        } if !text.trim().is_empty() => Some((workspace_id, tab_id, handle)),
        _ => None,
    }
}

/// What a Bot does when its worker cannot be reached. The reason alone made it
/// start another Agent, which knows nothing of what was done.
pub(super) fn with_next_step(error: HostError) -> HostError {
    let reason = error.to_string();
    let next = match reason.as_str() {
        STARTING | CHANGING => "Use alera.message_worker again in a moment.",
        ASKS => "Tell the user what waits there.",
        ARCHIVED => "Ask the user to restore the worktree, then use alera.message_worker again.",
        WORKTREE_GONE => "Its conversation cannot go on there. When a new Agent has to do the work, tell the user why, and give it what was done so far.",
        NEVER_STARTED => "Give the work to a new Agent with alera.propose_worker.",
        MOVED | OPEN_ELSEWHERE => "Find it with alera.list_agents and write to it with alera.propose_agent_message.",
        GONE | CANNOT_REOPEN => "The conversation of Claude Code or Codex may still be found: look for it with alera.search_agent_sessions, open it with alera.propose_resume_session, and use alera.message_worker again with the same ID. Start a new Agent only when that fails, tell the user why, and give it what was done so far.",
        _ => "Do not start another Agent for it before you told the user this reason.",
    };
    HostError::state(format!("{reason} {next}"))
}

impl ServerActor {
    fn is_terminal_running(&self, handle: &str) -> bool {
        self.sessions.get(handle).is_some_and(Session::running)
    }

    /// Whether a Terminal had to be started. A tab that could not go on in its
    /// own conversation is left alone.
    pub(super) async fn open_agent_in_background(
        &mut self,
        tab: &WorkspaceTabRecord,
    ) -> HostResult<bool> {
        let handle = terminal_session_id(tab);
        if self.is_terminal_running(&handle) || !can_open_in_background(tab) {
            return Ok(false);
        }
        let store = self.runtime_store.clone();
        let free = self
            .mutation_queue
            .permits_workspace_execution(&store, &tab.workspace_id, None)
            .await;
        if !free {
            return Err(HostError::state(CHANGING));
        }
        let conversation = provider_resume_id(tab).map(|(_, id)| id);
        let tabs = store.list_workspace_tabs(&tab.workspace_id).await;
        let elsewhere = tabs.map_err(stored)?.iter().any(|other| {
            other.id != tab.id
                && conversation.is_some()
                && provider_resume_id(other).map(|(_, id)| id) == conversation
                && self.is_terminal_running(&terminal_session_id(other))
        });
        if elsewhere {
            return Err(HostError::state(OPEN_ELSEWHERE));
        }
        self.ensure_spawn_on_create_terminal(tab).await?;
        self.broadcast_workspace_tabs_changed(Some(&tab.workspace_id));
        Ok(true)
    }

    /// The worker with the Terminal it can be reached in. After a restart of
    /// Alera its tab holds the same conversation in another process.
    pub(super) async fn bring_back_worker(
        &mut self,
        item: BotAssignment,
    ) -> HostResult<BotAssignment> {
        use BotAssignmentState as State;
        if item.is_external() {
            return Err(HostError::state(super::bot_external_work::NO_TERMINAL));
        }
        // Accepted work goes on as new work once its Agent begins.
        let further = item.state == State::Accepted && !item.is_of_a_bot();
        if self.can_reach(&item) || further && self.runs_in_its_terminal(&item) {
            return Ok(item);
        }
        let refused = |reason: &str| Err(HostError::state(reason));
        match item.state {
            State::Preparing => return refused(STARTING),
            State::Failed => return refused(NEVER_STARTED),
            State::Reported | State::Stopped | State::Lost => {}
            State::Accepted if further => {}
            _ => return refused(GONE),
        }
        let (Some(tab), Some(session)) = (&item.tab_id, &item.session_id) else {
            return refused(GONE);
        };
        let store = self.runtime_store.clone();
        let place = store
            .find_workspace(&item.workspace_id)
            .await
            .map_err(stored)?;
        let Some(place) = place else {
            return refused(WORKTREE_GONE);
        };
        if place.archived_at.is_some() {
            return refused(ARCHIVED);
        }
        let workspace = self.management_workspace_target(&item.workspace_id).await?;
        if workspace.instance_id != item.workspace_instance_id {
            return refused(WORKTREE_GONE);
        }
        let tab = WorkspaceTabStoreHandler::new(&store).find(tab).await?;
        let (session, instance) = match tab {
            Some(tab) if tab.workspace_id != item.workspace_id => return refused(MOVED),
            Some(tab) if &terminal_session_id(&tab) != session => return refused(GONE),
            Some(tab) if !can_open_in_background(&tab) => return refused(CANNOT_REOPEN),
            Some(tab) => {
                self.open_agent_in_background(&tab).await?;
                let live = self.sessions.get(session).filter(|live| live.running());
                let Some(live) = live else {
                    return refused(GONE);
                };
                (session.clone(), live.instance_id())
            }
            None => self.open_closed_tab(&item).await?,
        };
        // The text would become the answer.
        if self.agent_presence.asks_the_user(&session) {
            return refused(ASKS);
        }
        let item = self.bind_reopened(&item, &session, instance).await?;
        self.notice_bot_work(&item.bot_id);
        self.notice_room(Some(&item.project_id));
        Ok(item)
    }

    /// Whether the Agent is on its way to taking a message by itself. False
    /// also means that the request may go on and be refused with its reason.
    async fn agent_message_waits(
        &mut self,
        (workspace, tab, handle): &(String, String, String),
    ) -> HostResult<bool> {
        if !self.is_terminal_running(handle) {
            let tab = WorkspaceTabStoreHandler::new(&self.runtime_store)
                .find(tab)
                .await?
                .filter(|tab| {
                    &tab.workspace_id == workspace && &terminal_session_id(tab) == handle
                });
            return match tab {
                Some(tab) => self.open_agent_in_background(&tab).await,
                None => Ok(false),
            };
        }
        if self.agent_presence.asks_the_user(handle) {
            return Ok(false);
        }
        if self.agent_presence.get(handle).is_none() {
            let session = self.sessions.get(handle);
            if session.is_some_and(|live| live.first_message_provider().is_ok()) {
                return Ok(false);
            }
            return Ok(session.is_some_and(|live| live.agent_identity.resumed.is_some()));
        }
        Ok(!self.is_ready_again(handle) || self.is_being_typed_into(handle))
    }

    pub(super) async fn send_or_hold_agent_message(
        &mut self,
        client_id: u64,
        request_id: i64,
        payload: Value,
        until: Instant,
    ) {
        // Whoever asked has gone, or its turn was stopped.
        if self.require_auth(client_id).is_err() {
            return;
        }
        let allowed = matches!(
            (payload["generation"].as_str(), payload["capability"].as_str()),
            (Some(generation), Some(token))
                if self.management_agent.authorize_mcp(generation, token, true)
        );
        // Refused before a Terminal is opened for it.
        let refused = match (payload["generation"].as_str(), payload["tool"].as_str()) {
            (Some(generation), Some(tool)) if allowed => {
                self.check_handing_on(generation, tool, &payload["arguments"])
                    .await
            }
            _ => Ok(()),
        };
        let waits = match (refused, recipient(&payload).filter(|_| allowed)) {
            (Err(error), _) => Err(error),
            (_, Some(recipient)) => self.agent_message_waits(&recipient).await,
            (_, None) => Ok(false),
        };
        let result = match waits {
            Ok(true) if Instant::now() < until => {
                let inbox = self.inbox.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(LOOK_AGAIN).await;
                    let _ = inbox.send(ServerCommand::HeldAgentMessage {
                        client_id,
                        request_id,
                        payload,
                        until,
                    });
                });
                return;
            }
            Ok(true) => {
                let reason = recipient(&payload)
                    .and_then(|(_, _, handle)| self.sessions.get(&handle))
                    .filter(|live| live.unreported_agent().is_some())
                    .and_then(|live| live.first_message_provider().err())
                    .filter(|why| super::first_agent_message::is_screen_blocker(why))
                    .unwrap_or(NOT_READY);
                Err(HostError::state(reason))
            }
            Ok(false) => {
                self.handle_management_mcp_request(client_id, "managementMcp.call", &payload)
                    .await
            }
            Err(error) => Err(error),
        };
        self.finish_deferred_request(client_id, request_id, result);
    }
}

#[cfg(test)]
#[path = "background_agent_opening_tests.rs"]
mod tests;
