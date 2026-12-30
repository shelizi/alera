//! An agy turn can end on an empty composer while background work still runs.
//! That screen can take one message. Ctrl+C there asks to exit, and a second
//! one closes the program, with no hook in between.

use super::first_agent_message::check_idle_prompt;
use super::ServerActor;
use crate::terminal_host::orchestration::agent_presence::AgentPresenceState;
use alera_core::agent_descriptor::canonical_agent_id;

pub(super) const EMPTY_INTERRUPT: &str =
    "Agy is at an empty prompt while other work still runs. Ctrl+C would close it. Nothing was sent.";

const EXIT_CONFIRM: &str = "press ctrl+c again to exit";

impl ServerActor {
    /// Ctrl+C at this screen closes agy, or arms that close. A running turn
    /// does not match, so its interrupt is unchanged.
    pub(super) fn agy_ctrl_c_closes(&self, session: &str) -> bool {
        let Some((raw, dims)) = self.agy_view(session) else {
            return false;
        };
        raw.to_ascii_lowercase().contains(EXIT_CONFIRM)
            || check_idle_prompt("agy", &raw, dims).is_ok()
    }

    /// Working only because background work remains, and the composer is the
    /// verified empty agy prompt. A question, an interrupt, or the exit
    /// confirmation does not qualify.
    pub(super) fn agy_background_input_open(&self, session: &str) -> bool {
        let Some(entry) = self.agent_presence.get(session) else {
            return false;
        };
        if canonical_agent_id(&entry.agent_type) != Some("agy")
            || entry.state != AgentPresenceState::Working
            || entry.interrupted == Some(true)
            || entry
                .conversation_id
                .as_deref()
                .is_none_or(|id| id.trim().is_empty())
        {
            return false;
        }
        let Some((raw, dims)) = self.agy_view(session) else {
            return false;
        };
        if raw.to_ascii_lowercase().contains(EXIT_CONFIRM) {
            return false;
        }
        check_idle_prompt("agy", &raw, dims).is_ok()
    }

    fn agy_view(&self, session: &str) -> Option<(String, (u16, u16))> {
        let agent = self.agent_presence.agent_type(session)?;
        if canonical_agent_id(agent) != Some("agy") {
            return None;
        }
        let live = self.sessions.get(session)?;
        let raw = live.recent_screen_tail(None).ok()?;
        Some((raw, live.current_dims))
    }
}
