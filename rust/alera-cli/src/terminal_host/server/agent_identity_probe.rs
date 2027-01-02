//! Decides when to look for Agent processes below the terminal shells.
//!
//! There is no standing timer. A sweep runs shortly after input that could have
//! started or ended a program, or when a client lists terminals and the last
//! look is old, and never while nobody is listing them.

use std::time::{Duration, Instant};

#[cfg(test)]
use serde_json::json;

use super::{ServerActor, ServerCommand};
use crate::terminal_host::resources::{
    observe_session_agents, ObservedSessionAgent, SessionShellRoot,
};

/// Longer than the slowest inventory poll of the native desktop client (15s).
const INTERESTED_CLIENT_WINDOW: Duration = Duration::from_secs(60);
const LISTING_MAX_AGE: Duration = Duration::from_secs(10);
/// How long a submitted command is watched, which covers a slow CLI start.
const WATCH_WINDOW: Duration = Duration::from_secs(8);
const WATCH_FIRST_DELAY: Duration = Duration::from_millis(800);
const WATCH_INTERVAL: Duration = Duration::from_secs(2);

#[derive(Default)]
pub(super) struct AgentIdentityProbe {
    pub(super) peer_starts: std::collections::HashMap<(String, u64), super::peer_startup::Pending>,
    last_request: Option<Instant>,
    last_sweep: Option<Instant>,
    watch_until: Option<Instant>,
    /// A sweep is scheduled or running, so there is never more than one.
    pending: bool,
}

/// Enter, Ctrl+C and Ctrl+D are what start or end a program in a shell.
pub(super) fn agent_identity_may_change(input: &[u8]) -> bool {
    input
        .iter()
        .any(|byte| matches!(byte, b'\r' | b'\n' | 0x03 | 0x04))
}

impl ServerActor {
    pub(super) fn note_agent_identity_request(&mut self) {
        let probe = &mut self.agent_identity_probe;
        probe.last_request = Some(Instant::now());
        if probe
            .last_sweep
            .is_none_or(|at| at.elapsed() >= LISTING_MAX_AGE)
        {
            self.schedule_agent_identity_probe(Duration::ZERO);
        }
    }

    pub(super) fn watch_agent_identity(&mut self) {
        let probe = &mut self.agent_identity_probe;
        if probe
            .last_request
            .is_none_or(|at| at.elapsed() > INTERESTED_CLIENT_WINDOW)
        {
            return;
        }
        probe.watch_until = Some(Instant::now() + WATCH_WINDOW);
        self.schedule_agent_identity_probe(WATCH_FIRST_DELAY);
    }

    /// Looks whether or not a client lists terminals.
    pub(super) fn look_for_resumed_agent(&mut self) {
        self.agent_identity_probe.watch_until = Some(Instant::now() + WATCH_WINDOW);
        self.schedule_agent_identity_probe(Duration::ZERO);
    }

    fn schedule_agent_identity_probe(&mut self, delay: Duration) {
        if self.agent_identity_probe.pending
            || !self
                .sessions
                .values()
                .any(|session| session.shell().is_some())
        {
            return;
        }
        self.agent_identity_probe.pending = true;
        let inbox = self.inbox.clone();
        tokio::spawn(async move {
            tokio::time::sleep(delay).await;
            let _ = inbox.send(ServerCommand::AgentIdentityProbeTick);
        });
    }

    pub(super) fn handle_agent_identity_probe_tick(&mut self) {
        let roots: Vec<_> = self
            .sessions
            .values()
            .filter_map(|session| {
                Some(SessionShellRoot {
                    session_id: session.id.clone(),
                    instance_id: session.instance_id(),
                    shell: session.shell()?,
                })
            })
            .collect();
        let inbox = self.inbox.clone();
        tokio::spawn(async move {
            let observed = tokio::task::spawn_blocking(move || observe_session_agents(roots))
                .await
                .unwrap_or_default();
            let _ = inbox.send(ServerCommand::AgentIdentityProbeReady { observed });
        });
    }

