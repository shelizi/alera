use std::collections::HashMap;

use super::agent_context::AgentContextOverview;
use chrono::{DateTime, Utc};

/// Agent state as reported by the Flutter app's agent-status hooks.
/// `Waiting` includes approval and user-input prompts, so it is not safe for
/// auto-submitted injection. Only `Done` means the agent has returned to an
/// empty prompt where push-on-idle delivery can submit text safely.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentPresenceState {
    Working,
    Waiting,
    Blocked,
    Done,
}

impl AgentPresenceState {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "working" => Some(AgentPresenceState::Working),
            "waiting" => Some(AgentPresenceState::Waiting),
            "blocked" => Some(AgentPresenceState::Blocked),
            "done" => Some(AgentPresenceState::Done),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            AgentPresenceState::Working => "working",
            AgentPresenceState::Waiting => "waiting",
            AgentPresenceState::Blocked => "blocked",
            AgentPresenceState::Done => "done",
        }
    }

    /// Only `done` accepts push-on-idle injection: `waiting` can mean an
    /// approval or user-input prompt, where an injected Enter could answer the
    /// prompt instead of submitting a new orchestration message.
    pub fn accepts_injection(self) -> bool {
        matches!(self, AgentPresenceState::Done)
    }
}

#[derive(Debug, Clone)]
pub struct AgentPresence {
    pub agent_type: String,
    pub state: AgentPresenceState,
    pub state_started_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub prompt: String,
    pub tool_name: Option<String>,
    pub tool_input: Option<String>,
    pub last_assistant_message: Option<String>,
    pub interrupted: Option<bool>,
    pub context: AgentContextOverview,
    /// Host-issued activation token; different even when resuming the same native ID.
    pub conversation_id: Option<String>,
}

impl AgentPresence {
    pub fn context_payload(&self) -> serde_json::Value {
        let mut context = serde_json::to_value(&self.context).expect("serializable Context");
        if let Some(id) = &self.conversation_id {
            context["conversationId"] = serde_json::Value::String(id.clone());
        }
        context
    }
}

/// Last known agent presence per terminal handle, fed by the Flutter app's
/// `orchestration.agentStatus` forwarding. Cleared when a session exits.
#[derive(Debug, Default)]
pub struct AgentPresenceRegistry {
    entries: HashMap<String, AgentPresence>,
    mobile_steer_receipts: HashMap<String, (String, DateTime<Utc>)>,
}

impl AgentPresenceRegistry {
    /// Records a presence update. Returns true when this update is a
    /// transition into an injection-ready state (used to trigger
    /// push-on-idle delivery).
    #[cfg(test)]
    pub fn update(&mut self, handle: &str, agent_type: String, state: AgentPresenceState) -> bool {
        self.update_at(handle, agent_type, state, Utc::now())
    }

    #[cfg(test)]
    pub fn update_at(
        &mut self,
        handle: &str,
        agent_type: String,
        state: AgentPresenceState,
        state_started_at: DateTime<Utc>,
    ) -> bool {
        let was_ready = self
            .entries
            .get(handle)
            .map(|entry| entry.state.accepts_injection())
            .unwrap_or(false);
        self.entries.insert(
            handle.to_string(),
            AgentPresence {
                agent_type,
                state,
                state_started_at,
                updated_at: Utc::now(),
                prompt: String::new(),
                tool_name: None,
                tool_input: None,
                last_assistant_message: None,
                interrupted: None,
                context: AgentContextOverview::default(),
                conversation_id: None,
            },
        );
        state.accepts_injection() && !was_ready
    }

    pub fn update_full(&mut self, handle: &str, presence: AgentPresence) -> bool {
        let was_ready = self
            .entries
            .get(handle)
            .is_some_and(|entry| entry.state.accepts_injection());
        let is_ready = presence.state.accepts_injection();
        self.entries.insert(handle.to_string(), presence);
        is_ready && !was_ready
    }

