use super::vibe_title_interrupt::is_busy_title;
use super::*;
use crate::terminal_host::session::PtyEvent;

impl ServerActor {
    /// A reused session handle is not a process generation. On Windows the
    /// previous ConPTY's ChildExited/Exit can be queued behind restart and
    /// otherwise close the newly created input writer or remove its Tab.
    /// Fence every reader/writer event by the immutable Session instance.
    pub(super) async fn handle_pty_instance_event(
        &mut self,
        session_id: String,
        instance_id: u64,
        event: PtyEvent,
    ) {
        if self.sessions.get(&session_id).map(Session::instance_id) == Some(instance_id) {
            self.handle_pty_event(session_id, event).await;
        } else if let PtyEvent::InputWritten {
            completion:
                PtyWriteCompletion::ManagementAgentMessage {
                    generation,
                    action_id,
                    session_instance_id,
                    permit,
                },
            ..
        } = &event
        {
            permit.revoke();
            self.finish_management_agent_message(
                &session_id,
                *session_instance_id,
                generation,
                action_id,
                Some("Original PTY changed before acknowledgment.".into()),
            )
            .await;
        } else if let PtyEvent::InputWritten {
            completion:
                PtyWriteCompletion::ClientRequest {
                    client_id,
                    request_id,
                },
            ..
        } = event
        {
            // The old write may have reached the old process. Settle the
            // caller explicitly, but never retry it or touch the new PTY.
            self.finish_terminal_client_write(&session_id,client_id,request_id,
                Some("Terminal PTY changed before write completion; old write outcome is uncertain and was not replayed".into())).await;
        }
    }

    pub(super) async fn handle_pty_event(&mut self, session_id: String, pty_event: PtyEvent) {
        match pty_event {
            PtyEvent::Output(data) => self.handle_pty_output(session_id, data).await,
            #[cfg(windows)]
            PtyEvent::ChildExited => {
                if let Some(session) = self.sessions.get_mut(&session_id) {
                    session.close_pty_after_child_exit();
                }
            }
            PtyEvent::Error(message) => {
                self.flush_all_output(&session_id);
                if let Some(session) = self.sessions.get_mut(&session_id) {
                    let payload = session.error_payload(&message);
                    let clients: Vec<u64> = session.clients.iter().copied().collect();
                    self.broadcast(&clients, event("error", payload));
                }
            }
            PtyEvent::InputWritten { completion, error } => {
                self.handle_pty_input_written(session_id, completion, error)
                    .await;
            }
            PtyEvent::Exit(code) => {
                #[cfg(windows)]
                if let Some(tail) = self
                    .sessions
                    .get_mut(&session_id)
                    .map(Session::finish_initial_conpty_cursor_query)
                {
                    self.handle_pty_output(session_id.clone(), tail).await;
                }
                self.handle_session_exit(session_id, code).await;
            }
        }
    }

    pub(super) async fn handle_pty_output(&mut self, session_id: String, data: Vec<u8>) {
        if data.is_empty() {
            return;
        }
        #[cfg(windows)]
        let (data, cursor_response_error) = {
            let Some(session) = self.sessions.get_mut(&session_id) else {
                return;
            };
            session.filter_initial_conpty_cursor_query(data)
        };
        #[cfg(windows)]
        if let Some(error) = cursor_response_error {
            self.broadcast_terminal_error(&session_id, error.wire_message());
        }

        if data.is_empty() {
            return;
        }

        let saw_osc = data.windows(7).any(|w| w == b"\x1b]7501;")
            || data.contains(&b'\x07')
            || data.windows(2).any(|w| w == b"\x1b\\");
        let chunk_len = data.len();
        let mut title_settled = false;
        let mut title_changed = false;
        let state = self.sessions.get_mut(&session_id).map(|session| {
            let was_busy = is_busy_title(session.runtime_title());
            let (output_generation, durable_generation, title_change) =
                session.append_owned_output(data);
            let title_event = title_change.map(|title| {
                title_changed = true;
                title_settled = was_busy && !is_busy_title(Some(&title));
                event(
                    "terminalTitleChanged",
                    json!({
                        "sessionId": session.id,
                        "workspaceId": session.workspace_id,
                        "tabId": session.tab_id,
                        "title": title,
                    }),
                )
            });
            (
                output_generation,
                session.output_batch_len(),
                durable_generation,
                session.durable_output_batch_len(),
                session.arm_checkpoint(),
                title_event,
            )
        });
        let Some((
            output_generation,
            output_len,
            durable_generation,
            durable_len,
            checkpoint,
            title_event,
        )) = state
        else {
            return;
        };
        if self.agent_presence.management_input_pending(&session_id)
            && self.sessions.get(&session_id).is_some_and(|live| {
                live.first_message_blocked() || self.session_has_quota_menu(&session_id)
            })
        {
            self.agent_presence.revoke_management_input(&session_id);
        }
        if saw_osc {
            if let Some(status) = self.recent_osc_7501_error(&session_id, chunk_len) {
                self.handle_osc_7501_error(&session_id, status, chrono::Utc::now())
                    .await;
            }
        }
        if let Some(title_event) = title_event {
            self.broadcast_authenticated_mobile(title_event);
        }
        if title_settled {
            self.watch_vibe_interrupt(&session_id);
        }
        if title_changed && self.resumed_agent_waits(&session_id) {
            self.look_for_resumed_agent();
        }
        self.record_orchestration_output_activity(&session_id);
        // A batch already at its size boundary flushes now. Do not spawn
        // a timer whose generation would be invalidated immediately.
        if output_len >= OUTPUT_BATCH_MAX_BYTES {
            self.flush_output_batch(&session_id);
        } else if let Some(generation) = output_generation {
            self.spawn_output_batch_timer(session_id.clone(), generation);
        }
        if durable_len >= OUTPUT_BATCH_MAX_BYTES {
            self.flush_durable_output_batch(&session_id);
        } else if let Some(generation) = durable_generation {
            self.spawn_durable_output_batch_timer(session_id.clone(), generation);
        }
        if let Some(generation) = checkpoint {
            self.spawn_checkpoint_timer(session_id, generation);
        }
    }

