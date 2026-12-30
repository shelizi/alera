//! Claude Code runs no hook when the user stops a turn or refuses a tool call,
//! which would leave its tab at work, or waiting for an answer, forever. Its
//! terminal title is no signal: it looks idle also while an approval is open,
//! and a message typed then would answer it. Only the conversation it writes
//! tells the two apart, so that is read shortly after somebody pressed a key.
use super::{ServerActor, ServerCommand};
use crate::agent_status::AgentHookEvent;
use crate::terminal_host::orchestration::agent_presence::AgentPresenceState;
use chrono::{DateTime, TimeDelta, Utc};
use serde_json::json;
use std::collections::HashMap;
use std::time::Duration;

const LOOK_AFTER: Duration = Duration::from_millis(1500);
/// Claude may still be writing at the first look.
const LOOKS: u8 = 3;
/// Hooks of the same moment may arrive after the line was written.
const TOLERANCE: TimeDelta = TimeDelta::seconds(2);
const INTERRUPTED: &str = "[Request interrupted by user";

/// Where the conversation of each running Claude is, as its hooks said.
#[derive(Default)]
pub(super) struct ClaudeInterrupts {
    seen: HashMap<String, Conversation>,
}

struct Conversation {
    native: String,
    transcript: String,
    looks: u8,
    scheduled: bool,
}

/// Esc in its plain and its extended form, and Ctrl+C. Arrow keys and the
/// mouse begin with the same byte.
pub(super) fn stops_a_turn(input: &[u8]) -> bool {
    matches!(input, b"\x1b" | b"\x1b\x1b") || input.starts_with(b"\x1b[27") || input.contains(&3)
}

impl ServerActor {
    pub(super) fn note_claude_conversation(&mut self, event: &AgentHookEvent) {
        if event.agent_type != "claude" {
            return;
        }
        let (Some(native), Some(transcript)) = (
            event.payload["session_id"].as_str(),
            event.payload["transcript_path"].as_str(),
        ) else {
            return;
        };
        let (sessions, seen) = (&self.sessions, &mut self.claude_interrupts.seen);
        seen.retain(|session, _| sessions.contains_key(session));
        let known = seen
            .entry(event.terminal_session_id.clone())
            .or_insert_with(|| Conversation {
                native: String::new(),
                transcript: String::new(),
                looks: 0,
                scheduled: false,
            });
        known.native = native.to_owned();
        known.transcript = transcript.to_owned();
    }

    /// Any key can refuse what Claude asks. While it works only few stop it.
    pub(super) fn watch_claude_interrupt(&mut self, session: &str, input: &[u8]) {
        if self.claude_turn_since(session).is_none()
            || !stops_a_turn(input) && !self.agent_presence.asks_the_user(session)
        {
            return;
        }
        if let Some(known) = self.claude_interrupts.seen.get_mut(session) {
            known.looks = LOOKS;
            if !std::mem::replace(&mut known.scheduled, true) {
                self.look_at_claude_later(session);
            }
        }
    }

    fn look_at_claude_later(&self, session: &str) {
        let (inbox, session) = (self.inbox.clone(), session.to_owned());
        tokio::spawn(async move {
            tokio::time::sleep(LOOK_AFTER).await;
            let _ = inbox.send(ServerCommand::ClaudeInterruptTick(session));
        });
    }

    /// When the open turn last said something. None without one.
    fn claude_turn_since(&self, session: &str) -> Option<DateTime<Utc>> {
        let seen = self.agent_presence.get(session)?;
        (seen.agent_type == "claude" && seen.state != AgentPresenceState::Done)
            .then_some(seen.updated_at)
    }

    pub(super) fn handle_claude_interrupt_tick(&mut self, session: String) {
        let since = self.claude_turn_since(&session);
        let Some(known) = self.claude_interrupts.seen.get_mut(&session) else {
            return;
        };
        known.scheduled = false;
        let (Some(since), Some(live)) = (since, self.sessions.get(&session)) else {
            return;
        };
        if known.looks == 0 || !live.running() {
            return;
        }
        known.looks -= 1;
        known.scheduled = true;
        let event = AgentHookEvent {
            terminal_session_id: session,
            workspace_id: live.workspace_id.clone(),
            tab_id: live.tab_id.clone(),
            agent_type: "claude".into(),
            event_name: Some("Interrupt".into()),
            payload: json!({"hook_event_name":"Interrupt","session_id":known.native,
                "transcript_path":known.transcript}),
        };
        let (instance, store, inbox) = (
            live.instance_id(),
            self.runtime_store.clone(),
            self.inbox.clone(),
        );
        tokio::spawn(async move {
            let last = super::agent_context_transcript::latest_message(&store, &event).await;
            let interrupted = last.is_some_and(|last| {
                last.role == "user"
                    && last.text.starts_with(INTERRUPTED)
                    && last
                        .timestamp
                        .and_then(|at| DateTime::parse_from_rfc3339(&at).ok())
                        .is_some_and(|at| at >= since - TOLERANCE)
            });
            let _ = inbox.send(ServerCommand::ClaudeInterruptRead {
                event,
                instance,
                since,
                interrupted,
            });
        });
    }

    pub(super) async fn handle_claude_interrupt_read(
        &mut self,
        event: AgentHookEvent,
        instance: u64,
        since: DateTime<Utc>,
        interrupted: bool,
    ) {
        let session = event.terminal_session_id.as_str();
        let same = self
            .sessions
            .get(session)
            .is_some_and(|live| live.running() && live.instance_id() == instance);
        // It said something in the meantime, so what was read is out of date.
        let current = self.claude_turn_since(session) == Some(since);
        let Some(known) = self.claude_interrupts.seen.get_mut(session) else {
            return;
        };
        known.scheduled = false;
        if !same {
            return;
        }
        if interrupted && current {
            known.looks = 0;
            self.handle_agent_hook_event(event).await;
        } else if known.looks > 0 {
            known.scheduled = true;
            self.look_at_claude_later(session);
        }
    }
}

#[cfg(test)]
#[path = "claude_interrupt_tests.rs"]
mod tests;
