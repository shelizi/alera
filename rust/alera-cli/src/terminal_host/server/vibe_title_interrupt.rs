//! Vibe runs no hook when the user stops a turn with Esc, which would leave
//! the tab working forever. Its terminal title is the only signal: `>> ` leads
//! it during a turn, `? ` while an approval waits, and neither once idle.
use std::time::Duration;

use serde_json::json;

use crate::agent_status::AgentHookEvent;
use crate::terminal_host::orchestration::agent_presence::AgentPresenceState;

use super::{deferred_admission, ServerActor, ServerCommand};

/// Vibe waits for its `post_agent` hook before the title goes idle, so this
/// only covers events still queued in the host.
const SETTLE_DELAY: Duration = Duration::from_millis(1500);

pub(super) fn is_busy_title(title: Option<&str>) -> bool {
    title.is_some_and(|title| title.starts_with(">> ") || title.starts_with("? "))
}

impl ServerActor {
    /// Called for a title that just left its busy form.
    pub(super) fn watch_vibe_interrupt(&self, session_id: &str) {
        let (Some(session), true) = (
            self.sessions.get(session_id),
            self.vibe_turn_is_open(session_id),
        ) else {
            return;
        };
        let instance_id = session.instance_id();
        let inbox = self.inbox.clone();
        let tick_session_id = session_id.to_owned();
        if let Err(error) = self.deferred_admission.schedule_delayed(
            SETTLE_DELAY,
            deferred_admission::DeferredRequestClass::Maintenance,
            "terminal.vibeInterrupt",
            None,
            async move {
                let _ = inbox.send(ServerCommand::VibeInterruptTick {
                    session_id: tick_session_id,
                    instance_id,
                });
            },
        ) {
            tracing::warn!(
                session_id,
                error = %error.wire_message(),
                "Vibe interrupt check was not admitted"
            );
        }
    }

    pub(super) async fn handle_vibe_interrupt_tick(&mut self, session_id: String, instance_id: u64) {
        let Some(session) = self.sessions.get(&session_id) else {
            return;
        };
        if session.instance_id() != instance_id
            || !session.running()
            || is_busy_title(session.runtime_title())
            || !self.vibe_turn_is_open(&session_id)
        {
            return;
        }
        let event = AgentHookEvent {
            terminal_session_id: session_id,
            workspace_id: session.workspace_id.clone(),
            tab_id: session.tab_id.clone(),
            agent_type: "vibe".into(),
            event_name: Some("notification".into()),
            payload: json!({"notification_type": "turn_interrupted"}),
        };
        self.handle_agent_hook_event(event).await;
    }

    fn vibe_turn_is_open(&self, session_id: &str) -> bool {
        self.agent_presence.get(session_id).is_some_and(|presence| {
            presence.agent_type == "vibe"
                && matches!(
                    presence.state,
                    AgentPresenceState::Working | AgentPresenceState::Waiting
                )
        })
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use alera_core::runtime::WorkspaceTabRecord;

    use super::*;
    use crate::terminal_host::server::actor_test_harness::test_actor;
    use crate::terminal_host::session::Session;

    const NATIVE: &str = "550e8400-e29b-41d4-a716-446655440031";

    fn hook(name: &str, payload: serde_json::Value) -> AgentHookEvent {
        AgentHookEvent {
            terminal_session_id: "recipient".into(),
            workspace_id: "workspace".into(),
            tab_id: "tab-recipient".into(),
            agent_type: "vibe".into(),
            event_name: Some(name.into()),
            payload,
        }
    }

    async fn working_actor(dir: &tempfile::TempDir) -> (ServerActor, u64) {
        let session = Session::driver_test_stub("recipient", 80, 24);
        let instance = session.instance_id();
        let mut actor = test_actor(
            dir,
            HashMap::new(),
            HashMap::from([("recipient".into(), session)]),
        )
        .await;
        actor
            .runtime_store
            .set_metadata("settings.agents.agentStatusHooks", r#"{"vibe":true}"#)
            .await
            .unwrap();
        let now = chrono::Utc::now();
        let mut tab = WorkspaceTabRecord {
            id: "tab-recipient".into(),
            workspace_id: "workspace".into(),
            kind: "terminal".into(),
            title: "Vibe".into(),
            created_at: now,
            updated_at: now,
            payload: json!({"agentType":"vibe","terminalSessionId":"recipient"}),
        };
        super::super::agent_title_state::initialize(&mut tab, "");
        actor.runtime_store.upsert_workspace_tab(tab).await.unwrap();
        actor
            .handle_agent_hook_event(hook(
                "pre_agent",
                json!({"session_id": NATIVE, "prompt": "ship it"}),
            ))
            .await;
        title(&mut actor, ">> Vibe").await;
        (actor, instance)
    }

    async fn title(actor: &mut ServerActor, title: &str) {
        let bytes = format!("\x1b]0;{title}\x07").into_bytes();
        actor.handle_pty_output("recipient".into(), bytes).await;
    }

    fn state(actor: &ServerActor) -> (AgentPresenceState, Option<bool>) {
        let presence = actor.agent_presence.get("recipient").unwrap();
        (presence.state, presence.interrupted)
    }

    #[tokio::test]
    async fn a_title_that_stays_idle_ends_the_turn_as_interrupted() {
        let dir = tempfile::tempdir().unwrap();
        let (mut actor, instance) = working_actor(&dir).await;
        actor.handle_vibe_interrupt_tick("recipient".into(), instance).await;
        assert_eq!(state(&actor), (AgentPresenceState::Working, None));

        title(&mut actor, "Vibe").await;
        assert_eq!(state(&actor), (AgentPresenceState::Working, None));
        actor.handle_vibe_interrupt_tick("recipient".into(), instance + 1).await;
        assert_eq!(state(&actor), (AgentPresenceState::Working, None));
        actor.handle_vibe_interrupt_tick("recipient".into(), instance).await;
        assert_eq!(state(&actor), (AgentPresenceState::Done, Some(true)));

        let tab = actor
            .runtime_store
            .find_workspace_tab("tab-recipient")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            super::super::terminal_startup_commands::provider_resume_id(&tab),
            Some(("vibe", NATIVE.to_owned()))
        );
    }

    #[tokio::test]
    async fn a_new_prompt_or_a_finished_turn_is_not_interrupted() {
        let dir = tempfile::tempdir().unwrap();
        let (mut actor, instance) = working_actor(&dir).await;
        title(&mut actor, "Vibe").await;
        title(&mut actor, ">> Vibe").await;
        actor.handle_vibe_interrupt_tick("recipient".into(), instance).await;
        assert_eq!(state(&actor), (AgentPresenceState::Working, None));

        title(&mut actor, "Vibe").await;
        actor
            .handle_agent_hook_event(hook(
                "post_agent",
                json!({"session_id": NATIVE, "response_text": "shipped"}),
            ))
            .await;
        actor.handle_vibe_interrupt_tick("recipient".into(), instance).await;
        assert_eq!(state(&actor), (AgentPresenceState::Done, None));
    }
}
