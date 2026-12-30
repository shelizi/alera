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

fn is_shell_or_busy_title(title: &str) -> bool {
    let trimmed = title.trim();
    if trimmed.is_empty() {
        return true;
    }
    if trimmed
        .chars()
        .next()
        .is_some_and(|ch| ('\u{2800}'..='\u{28FF}').contains(&ch))
    {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    const SHELL_PREFIXES: &[&str] = &[
        "administrator:",
        "cmd.exe",
        "cmd ",
        "powershell",
        "pwsh",
        "windows powershell",
        "bash",
        "zsh",
        "fish",
        "sh ",
        "mintty",
        "tmux",
        "codex ",
    ];
    if SHELL_PREFIXES
        .iter()
        .any(|prefix| lower.starts_with(prefix))
        || matches!(lower.as_str(), "cmd" | "sh" | "codex")
    {
        return true;
    }
    trimmed.contains('\\')
        || trimmed.contains(":/")
        || trimmed.contains("~/")
        || trimmed.starts_with('/')
        || trimmed.starts_with('~')
        || (trimmed.contains('@') && trimmed.contains(':'))
        || lower.contains(" - codex")
}

fn strip_ascii_ci_prefix<'a>(value: &'a str, prefix: &str) -> Option<&'a str> {
    let head = value.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &value[prefix.len()..])
}

fn strip_ascii_ci_suffix<'a>(value: &'a str, suffix: &str) -> Option<&'a str> {
    let start = value.len().checked_sub(suffix.len())?;
    let tail = value.get(start..)?;
    tail.eq_ignore_ascii_case(suffix).then(|| &value[..start])
}

/// `project`, `thread | project`, or `project | thread` (ASCII case-insensitive
/// for project). Rejects empty, Braille spinner, shell/admin, and path titles.
fn is_idle_codex_title(title: &str, project: &str) -> bool {
    let title = title.trim();
    let project = project.trim();
    if title.is_empty() || project.is_empty() {
        return false;
    }
    if title.eq_ignore_ascii_case(project) {
        return true;
    }
    if is_shell_or_busy_title(title) {
        return false;
    }
    let thread = strip_ascii_ci_suffix(title, project)
        .and_then(|rest| rest.strip_suffix(" | "))
        .or_else(|| {
            strip_ascii_ci_prefix(title, project).and_then(|rest| rest.strip_prefix(" | "))
        });
    thread.is_some_and(|thread| !is_shell_or_busy_title(thread))
}

fn has_no_screen_blockers(session: &Session) -> bool {
    let (oldest, end) = session.output_stream_range();
    let size = end.saturating_sub(oldest).min(65536) as usize;
    let output = session.exact_tail_bytes(size);
    super::first_agent_message::check_prompt_blockers(
        &String::from_utf8_lossy(&output),
        session.current_dims,
    )
    .is_ok()
}

fn has_idle_codex_screen(session: &Session) -> bool {
    session
        .recent_screen_tail(None)
        .and_then(|raw| {
            super::first_agent_message::check_idle_prompt("codex", &raw, session.current_dims)
        })
        .is_ok()
}

fn waits(session: &Session) -> bool {
    if !session.running()
        || session.agent_identity.resumed != Some("codex")
        || session.agent_identity.first_message_sent
    {
        return false;
    }
    let project = std::path::Path::new(&session.working_directory)
        .file_name()
        .map(|name| name.to_string_lossy())
        .unwrap_or_default();
    let Some(title) = session.runtime_title() else {
        return false;
    };
    if is_idle_codex_title(title, &project) {
        return has_no_screen_blockers(session);
    }
    !is_shell_or_busy_title(title) && has_idle_codex_screen(session)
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
