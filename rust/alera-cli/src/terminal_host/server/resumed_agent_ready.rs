//! Codex runs no hook when it resumes a conversation: its `SessionStart` comes
//! together with the first prompt. Until then nobody could send it anything,
//! which is exactly when a reopened Agent waits for its next message.
//!
//! Three things together say that it waits: the Host launched it into its saved
//! conversation, its process runs below the shell, and it names its terminal
//! after the project. It does that only once its chat is open. The questions it
//! can ask before (update, which directory, trust) leave the title of the shell,
//! and a text typed there would answer them.
use serde_json::json;

use crate::agent_status::{AgentHookEvent, AWAITS_INPUT};
use crate::terminal_host::session::Session;

use super::agent_title_state::AgentTitleState;
use super::workspace_tab_requests::WorkspaceTabStoreHandler;
use super::ServerActor;

/// `project`, or `thread | project`. While it works or loads, an activity sign
/// leads the title.
fn is_idle_codex_title(title: &str, project: &str) -> bool {
    if project.is_empty() {
        return false;
    }
    let thread = title
        .strip_suffix(project)
        .and_then(|rest| rest.strip_suffix(" | "));
    title == project
        || thread.is_some_and(|thread| thread.chars().next().is_some_and(char::is_alphanumeric))
}

fn waits(session: &Session) -> bool {
    let project = std::path::Path::new(&session.working_directory)
        .file_name()
        .map(|name| name.to_string_lossy())
        .unwrap_or_default();
    session.running()
        && session.agent_identity.resumed == Some("codex")
        && session
            .runtime_title()
            .is_some_and(|title| is_idle_codex_title(title, &project))
}

impl ServerActor {
    pub(super) fn resumed_agent_waits(&self, session_id: &str) -> bool {
        self.agent_presence.get(session_id).is_none()
            && self.sessions.get(session_id).is_some_and(waits)
    }

    /// Called after a look at the processes below the shells.
    pub(super) async fn report_resumed_agents(&mut self) {
        let ready: Vec<_> = self
            .sessions
            .iter()
            .filter(|(id, session)| {
                session.agent_identity.detected == Some("codex") && self.resumed_agent_waits(id)
            })
            .map(|(id, session)| {
                (
                    id.clone(),
                    session.workspace_id.clone(),
                    session.tab_id.clone(),
                )
            })
            .collect();
        for (terminal_session_id, workspace_id, tab_id) in ready {
            let Ok(Some(tab)) = WorkspaceTabStoreHandler::new(&self.runtime_store)
                .find(&tab_id)
                .await
            else {
                continue;
            };
            let Some(state) =
                AgentTitleState::read(&tab).filter(|state| state.agent.as_deref() == Some("codex"))
            else {
                continue;
            };
            // The same checks as for its own hook apply, among them that the
            // rollout file still belongs to this conversation.
            let (Some(native), Some(rollout)) = (state.native_id, state.codex_transcript_path)
            else {
                continue;
            };
            // Only once for a launch, also when the event is refused.
            if let Some(session) = self.sessions.get_mut(&terminal_session_id) {
                session.agent_identity.resumed = None;
            }
            let mut payload = json!({
                "session_id": native,
                "transcript_path": rollout,
                "source": "resume",
            });
            payload[AWAITS_INPUT] = json!(true);
            self.handle_agent_hook_event(AgentHookEvent {
                terminal_session_id,
                workspace_id,
                tab_id,
                agent_type: "codex".into(),
                event_name: Some("SessionStart".into()),
                payload,
            })
            .await;
        }
    }
}

#[cfg(test)]
#[path = "resumed_agent_ready_tests.rs"]
mod tests;