    pub fn retain_enabled(&mut self, enabled_agents: &[&str]) {
        self.entries
            .retain(|_, entry| enabled_agents.contains(&entry.agent_type.as_str()));
        self.mobile_steer_receipts.retain(|handle, _| self.entries.contains_key(handle));
    }

    pub fn remove(&mut self, handle: &str) -> bool {
        self.mobile_steer_receipts.remove(handle);
        self.entries.remove(handle).is_some()
    }

    pub fn get(&self, handle: &str) -> Option<&AgentPresence> {
        self.entries.get(handle)
    }

    /// One remote instruction per verified idle epoch. A lost acknowledgement
    /// must not cause another paste/Enter into the same Agent.
    pub fn mobile_steer_available(&self, handle: &str) -> bool {
        let Some(entry) = self.entries.get(handle) else { return false };
        let Some(conversation) = entry.conversation_id.as_deref().filter(|id| !id.trim().is_empty()) else { return false };
        entry.state.accepts_injection()
            && entry.interrupted != Some(true)
            && !self.mobile_steer_receipts.get(handle).is_some_and(|(id, at)| {
                id == conversation && *at == entry.state_started_at
            })
    }

    pub fn record_mobile_steer(&mut self, handle: &str, conversation: String, at: DateTime<Utc>) {
        self.mobile_steer_receipts.insert(handle.to_string(), (conversation, at));
    }

    pub fn is_injection_ready(&self, handle: &str) -> bool {
        self.entries
            .get(handle)
            .map(|entry| entry.state.accepts_injection())
            .unwrap_or(false)
    }

    pub fn agent_type(&self, handle: &str) -> Option<&str> {
        self.entries
            .get(handle)
            .map(|entry| entry.agent_type.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transition_into_idle_reports_ready() {
        let mut registry = AgentPresenceRegistry::default();
        assert!(!registry.update("t1", "claude".into(), AgentPresenceState::Waiting));
        // Repeated waiting is not injection-ready.
        assert!(!registry.update("t1", "claude".into(), AgentPresenceState::Waiting));
        assert!(!registry.update("t1", "claude".into(), AgentPresenceState::Working));
        assert!(!registry.update("t1", "claude".into(), AgentPresenceState::Waiting));
        assert!(registry.update("t1", "claude".into(), AgentPresenceState::Done));
        // Repeated done is not a fresh transition.
        assert!(!registry.update("t1", "claude".into(), AgentPresenceState::Done));
        assert!(!registry.update("t1", "claude".into(), AgentPresenceState::Waiting));

        assert!(!registry.update("t2", "claude".into(), AgentPresenceState::Working));
        assert!(registry.update("t2", "claude".into(), AgentPresenceState::Done));
    }

    #[test]
    fn waiting_blocked_and_working_do_not_accept_injection() {
        let mut registry = AgentPresenceRegistry::default();
        registry.update("t1", "codex".into(), AgentPresenceState::Waiting);
        assert!(!registry.is_injection_ready("t1"));
        registry.update("t1", "codex".into(), AgentPresenceState::Blocked);
        assert!(!registry.is_injection_ready("t1"));
        registry.update("t1", "codex".into(), AgentPresenceState::Working);
        assert!(!registry.is_injection_ready("t1"));
    }

    #[test]
    fn done_accepts_injection() {
        let mut registry = AgentPresenceRegistry::default();
        assert!(registry.update("t1", "codex".into(), AgentPresenceState::Done));
        assert!(registry.is_injection_ready("t1"));
    }

    #[test]
    fn remove_clears_presence() {
        let mut registry = AgentPresenceRegistry::default();
        registry.update("t1", "claude".into(), AgentPresenceState::Waiting);
        assert!(registry.remove("t1"));
        assert!(!registry.remove("t1"));
        assert!(registry.get("t1").is_none());
        assert!(!registry.is_injection_ready("t1"));
    }
}
