use std::collections::{HashMap, HashSet};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::{Duration, Instant};

use super::agent_context::AgentContextOverview;
use alera_core::agent_descriptor::reads_while_working;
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
    management_input_permits: HashMap<String, ManagementInputPermit>,
    self_stopped: HashSet<String>,
    user_interrupted: HashSet<String>,
    interrupted_sent: HashSet<String>,
    pub(crate) management_tasks: super::management_task_observer::ManagementTaskObserver,
}

/// Revocable one-shot admission fence shared with the blocking PTY writer.
/// No lock is held across PTY I/O; check before paste and again before submit.
/// This fences observed Host state changes, not unreported external changes.
#[derive(Debug, Clone)]
pub(crate) struct ManagementInputPermit {
    active: Arc<AtomicBool>,
    submit_started: Arc<AtomicBool>,
    deadline: Instant,
    /// An empty agy composer stays Working while background work runs. Tool
    /// hooks in that state must not cancel the text before its Enter.
    holds_through_working: bool,
}
impl ManagementInputPermit {
    pub(crate) fn new() -> Self {
        Self::with_hold(false)
    }

    pub(crate) fn holding_through_working() -> Self {
        Self::with_hold(true)
    }

    fn with_hold(holds_through_working: bool) -> Self {
        Self {
            active: Arc::new(AtomicBool::new(true)),
            submit_started: Arc::new(AtomicBool::new(false)),
            deadline: Instant::now() + Duration::from_secs(15),
            holds_through_working,
        }
    }

