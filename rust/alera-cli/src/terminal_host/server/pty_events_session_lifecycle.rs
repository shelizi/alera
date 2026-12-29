use super::terminal_startup_commands::{
    auto_closes_on_success, provider_resume_id, user_agent_recovery_allowed, uses_exact_local_terminal_recovery,
};
use super::*;

impl ServerActor {
    pub(super) async fn handle_session_exit(&mut self, session_id: String, exit_code: i32) {
        self.disarm_terminal_pulse(&session_id);
        self.queue_terminal_exit_push(&session_id, Some(exit_code))
            .await;
        let reason = format!("terminal exited with code {exit_code}");
        let keep_failed_setup =
            exit_code != 0 && self.should_keep_failed_setup_terminal(&session_id).await;
        let keep_failed_spawn = self.should_keep_failed_owned_spawn(&session_id).await;
        // A failed provider resume is not permission to destroy the durable
        // conversation ID; preserve the tab until the user closes it.
        let keep_resumable_agent = if let Some(tab_id) = self
            .sessions
            .get(&session_id)
            .map(|session| session.tab_id.clone())
        {
            self.runtime_store
                .find_workspace_tab(&tab_id)
                .await
                .ok()
                .flatten()
                .is_some_and(|tab| {
                    (provider_resume_id(&tab).is_some() && user_agent_recovery_allowed(&tab))
                        || uses_exact_local_terminal_recovery(&tab)
                })
        } else {
            false
        };
        self.cleanup_orchestration_for_closed_session(&session_id, &reason)
            .await;
        let keep_failed_spawn =
            keep_failed_spawn && self.make_failed_owned_spawn_inert(&session_id).await;
        let keep_terminal = keep_failed_setup || keep_failed_spawn || keep_resumable_agent;
        self.flush_all_output(&session_id);
        let broadcast = self.sessions.get_mut(&session_id).and_then(|session| {
            let payload = session.handle_exit(exit_code)?;
            let clients: Vec<u64> = session.clients.iter().copied().collect();
            Some((event("exit", payload), clients))
        });
        if let Some((frame, clients)) = broadcast {
            self.broadcast(&clients, frame);
            // Only a real event from the original in-memory PTY may write
            // durable exit evidence. A missing Session after Host crash
            // must never be interpreted as an observed normal exit.
            if let Some(session) = self.sessions.get(&session_id) {
                let tab_id = session.tab_id.clone();
                let workspace_id = session.workspace_id.clone();
                let token = super::terminal_tab_transfer::pty_instance_token(session.instance_id());
                if let Err(error) = self
                    .runtime_store
                    .record_transferred_terminal_exit(
                        &tab_id,
                        &session_id,
                        &workspace_id,
                        &token,
                        exit_code,
                    )
                    .await
                {
                    tracing::error!(
                        session_id,
                        tab_id,
                        "failed to persist original transferred PTY exit evidence: {error}"
                    );
                }
            }
            if keep_terminal {
                self.immediate_checkpoint(&session_id).await;
            } else {
                match self.remove_terminal_session_tab(&session_id).await {
                    Ok(true) => {}
                    Ok(false) => self.immediate_checkpoint(&session_id).await,
                    Err(error) => {
                        tracing::error!(
                            "failed to remove tab for exited terminal {session_id}: {}",
                            error.wire_message()
                        );
                        self.immediate_checkpoint(&session_id).await;
                    }
                }
            }
        }
        self.schedule_shutdown_if_idle();
    }

    async fn should_keep_failed_setup_terminal(&self, session_id: &str) -> bool {
        let Some(tab_id) = self
            .sessions
            .get(session_id)
            .map(|session| session.tab_id.as_str())
        else {
            return false;
        };
        match self.runtime_store.find_workspace_tab(tab_id).await {
            Ok(Some(tab)) => auto_closes_on_success(&tab),
            Ok(None) => false,
            Err(error) => {
                tracing::error!("failed to inspect setup terminal {tab_id} after exit: {error}");
                true
            }
        }
    }