    fn record_orchestration_output_activity(&mut self, session_id: &str) {
        self.orchestration_output_activity.record(
            session_id,
            &self.runtime_store,
            &self.deferred_admission,
        );
    }

    async fn handle_pty_input_written(
        &mut self,
        session_id: String,
        completion: PtyWriteCompletion,
        error: Option<String>,
    ) {
        match completion {
            PtyWriteCompletion::ManagementAgentMessage {
                generation,
                action_id,
                session_instance_id,
                permit,
            } => {
                permit.revoke();
                self.finish_management_agent_message(
                    &session_id,
                    session_instance_id,
                    &generation,
                    &action_id,
                    error,
                )
                .await;
            }
            PtyWriteCompletion::ClientRequest {
                client_id,
                request_id,
            } => {
                self.finish_terminal_client_write(&session_id, client_id, request_id, error)
                    .await
            }
            PtyWriteCompletion::OrchestrationPaste {
                session_instance_id,
                message_ids,
                force_submit,
            } => {
                if let Some(message) = error {
                    self.orchestration_delivery_in_flight.remove(&session_id);
                    self.broadcast_terminal_error(&session_id, message);
                    return;
                }
                if self.sessions.get(&session_id).map(Session::instance_id)
                    != Some(session_instance_id)
                {
                    self.orchestration_delivery_in_flight.remove(&session_id);
                    return;
                }
                if !force_submit && skips_auto_enter(self.agent_presence.agent_type(&session_id)) {
                    if !message_ids.is_empty() {
                        let delivered = self
                            .runtime_store
                            .mark_orchestration_messages_delivered(&message_ids)
                            .await
                            .is_ok();
                        self.orchestration_delivery_in_flight.remove(&session_id);
                        if delivered && self.agent_presence.is_injection_ready(&session_id) {
                            self.deliver_pending_messages(&session_id).await;
                        }
                    }
                    return;
                }
                self.schedule_orchestration_enter(
                    session_id,
                    session_instance_id,
                    message_ids,
                    force_submit,
                );
            }
            PtyWriteCompletion::OrchestrationEnter {
                session_instance_id,
                message_ids,
            } => {
                let current = self.sessions.get(&session_id).map(Session::instance_id);
                if error.is_some() || current != Some(session_instance_id) {
                    self.orchestration_delivery_in_flight.remove(&session_id);
                    if let Some(message) = error {
                        self.broadcast_terminal_error(&session_id, message);
                    }
                    return;
                }
                let message_backed = !message_ids.is_empty();
                let delivered = !message_backed
                    || self
                        .runtime_store
                        .mark_orchestration_messages_delivered(&message_ids)
                        .await
                        .is_ok();
                if message_backed {
                    self.orchestration_delivery_in_flight.remove(&session_id);
                }
                if delivered
                    && self.agent_presence.is_injection_ready(&session_id)
                    && (message_backed
                        || self
                            .orchestration_delivery_backpressured
                            .contains(&session_id))
                {
                    self.deliver_pending_messages(&session_id).await;
                }
            }
            PtyWriteCompletion::PeerPrompt {
                session_instance_id,
                ..
            } => {
                self.finish_peer_start((session_id, session_instance_id), error.is_none())
                    .await;
            }
            PtyWriteCompletion::StartupPlain {
                session_instance_id,
            }
            | PtyWriteCompletion::StartupSubmit {
                session_instance_id,
            }
            | PtyWriteCompletion::TerminalPulse {
                session_instance_id,
                ..
            }
            | PtyWriteCompletion::LeadKeyInput {
                session_instance_id,
            } => {
                // Internal writes only report errors; they never trigger startup submission.
                let current = self.sessions.get(&session_id).map(Session::instance_id);
                if let Some(message) = error.filter(|_| current == Some(session_instance_id)) {
                    self.broadcast_terminal_error(&session_id, message);
                }
            }
            #[cfg(windows)]
            PtyWriteCompletion::ConPtyStartupCursorResponse {
                session_instance_id,
            } => {
                let current = self.sessions.get(&session_id).map(Session::instance_id);
                if let Some(message) = error.filter(|_| current == Some(session_instance_id)) {
                    self.broadcast_terminal_error(&session_id, message);
                }
            }
            PtyWriteCompletion::StartupPaste {
                session_instance_id,
            } => {
                let current = self.sessions.get(&session_id).map(Session::instance_id);
                if current != Some(session_instance_id) {
                    return;
                }
                if let Some(message) = error {
                    self.broadcast_terminal_error(&session_id, message);
                    return;
                }
                if let Err(error) =
                    self.schedule_terminal_startup_submit(session_id.clone(), session_instance_id)
                {
                    self.broadcast_terminal_error(&session_id, error.wire_message());
                }
            }
        }
    }