    pub(crate) fn holds_through_working(&self) -> bool {
        self.holds_through_working && self.is_valid()
    }
    pub(crate) fn is_valid(&self) -> bool {
        self.active.load(Ordering::Acquire) && Instant::now() < self.deadline
    }
    pub(crate) fn revoke(&self) {
        self.active.store(false, Ordering::Release);
    }
    pub(crate) fn mark_submit_started(&self) {
        self.submit_started.store(true, Ordering::Release);
    }
    pub(crate) fn submit_started(&self) -> bool {
        self.submit_started.load(Ordering::Acquire)
    }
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
        self.revoke_management_input(handle);
        self.self_stopped.remove(handle);
        self.user_interrupted.remove(handle);
        self.interrupted_sent.remove(handle);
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
        if self.entries.get(handle).is_some_and(|old| {
            old.agent_type != presence.agent_type || old.conversation_id != presence.conversation_id
        }) || presence.interrupted == Some(true)
        {
            self.management_tasks.invalidate(handle);
        }
        let old_state = self.entries.get(handle).map(|old| old.state);
        let conversation = self.entries.get(handle).is_some_and(|old| {
            old.agent_type == presence.agent_type && old.conversation_id == presence.conversation_id
        });
        let asks = matches!(
            presence.state,
            AgentPresenceState::Waiting | AgentPresenceState::Blocked
        );
        let interrupted = presence.interrupted == Some(true);
        let was_ready = self
            .entries
            .get(handle)
            .is_some_and(|entry| entry.state.accepts_injection());
        let is_ready = presence.state.accepts_injection();
        let next_state = presence.state;
        self.entries.insert(handle.to_string(), presence);
        if !conversation {
            self.self_stopped.remove(handle);
            self.user_interrupted.remove(handle);
            self.interrupted_sent.remove(handle);
        } else if next_state == AgentPresenceState::Done {
            if !interrupted {
                self.self_stopped.remove(handle);
                self.user_interrupted.remove(handle);
                self.interrupted_sent.remove(handle);
            }
        } else if next_state == AgentPresenceState::Working
            && old_state == Some(AgentPresenceState::Done)
        {
            self.self_stopped.remove(handle);
            self.user_interrupted.remove(handle);
            self.interrupted_sent.remove(handle);
        } else {
            self.self_stopped.remove(handle);
            if !interrupted {
                self.interrupted_sent.remove(handle);
            }
        }
        // A working Agent reports every tool, which must not cut an
        // instruction off between its text and its Enter. An empty agy
        // composer is still Working, so that one paste is held on purpose.
        let hold = self
            .management_input_permits
            .get(handle)
            .is_some_and(ManagementInputPermit::holds_through_working);
        if !conversation || interrupted || asks || (!self.takes_message(handle) && !hold) {
            self.revoke_management_input(handle);
        }
        is_ready && !was_ready
    }

    pub fn retain_enabled(&mut self, enabled_agents: &[&str]) {
        self.entries
            .retain(|_, entry| enabled_agents.contains(&entry.agent_type.as_str()));
        self.mobile_steer_receipts
            .retain(|handle, _| self.entries.contains_key(handle));
        self.self_stopped
            .retain(|handle| self.entries.contains_key(handle));
        self.user_interrupted
            .retain(|handle| self.entries.contains_key(handle));
        self.interrupted_sent
            .retain(|handle| self.entries.contains_key(handle));
        self.management_tasks
            .retain(|handle| self.entries.contains_key(handle));
        self.management_input_permits.retain(|handle, permit| {
            let keep = self.entries.contains_key(handle) && permit.is_valid();
            if !keep {
                permit.revoke();
            }
            keep
        });
    }

    pub fn remove(&mut self, handle: &str) -> bool {
        self.management_tasks.remove(handle);
        self.revoke_management_input(handle);
        self.mobile_steer_receipts.remove(handle);
        self.self_stopped.remove(handle);
        self.user_interrupted.remove(handle);
        self.interrupted_sent.remove(handle);
        self.entries.remove(handle).is_some()
    }

    /// Marks the current interrupted `Done` epoch as caused by the Agent
    /// stopping on its own (provider error or empty error turn), unless the
    /// user sent Esc/Ctrl+C during this turn.
    pub(crate) fn mark_self_stopped(&mut self, handle: &str) {
        if self.user_interrupted.contains(handle) {
            return;
        }
        let eligible = self.entries.get(handle).is_some_and(|entry| {
            entry.state == AgentPresenceState::Done && entry.interrupted == Some(true)
        });
        if eligible {
            self.self_stopped.insert(handle.to_owned());
        }
    }

    pub(crate) fn clear_self_stopped(&mut self, handle: &str) {
        self.self_stopped.remove(handle);
    }

    /// Consumes the single automatic room send allowed during an interrupted
    /// epoch so follow-up messages wait until the next turn starts.
    pub(crate) fn note_interrupted_send(&mut self, handle: &str) {
        self.self_stopped.remove(handle);
        if self
            .entries
            .get(handle)
            .is_some_and(|entry| entry.interrupted == Some(true))
        {
            self.interrupted_sent.insert(handle.to_owned());
        }
    }

    pub(crate) fn interrupted_send_used(&self, handle: &str) -> bool {
        self.interrupted_sent.contains(handle)
            && self
                .entries
                .get(handle)
                .is_some_and(|entry| entry.interrupted == Some(true))
    }

    pub(crate) fn is_self_stopped(&self, handle: &str) -> bool {
        self.self_stopped.contains(handle)
            && self.entries.get(handle).is_some_and(|entry| {
                entry.state == AgentPresenceState::Done && entry.interrupted == Some(true)
            })
    }

    /// Records an explicit user interrupt so a follow-up error signal from
    /// that cancellation is never treated as the Agent stopping on its own.
    pub(crate) fn note_user_interrupt(&mut self, handle: &str) {
        self.self_stopped.remove(handle);
        if self.entries.contains_key(handle) {
            self.user_interrupted.insert(handle.to_owned());
        }
    }

    #[cfg(test)]
    pub fn test_began(&mut self, handle: &str, at: DateTime<Utc>) {
        self.entries.get_mut(handle).unwrap().state_started_at = at;
    }

    pub fn get(&self, handle: &str) -> Option<&AgentPresence> {
        self.entries.get(handle)
    }

    /// One remote instruction per verified idle epoch. A lost acknowledgement
    /// must not cause another paste/Enter into the same Agent.
    pub fn mobile_steer_available(&self, handle: &str) -> bool {
        let Some(entry) = self.entries.get(handle) else {
            return false;
        };
        let Some(conversation) = entry
            .conversation_id
            .as_deref()
            .filter(|id| !id.trim().is_empty())
        else {
            return false;
        };
        entry.state.accepts_injection()
            && entry.interrupted != Some(true)
            && !self
                .mobile_steer_receipts
                .get(handle)
                .is_some_and(|(id, at)| id == conversation && *at == entry.state_started_at)
    }

    /// Whether an instruction typed now reaches the Agent, also while it works.
    /// Never while it shows an approval or a question, which the text or its
    /// Enter could answer.
    pub(crate) fn takes_message(&self, handle: &str) -> bool {
        self.entries.get(handle).is_some_and(|entry| {
            let named = entry
                .conversation_id
                .as_deref()
                .is_some_and(|id| !id.trim().is_empty());
            let open = match entry.state {
                AgentPresenceState::Done => true,
                AgentPresenceState::Working => reads_while_working(&entry.agent_type),
                AgentPresenceState::Waiting | AgentPresenceState::Blocked => false,
            };
            named && open && entry.interrupted != Some(true)
        })
    }

    /// Whether the Terminal of the Agent shows something only a person answers.
    pub(crate) fn asks_the_user(&self, handle: &str) -> bool {
        self.entries.get(handle).is_some_and(|entry| {
            matches!(
                entry.state,
                AgentPresenceState::Waiting | AgentPresenceState::Blocked
            )
        })
    }

    /// The instruction was not one the user or a phone sent.
    pub(crate) fn forget_mobile_steer(&mut self, handle: &str) {
        self.mobile_steer_receipts.remove(handle);
    }

    /// Another instruction is being typed right now.
    pub(crate) fn management_input_pending(&self, handle: &str) -> bool {
        self.management_input_permits
            .get(handle)
            .is_some_and(ManagementInputPermit::is_valid)
    }

    pub fn record_mobile_steer(&mut self, handle: &str, conversation: String, at: DateTime<Utc>) {
        self.mobile_steer_receipts
            .insert(handle.to_string(), (conversation, at));
    }

    pub(crate) fn management_input_permit(
        &mut self,
        handle: &str,
    ) -> Option<ManagementInputPermit> {
        if !self.takes_message(handle) || self.management_input_pending(handle) {
            return None;
        }
        self.revoke_management_input(handle);
        let permit = ManagementInputPermit::new();
        self.management_input_permits
            .insert(handle.to_owned(), permit.clone());
        Some(permit)
    }

    /// One paste into an empty composer while background work keeps the
    /// Agent Working. A question, a new conversation, or an interrupt still
    /// revokes it.
    pub(crate) fn management_input_permit_for_idle_composer(
        &mut self,
        handle: &str,
    ) -> Option<ManagementInputPermit> {
        if self.management_input_pending(handle) {
            return None;
        }
        self.revoke_management_input(handle);
        let permit = ManagementInputPermit::holding_through_working();
        self.management_input_permits
            .insert(handle.to_owned(), permit.clone());
        Some(permit)
    }

    /// Generic Terminal input shares the revocable writer permit; never
    /// replace an admitted write while its acknowledgment is outstanding.
    pub(crate) fn terminal_management_input_permit(&mut self, handle: &str) -> Option<ManagementInputPermit> {
        if self.management_input_pending(handle) {
            return None;
        }
        self.revoke_management_input(handle);
        let permit = ManagementInputPermit::new();
        self.management_input_permits.insert(handle.to_owned(), permit.clone());
        Some(permit)
    }

    pub(crate) fn revoke_management_input(&mut self, handle: &str) {
        if let Some(permit) = self.management_input_permits.remove(handle) {
            permit.revoke();
        }
    }
    pub(crate) fn invalidate_management_input(&mut self, handle: &str) {
        self.revoke_management_input(handle);
        self.management_tasks.invalidate(handle);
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

impl Drop for AgentPresenceRegistry {
    fn drop(&mut self) {
        for permit in self.management_input_permits.values() {
            permit.revoke();
        }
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
    fn an_instruction_goes_to_a_working_agent_but_never_into_a_question() {
        use AgentPresenceState::{Blocked, Done, Waiting, Working};
        let seen = |agent: &str, state, conversation: &str| AgentPresence {
            agent_type: agent.into(),
            state,
            state_started_at: Utc::now(),
            updated_at: Utc::now(),
            prompt: String::new(),
            tool_name: None,
            tool_input: None,
            last_assistant_message: None,
            interrupted: None,
            context: AgentContextOverview::default(),
            conversation_id: Some(conversation.into()),
        };
        let mut registry = AgentPresenceRegistry::default();
        for (agent, state, takes) in [
            ("claude", Working, true),
            ("claude", Done, true),
            ("claude", Waiting, false),
            ("claude", Blocked, false),
            // It may not keep what is typed while it works.
            ("agy", Working, false),
            ("agy", Done, true),
            ("something", Working, false),
        ] {
            registry.update_full("t1", seen(agent, state, "one"));
            assert_eq!(registry.takes_message("t1"), takes, "{agent} {state:?}");
        }
        registry.update_full("t1", seen("claude", Working, "one"));
        let permit = registry.management_input_permit("t1").unwrap();
        assert!(registry.management_input_permit("t1").is_none());
        // The next tool, and the end of the turn, change nothing.
        registry.update_full("t1", seen("claude", Working, "one"));
        registry.update_full("t1", seen("claude", Done, "one"));
        assert!(permit.is_valid());
        registry.update_full("t1", seen("claude", Waiting, "one"));
        assert!(!permit.is_valid());
        registry.update_full("t1", seen("claude", Working, "one"));
        let permit = registry.management_input_permit("t1").unwrap();
        registry.update_full("t1", seen("claude", Working, "two"));
        assert!(!permit.is_valid());
    }

    #[test]
    fn an_empty_composer_paste_survives_background_work_and_stops_for_a_question() {
        use AgentPresenceState::{Waiting, Working};
        let seen = |state, conversation: &str| AgentPresence {
            agent_type: "agy".into(),
            state,
            state_started_at: Utc::now(),
            updated_at: Utc::now(),
            prompt: String::new(),
            tool_name: None,
            tool_input: None,
            last_assistant_message: None,
            interrupted: None,
            context: AgentContextOverview::default(),
            conversation_id: Some(conversation.into()),
        };
        let mut registry = AgentPresenceRegistry::default();
        registry.update_full("t1", seen(Working, "one"));
        assert!(registry.management_input_permit("t1").is_none());
        let permit = registry
            .management_input_permit_for_idle_composer("t1")
            .unwrap();
        assert!(registry.management_input_permit_for_idle_composer("t1").is_none());
        registry.update_full("t1", seen(Working, "one"));
        assert!(permit.is_valid());
        registry.update_full("t1", seen(Waiting, "one"));
        assert!(!permit.is_valid());
        registry.update_full("t1", seen(Working, "one"));
        let permit = registry
            .management_input_permit_for_idle_composer("t1")
            .unwrap();
        registry.update_full("t1", seen(Working, "two"));
        assert!(!permit.is_valid());
    }

    #[test]
    fn self_stopped_clears_on_send_new_turn_or_user_interrupt() {
        use AgentPresenceState::{Done, Working};
        let seen = |state, interrupted, conversation: &str| AgentPresence {
            agent_type: "devin".into(),
            state,
            state_started_at: Utc::now(),
            updated_at: Utc::now(),
            prompt: String::new(),
            tool_name: None,
            tool_input: None,
            last_assistant_message: None,
            interrupted,
            context: AgentContextOverview::default(),
            conversation_id: Some(conversation.into()),
        };
        let mut registry = AgentPresenceRegistry::default();
        registry.update_full("t1", seen(Working, None, "one"));
        registry.update_full("t1", seen(Done, Some(true), "one"));
        registry.mark_self_stopped("t1");
        assert!(registry.is_self_stopped("t1"));

        // Duplicate interrupted Done keeps self_stopped; explicit clear removes it.
        registry.update_full("t1", seen(Done, Some(true), "one"));
        assert!(registry.is_self_stopped("t1"));
        registry.clear_self_stopped("t1");
        assert!(!registry.is_self_stopped("t1"));

        // User interrupt during Working survives intermediate Working updates
        // and prevents a follow-up error signal from marking self_stopped.
        registry.update_full("t1", seen(Working, None, "one"));
        registry.note_user_interrupt("t1");
        registry.update_full("t1", seen(Working, None, "one"));
        registry.update_full("t1", seen(Done, Some(true), "one"));
        registry.mark_self_stopped("t1");
        assert!(!registry.is_self_stopped("t1"));

        // A new turn starting from Done clears user_interrupted.
        registry.update_full("t1", seen(Working, None, "one"));
        registry.update_full("t1", seen(Done, Some(true), "one"));
        registry.mark_self_stopped("t1");
        assert!(registry.is_self_stopped("t1"));

        // Normal Done, conversation switch, and remove clear self_stopped.
        registry.update_full("t1", seen(Done, None, "one"));
        assert!(!registry.is_self_stopped("t1"));
        registry.update_full("t1", seen(Done, Some(true), "one"));
        registry.mark_self_stopped("t1");
        registry.update_full("t1", seen(Done, Some(true), "two"));
        assert!(!registry.is_self_stopped("t1"));
        registry.mark_self_stopped("t1");
        assert!(registry.remove("t1"));
        assert!(!registry.is_self_stopped("t1"));

        // interrupted_sent consumes one send per interrupted epoch and clears on next turn.
        registry.update_full("t1", seen(Working, None, "one"));
        registry.update_full("t1", seen(Done, Some(true), "one"));
        assert!(!registry.interrupted_send_used("t1"));
        registry.note_interrupted_send("t1");
        assert!(registry.interrupted_send_used("t1"));
        registry.update_full("t1", seen(Done, Some(true), "one"));
        assert!(registry.interrupted_send_used("t1"));
        registry.update_full("t1", seen(Working, None, "one"));
        assert!(!registry.interrupted_send_used("t1"));
        registry.update_full("t1", seen(Done, Some(true), "one"));
        assert!(!registry.interrupted_send_used("t1"));
        registry.note_interrupted_send("t1");
        registry.update_full("t1", seen(Done, None, "one"));
        assert!(!registry.interrupted_send_used("t1"));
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