    pub(super) async fn remove_terminal_session_tab(
        &mut self,
        session_id: &str,
    ) -> HostResult<bool> {
        self.disarm_terminal_pulse(session_id);
        let metadata = self
            .sessions
            .get(session_id)
            .map(|session| (session.workspace_id.clone(), session.tab_id.clone()));
        let Some((workspace_id, tab_id)) = metadata else {
            return Ok(false);
        };
        let stored_tab = self
            .runtime_store
            .find_workspace_tab(&tab_id)
            .await
            .map_err(|error| HostError::state(error.to_string()))?;
        let Some(tab) = stored_tab else {
            return Ok(false);
        };
        // This generic exit/terminate handler is *not* an authorized
        // transferred-Tab removal. Preserve the original persisted receipt
        // even after the PTY exits or the Host loses its live generation.
        // The caller must use the guarded tab.remove / future verified
        // process-generation retirement contract instead.
        if super::terminal_tab_transfer::has_transfer_recovery_evidence(&tab) {
            tracing::info!(
                session_id,
                tab_id,
                "retaining transferred Terminal Tab after PTY exit/terminate until explicit recovery"
            );
            return Ok(false);
        }
        self.runtime_store
            .remove_workspace_tab(&tab_id)
            .await
            .map_err(|error| HostError::state(error.to_string()))?;
        if let Err(error) = self
            .runtime_store
            .record_workspace_activity(&workspace_id, chrono::Utc::now())
            .await
        {
            tracing::error!("failed to record activity for workspace {workspace_id}: {error}");
        }
        self.flush_all_output(session_id);
        if let Some(mut session) = self.sessions.remove(session_id) {
            session
                .terminate(true, &self.history, self.config.scrollback_bytes as usize)
                .await;
        }
        self.broadcast_workspace_tabs_changed(Some(&workspace_id));
        self.broadcast_authenticated(event("workspaceActivityChanged", json!({})));
        Ok(true)
    }

    pub(super) async fn cleanup_orchestration_for_closed_session(
        &mut self,
        session_id: &str,
        reason: &str,
    ) {
        self.session_names.forget(session_id);
        self.lose_bot_worker(session_id, reason).await;
        self.cleanup_orchestration_for_ended_agent(session_id, reason)
            .await;
    }

    /// The Agent is gone, but its Terminal may stay open.
    pub(super) async fn cleanup_orchestration_for_ended_agent(
        &mut self,
        session_id: &str,
        reason: &str,
    ) {
        self.fail_unsent_worker_messages(
            session_id,
            "Not sent: the Agent ended before it could be delivered.",
            "The Agent ended while it was sent.",
        )
        .await;
        // Revoke UI command authority as soon as this PTY is no longer live,
        // including a retained transferred Tab whose record must survive.
        let had_mcp = self.mcp_ui.connection_status(session_id, true) != "unknown";
        self.mcp_ui.revoke(session_id);
        if had_mcp {
            self.broadcast_builtin_mcp_changed();
        }
        if self.agent_presence.remove(session_id) {
            self.broadcast_agent_presence_changes(vec![json!({
                "terminalSessionId": session_id,
                "removed": true,
            })]);
        }
        self.forget_push_session(session_id);
        self.orchestration_output_activity.remove(session_id);
        self.orchestration_delivery_in_flight.remove(session_id);
        self.orchestration_delivery_backpressured.remove(session_id);
        self.fail_active_dispatch_for_closed_session(session_id, reason)
            .await;
    }
}

#[cfg(test)]
mod fault_isolation_tests {
    use super::*;
    use crate::terminal_host::orchestration::agent_presence::AgentPresenceState;
    use crate::terminal_host::server::actor_test_harness::test_actor;
    use crate::terminal_host::session::PtyEvent;