    pub(super) fn handle_output_batch_tick(&mut self, session_id: String, generation: u64) {
        if self
            .sessions
            .get(&session_id)
            .is_some_and(|session| session.output_batch_due(generation))
        {
            self.flush_output_batch(&session_id);
        }
    }

    pub(super) fn handle_durable_output_batch_tick(&mut self, session_id: String, generation: u64) {
        if self
            .sessions
            .get(&session_id)
            .is_some_and(|session| session.durable_output_batch_due(generation))
        {
            self.flush_durable_output_batch(&session_id);
        }
    }

    fn flush_durable_output_batch(&mut self, session_id: &str) {
        let batch = self
            .sessions
            .get_mut(session_id)
            .and_then(Session::flush_durable_output_batch);
        if let Some(batch) = batch {
            self.history.queue_output_at_cursor(
                session_id.to_string(),
                batch.sequence,
                batch.data,
                self.config.scrollback_bytes as usize,
                batch.end_cursor,
            );
        }
    }

    pub(super) fn flush_all_output(&mut self, session_id: &str) {
        self.flush_output_batch(session_id);
        self.flush_durable_output_batch(session_id);
    }

    pub(super) async fn handle_checkpoint_tick(&mut self, session_id: String, generation: u64) {
        let due = self
            .sessions
            .get_mut(&session_id)
            .is_some_and(|session| session.checkpoint_due(generation));
        if !due {
            return;
        }
        self.flush_durable_output_batch(&session_id);
        if let Some(session) = self.sessions.get_mut(&session_id) {
            session.queue_live_checkpoint(&self.history, self.config.scrollback_bytes as usize);
        }
    }

    pub(super) async fn immediate_checkpoint(&mut self, session_id: &str) {
        self.flush_durable_output_batch(session_id);
        if let Some(session) = self.sessions.get_mut(session_id) {
            session.invalidate_checkpoint();
            session.queue_live_checkpoint(&self.history, self.config.scrollback_bytes as usize);
        }
    }
}

#[cfg(test)]
mod instance_fence_tests {
    use super::super::actor_test_harness::{local_client, test_actor};
    use super::*;

    #[tokio::test]
    async fn desktop_shell_restart_ignores_retired_pty_events_and_settles_old_write() {
        let dir = tempfile::tempdir().unwrap();
        let (handle, mut receiver) = ClientHandle::test_channels();
        let old = Session::driver_test_stub("same-handle", 80, 24).instance_id();
        let mut current = Session::driver_test_stub("same-handle", 80, 24);
        let live = current.instance_id();
        current.append_output(b"new PTY");
        let mut actor = test_actor(
            &dir,
            HashMap::from([(1, local_client(handle))]),
            HashMap::from([("same-handle".into(), current)]),
        )
        .await;
        let mut events = vec![
            PtyEvent::Output(b"stale bytes".to_vec()),
            PtyEvent::Error("old failure".into()),
            PtyEvent::Exit(0),
        ];
        #[cfg(windows)]
        events.insert(1, PtyEvent::ChildExited);
        for event in events {
            let (handled, ack) = std::sync::mpsc::sync_channel(1);
            actor
                .handle(ServerCommand::Pty {
                    session_id: "same-handle".into(),
                    instance_id: old,
                    event,
                    handled,
                })
                .await;
            assert!(ack.try_recv().is_ok());
        }
        let session = &actor.sessions["same-handle"];
        assert_eq!(session.instance_id(), live);
        assert!(session.running());
        assert_eq!(session.buffer.to_bytes(), b"new PTY");
        assert!(receiver.try_recv().is_err());
        let (handled, ack) = std::sync::mpsc::sync_channel(1);
        actor
            .handle(ServerCommand::Pty {
                session_id: "same-handle".into(),
                instance_id: old,
                handled,
                event: PtyEvent::InputWritten {
                    completion: PtyWriteCompletion::ClientRequest {
                        client_id: 1,
                        request_id: 41,
                    },
                    error: None,
                },
            })
            .await;
        assert!(ack.try_recv().is_ok());
        let response = receiver.try_recv().unwrap().as_json().unwrap();
        assert_eq!(response["id"], 41);
        assert_eq!(response["ok"], false);
        assert!(response["error"].as_str().unwrap().contains("not replayed"));
        assert_eq!(actor.sessions["same-handle"].instance_id(), live);
        assert!(actor.sessions["same-handle"].running());
    }
}