    pub(super) fn handle_agent_identity_probe_ready(
        &mut self,
        observed: Vec<ObservedSessionAgent>,
    ) {
        let now = Instant::now();
        self.agent_identity_probe.pending = false;
        self.agent_identity_probe.last_sweep = Some(now);
        let mut changed = false;
        for item in observed {
            // The session may have been restarted while the sweep ran.
            let Some(session) = self
                .sessions
                .get_mut(&item.session_id)
                .filter(|session| session.instance_id() == item.instance_id)
            else {
                continue;
            };
            if session.agent_identity.detected.is_some()
                && session.agent_identity.detected != item.agent
            {
                if session.agent_identity.first_message_sent
                    && session.agent_identity.first_message_start.is_some()
                {
                    self.agent_presence
                        .revoke_management_input(&item.session_id);
                }
                session.agent_identity.first_message_start = None;
                session.agent_identity.departures += 1;
            }
            changed |= session.agent_identity.detected != item.agent;
            session.agent_identity.detected = item.agent;
        }
        if changed {
            // Broadcast to local, mobile, and web clients so recovered Agents appear everywhere.
            self.broadcast_agent_presence_changed();
            self.look_at_rooms();
        }
        if self
            .agent_identity_probe
            .watch_until
            .is_some_and(|until| until > now)
        {
            self.schedule_agent_identity_probe(WATCH_INTERVAL);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::super::actor_test_harness::{local_client, test_actor};
    use super::*;
    use crate::terminal_host::client::ClientHandle;
    use crate::terminal_host::orchestration::agent_presence::AgentPresenceState;
    use crate::terminal_host::session::Session;

    fn observed(instance_id: u64, agent: Option<&'static str>) -> Vec<ObservedSessionAgent> {
        vec![ObservedSessionAgent {
            session_id: "s".into(),
            instance_id,
            agent,
        }]
    }

    #[test]
    fn only_input_that_can_start_or_end_a_program_is_watched() {
        for input in [&b"claude\r"[..], b"\n", b"\x03", b"\x04"] {
            assert!(agent_identity_may_change(input));
        }
        assert!(!agent_identity_may_change(b"claude"));
        assert!(!agent_identity_may_change(b"\x1b[A"));
    }

    #[tokio::test]
    async fn display_identity_prefers_process_then_hook_then_launch() {
        let dir = tempfile::tempdir().unwrap();
        let (client, mut events) = ClientHandle::test_channels();
        let (mobile, mut mobile_events) = ClientHandle::test_channels();
        let mut actor = test_actor(
            &dir,
            HashMap::from([
                (1, local_client(client)),
                (
                    2,
                    super::super::actor_test_harness::mobile_client(mobile, "phone"),
                ),
            ]),
            HashMap::new(),
        )
        .await;
        let session = Session::driver_test_stub("s", 80, 24);
        let instance = session.instance_id();
        actor.sessions.insert("s".into(), session);
        let row =
            |actor: &ServerActor| actor.orchestration_terminals(&json!({}))["items"][0].clone();
        assert!(row(&actor)["displayAgentType"].is_null());

        actor.sessions.get_mut("s").unwrap().agent_identity.declared = Some("claude".into());
        assert_eq!(row(&actor)["displayAgentType"], "claude");
        assert!(row(&actor)["agentType"].is_null());
        assert_eq!(actor.active_agent_count(), 0);

        actor
            .agent_presence
            .update("s", "codex".into(), AgentPresenceState::Done);
        assert_eq!(row(&actor)["displayAgentType"], "codex");

        actor.handle_agent_identity_probe_ready(observed(instance, Some("grok")));
        assert_eq!(row(&actor)["displayAgentType"], "grok");
        assert_eq!(row(&actor)["agentType"], "codex");
        assert!(events.try_recv().is_ok());
        assert!(mobile_events.try_recv().is_ok());

        // Neither an unchanged sweep nor one of a replaced PTY announces.
        actor.handle_agent_identity_probe_ready(observed(instance, Some("grok")));
        actor.handle_agent_identity_probe_ready(observed(instance + 1, Some("pi")));
        assert_eq!(row(&actor)["displayAgentType"], "grok");
        assert!(events.try_recv().is_err());
        assert!(mobile_events.try_recv().is_err());

        actor.sessions.get_mut("s").unwrap().handle_exit(0);
        assert!(row(&actor)["displayAgentType"].is_null());
    }
}