    #[tokio::test]
    async fn deferred_enter_does_not_release_replacement_session_delivery() {
        let dir = tempfile::tempdir().unwrap();
        let old = Session::driver_test_stub("same", 80, 24);
        let old_instance = old.instance_id();
        let mut replacement = Session::driver_test_stub("same", 80, 24);
        let new_instance = replacement.instance_id();
        assert_ne!(old_instance, new_instance);
        let mut capture = replacement.capture_test_write_receipts();
        let mut actor = test_actor(
            &dir,
            HashMap::new(),
            HashMap::from([("same".to_string(), replacement)]),
        )
        .await;
        actor.orchestration_delivery_in_flight.insert("same".into());
        actor
            .agent_presence
            .update("same", "codex".into(), AgentPresenceState::Done);

        actor
            .handle_orchestration_deferred_enter(
                "same".into(),
                old_instance,
                vec!["old-message".into()],
                true,
            )
            .await;
        assert!(actor.orchestration_delivery_in_flight.contains("same"));
        assert!(actor.agent_presence.is_injection_ready("same"));
        assert!(capture().is_none(), "old Enter must not reach the new PTY");

        actor
            .handle_orchestration_deferred_enter(
                "same".into(),
                new_instance,
                vec!["new-message".into()],
                true,
            )
            .await;
        let (completion, bytes, deferred) = capture().expect("new instance can submit");
        assert!(matches!(
            completion,
            crate::terminal_host::session::PtyWriteCompletion::OrchestrationEnter {
                session_instance_id, message_ids
            } if session_instance_id == new_instance && message_ids == vec!["new-message".to_string()]
        ));
        assert_eq!(
            bytes,
            crate::terminal_host::orchestration::agent_prompt_injection::AGENT_PROMPT_SUBMIT
        );
        assert!(deferred.is_empty());
        assert!(actor.orchestration_delivery_in_flight.contains("same"));

        actor.sessions.remove("same");
        actor
            .handle_orchestration_deferred_enter(
                "same".into(),
                old_instance,
                vec!["old-message".into()],
                true,
            )
            .await;
        assert!(!actor.orchestration_delivery_in_flight.contains("same"));
        assert!(capture().is_none());
    }

    #[tokio::test]
    async fn crashing_pty_does_not_stop_another_terminal_session() {
        let dir = tempfile::tempdir().unwrap();
        let mut actor = test_actor(
            &dir,
            HashMap::new(),
            HashMap::from([
                (
                    "broken".to_string(),
                    Session::driver_test_stub("broken", 80, 24),
                ),
                (
                    "healthy".to_string(),
                    Session::driver_test_stub("healthy", 80, 24),
                ),
            ]),
        )
        .await;

        actor
            .agent_presence
            .update("broken", "codex".into(), AgentPresenceState::Done);
        actor
            .agent_presence
            .update("healthy", "claude".into(), AgentPresenceState::Done);
        assert!(actor.agent_presence.is_injection_ready("broken"));
        assert!(actor.agent_presence.is_injection_ready("healthy"));

        // A broken reader and a failed shell are local to the original PTY.
        actor
            .handle_pty_event("broken".to_string(), PtyEvent::Error("pipe closed".into()))
            .await;
        actor
            .handle_pty_event("broken".to_string(), PtyEvent::Exit(-1))
            .await;
        assert!(!actor.sessions["broken"].running());
        assert!(actor.sessions["healthy"].running());
        assert!(actor.agent_presence.get("broken").is_none());
        assert!(!actor.agent_presence.is_injection_ready("broken"));
        assert_eq!(
            actor.agent_presence.get("healthy").map(|entry| entry.state),
            Some(AgentPresenceState::Done)
        );

        // The unaffected session can still receive output in the same Host.
        actor
            .handle_pty_event(
                "healthy".to_string(),
                PtyEvent::Output(b"still alive".to_vec()),
            )
            .await;
        assert!(actor.sessions["healthy"].running());
        assert_eq!(actor.sessions["healthy"].output_stream_range(), (0, 11));
        assert!(!actor.disposed);
    }
}
