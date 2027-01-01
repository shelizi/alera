use serde_json::Value;
use std::time::Duration;

use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::protocol::decode_bytes;
use crate::terminal_host::session::PtyWriteCompletion;

use super::agent_identity_probe::agent_identity_may_change;
use super::terminal_typing::KeySource;
use super::ClientKind;
use super::ServerActor;

impl ServerActor {
    /// Global lifecycle actions are local-only, Host-authoritative, and
    /// scoped to the exact running Agent. For transferred PTYs require the
    /// original attached view's transfer/lease protocol instead.
    pub(super) fn verify_global_agent_control_target(
        &self,
        session_id: &str,
        payload: &Value,
    ) -> HostResult<&str> {
        let expected_workspace = payload
            .get("expectedWorkspaceId")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty());
        let expected_tab = payload
            .get("expectedTabId")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty());
        let session = self.sessions.get(session_id).ok_or_else(|| {
            HostError::state("Global Agent is no longer in the Host inventory. Refresh first.")
        })?;
        if !session.running()
            || expected_workspace != Some(session.workspace_id.as_str())
            || expected_tab != Some(session.tab_id.as_str())
        {
            return Err(HostError::state(
                "Global Agent control rejected: Session, Workspace or Tab changed.",
            ));
        }
        if !session.moved_workspace_fence.is_empty() {
            return Err(HostError::state(
                "Transferred Agent requires its original view and transfer lease to control.",
            ));
        }
        let provider = self.agent_presence.agent_type(session_id).ok_or_else(|| {
            HostError::state(
                "Agent Hook identity is not verified. Open original Terminal to control.",
            )
        })?;
        if alera_core::agent_descriptor::agent_descriptor(provider).is_none() {
            return Err(HostError::state(
                "Unsupported Agent interrupt/terminate adapter.",
            ));
        }
        Ok(provider)
    }

    /// Enqueue the provider-declared interrupt bytes into a verified, live
    /// Agent PTY. Never terminate the session or synthesize an Enter/paste.
    pub(super) fn queue_verified_agent_interrupt(
        &mut self,
        client_id: u64,
        request_id: i64,
        payload: &Value,
    ) -> HostResult<bool> {
        let session_id = self.require_session(payload)?;
        let provider = self.verify_global_agent_control_target(&session_id, payload)?;
        let descriptor = alera_core::agent_descriptor::agent_descriptor(provider)
            .ok_or_else(|| HostError::state("Unsupported Agent interrupt adapter."))?;
        let interrupt_bytes = descriptor.interrupt_bytes;
        if interrupt_bytes == b"\x03" && self.agy_ctrl_c_closes(&session_id) {
            return Err(HostError::state(
                super::agy_background_input::EMPTY_INTERRUPT,
            ));
        }
        self.agent_presence.invalidate_management_input(&session_id);
        self.agent_presence.note_user_interrupt(&session_id);
        let session = self
            .sessions
            .get_mut(&session_id)
            .ok_or_else(|| HostError::state("Agent Session was closed before interrupt."))?;
        session.queue_write(
            PtyWriteCompletion::ClientRequest {
                client_id,
                request_id,
            },
            interrupt_bytes,
        )?;
        self.watch_claude_interrupt(&session_id, interrupt_bytes);
        Ok(true)
    }

    /// A paired phone can only send the Host-selected interrupt to the exact
    /// observed active Agent. Keep the desktop write/terminate verbs private.
    pub(super) fn queue_mobile_verified_agent_interrupt(
        &mut self,
        client_id: u64,
        request_id: i64,
        payload: &Value,
    ) -> HostResult<bool> {
        let session_id = self.require_session(payload)?;
        let provider = self.verify_global_agent_control_target(&session_id, payload)?;
        let presence = self.agent_presence.get(&session_id).ok_or_else(|| {
            HostError::state("Agent presence changed. Refresh before interrupting.")
        })?;
        let expected_revision = payload
            .get("expectedStateStartedAt")
            .and_then(Value::as_str)
            .and_then(|value| chrono::DateTime::parse_from_rfc3339(value).ok())
            .map(|value| value.with_timezone(&chrono::Utc));
        if payload.get("expectedAgentType").and_then(Value::as_str) != Some(provider)
            || payload.get("expectedState").and_then(Value::as_str) != Some(presence.state.as_str())
            || expected_revision != Some(presence.state_started_at)
            || presence.state.accepts_injection()
            || presence.interrupted == Some(true)
        {
            return Err(HostError::state(
                "Agent state changed. Refresh before interrupting.",
            ));
        }
        self.queue_verified_agent_interrupt(client_id, request_id, payload)
    }

    /// Explicit phone instruction to one verified, idle Agent. Never reuse the
    /// local raw-input verb, claim its desktop driver, or answer a waiting
    /// approval prompt. The Host owns bracketed paste and delayed submission.
    pub(super) fn queue_mobile_verified_agent_prompt(
        &mut self,
        client_id: u64,
        request_id: i64,
        payload: &Value,
    ) -> HostResult<bool> {
        let session_id = self.require_session(payload)?;
        let provider = self.verify_global_agent_control_target(&session_id, payload)?;
        let presence = self
            .agent_presence
            .get(&session_id)
            .ok_or_else(|| HostError::state("Agent presence changed. Refresh before sending."))?;
        let revision = payload
            .get("expectedStateStartedAt")
            .and_then(Value::as_str)
            .and_then(|value| chrono::DateTime::parse_from_rfc3339(value).ok())
            .map(|value| value.with_timezone(&chrono::Utc));
        let conversation = payload
            .get("expectedConversationId")
            .and_then(Value::as_str)
            .filter(|value| !value.trim().is_empty());
        if !self.agent_presence.mobile_steer_available(&session_id)
            || payload.get("expectedAgentType").and_then(Value::as_str) != Some(provider)
            || payload.get("expectedState").and_then(Value::as_str) != Some("done")
            || revision != Some(presence.state_started_at)
            || conversation.is_none()
            || conversation != presence.conversation_id.as_deref()
        {
            return Err(HostError::state("Agent is no longer the selected idle conversation, or an instruction was already submitted. Refresh before sending."));
        }
        let prompt = payload
            .get("prompt")
            .and_then(Value::as_str)
            .filter(|value| {
                !value.trim().is_empty()
                    && value.len() <= 4096
                    && !value
                        .chars()
                        .any(|ch| ch.is_control() && !matches!(ch, '\n' | '\r' | '\t'))
            })
            .ok_or_else(|| {
                HostError::format(
                    "Enter a text instruction up to 4 KiB without terminal control characters.",
                )
            })?;
        let at = presence.state_started_at;
        let conversation = conversation.expect("verified conversation").to_string();
        let bytes = crate::terminal_host::orchestration::agent_prompt_injection::build_agent_prompt_paste_bytes(prompt);
        self.agent_presence.invalidate_management_input(&session_id);
        let session = self
            .sessions
            .get_mut(&session_id)
            .ok_or_else(|| HostError::state("Agent Session closed before send."))?;
        session.queue_write_deferred(
            PtyWriteCompletion::ClientRequest {
                client_id,
                request_id,
            },
            &bytes,
            Duration::from_millis(
                crate::terminal_host::orchestration::message_delivery::DEFERRED_ENTER_DELAY_MS,
            ),
            crate::terminal_host::orchestration::agent_prompt_injection::AGENT_PROMPT_SUBMIT,
        )?;
        self.rooms.warm.user_wrote = Some(chrono::Utc::now());
        let source = self.key_source(client_id, &session_id);
        if source != KeySource::Program {
            if let Some(session) = self.sessions.get_mut(&session_id) {
                session.other_input = false;
            }
            self.rooms.typed.note(&session_id, false, source);
        }
        // Mark only after queue admission. Even an unconfirmed write must not
        // automatically submit a second instruction to this idle epoch.
        self.agent_presence
            .record_mobile_steer(&session_id, conversation, at);
        self.broadcast_agent_presence_changed();
        Ok(true)
    }

    /// Native stream operations are bound to the original live view lease,
    /// including when the tab has moved between worktrees.
    pub(super) fn require_observed_terminal_owner(
        &self,
        client_id: u64,
        payload: &Value,
    ) -> HostResult<String> {
        let session_id = self.require_session(payload)?;
        let workspace_id = payload.get("workspaceId").and_then(Value::as_str);
        let tab_id = payload.get("tabId").and_then(Value::as_str);
        let lease = payload.get("viewLeaseId").and_then(Value::as_str);
        let authorized = self.sessions.get(&session_id).is_some_and(|session| {
            session.running()
                && workspace_id == Some(session.workspace_id.as_str())
                && tab_id == Some(session.tab_id.as_str())
                && lease.is_some_and(|lease| session.has_view_lease(client_id, lease))
        });
        if !authorized {
            return Err(HostError::state(
                "Terminal operation requires the observed live Workspace, Tab and view lease.",
            ));
        }
        Ok(session_id)
    }

    /// Session-specific Native input must stay bound to the same live Host
    /// view after a worktree transfer. No SQLite round trip per keystroke.
    pub(super) fn queue_observed_terminal_input(
        &mut self,
        client_id: u64,
        request_id: i64,
        payload: &Value,
    ) -> HostResult<bool> {
        self.require_observed_terminal_owner(client_id, payload)?;
        self.queue_terminal_input(client_id, request_id, payload)
    }

    pub(super) async fn finish_terminal_client_write(
        &mut self,
        session_id: &str,
        client_id: u64,
        request_id: i64,
        error: Option<String>,
    ) {
        if let Some(message) = error {
            self.client_write(
                client_id,
                crate::terminal_host::protocol::error_response(
                    request_id,
                    &HostError::state(message),
                ),
            );
            return;
        }
        self.client_write(
            client_id,
            crate::terminal_host::protocol::ok_response(request_id, serde_json::json!({})),
        );
        self.retry_backpressured_delivery_if_idle(session_id).await;
    }

    /// Dedicated, fail-closed cross-workspace Agent RPC. Old Hosts reject this
    /// request type instead of downgrading to an unsafe handle-only write.
    pub(super) fn queue_verified_agent_input(
        &mut self,
        client_id: u64,
        request_id: i64,
        payload: &Value,
    ) -> HostResult<bool> {
        let valid_owner = ["expectedWorkspaceId", "expectedTabId"]
            .into_iter()
            .all(|field| {
                payload
                    .get(field)
                    .and_then(Value::as_str)
                    .is_some_and(|s| !s.is_empty())
            });
        if !valid_owner {
            return Err(HostError::state(
                "Guarded terminal write requires workspace and tab.",
            ));
        }
        self.queue_terminal_input(client_id, request_id, payload)
    }

    pub(super) fn queue_terminal_input(
        &mut self,
        client_id: u64,
        request_id: i64,
        payload: &Value,
    ) -> HostResult<bool> {
        let session_id = self.require_session(payload)?;
        // Global Agent control has no foreground terminal lease. Require the
        // complete owner identity at the Host write boundary, not just a UI
        // preflight: a moved tab/reused handle must never receive the prompt.
        // Legacy terminal clients remain unchanged when neither field exists.
        let expected_workspace = payload.get("expectedWorkspaceId").filter(|v| !v.is_null());
        let expected_tab = payload.get("expectedTabId").filter(|v| !v.is_null());
        if expected_workspace.is_some() || expected_tab.is_some() {
            let workspace = expected_workspace
                .and_then(Value::as_str)
                .filter(|v| !v.is_empty())
                .ok_or_else(|| {
                    HostError::state("Guarded terminal write requires workspace and tab.")
                })?;
            let tab = expected_tab
                .and_then(Value::as_str)
                .filter(|v| !v.is_empty())
                .ok_or_else(|| {
                    HostError::state("Guarded terminal write requires workspace and tab.")
                })?;
            let identity_matches = self.sessions.get(&session_id).is_some_and(|session| {
                session.running() && session.workspace_id == workspace && session.tab_id == tab
            });
            if !identity_matches {
                return Err(HostError::state(
                    "Guarded terminal write rejected: Session, Workspace or Tab changed.",
                ));
            }
        }
        let mut bytes = decode_bytes(payload.get("dataBase64"))?;
        let deferred_enter = payload
            .get("deferredEnter")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let enter_only = bytes.is_empty() && deferred_enter;
        if bytes.is_empty() && !deferred_enter {
            return Ok(false);
        }
        if enter_only {
            bytes.extend_from_slice(
                crate::terminal_host::orchestration::agent_prompt_injection::AGENT_PROMPT_SUBMIT,
            );
        } else if payload
            .get("bracketedPaste")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            bytes = crate::terminal_host::orchestration::agent_prompt_injection::build_agent_prompt_paste_bytes(
                &String::from_utf8_lossy(&bytes),
            );
        }
        let source = self.key_source(client_id, &session_id);
        let asks = self.agent_presence.asks_the_user(&session_id);
        let submitted = super::terminal_typing::submits(&bytes, deferred_enter, asks);
        self.agent_presence.invalidate_management_input(&session_id);
        let session = self
            .sessions
            .get_mut(&session_id)
            .ok_or_else(|| HostError::state("Terminal session is not attached."))?;
        let completion = PtyWriteCompletion::ClientRequest {
            client_id,
            request_id,
        };
        if deferred_enter && !enter_only {
            session.queue_write_deferred(
                completion,
                &bytes,
                Duration::from_millis(
                    crate::terminal_host::orchestration::message_delivery::DEFERRED_ENTER_DELAY_MS,
                ),
                crate::terminal_host::orchestration::agent_prompt_injection::AGENT_PROMPT_SUBMIT,
            )?;
        } else {
            session.queue_write(completion, &bytes)?;
        }
        if submitted {
            session.other_input = source == KeySource::Program;
            self.rooms.typed.note(&session_id, asks, source);
        }
        // A key that answers a question leaves nothing in the input.
        if self.agent_presence.get(&session_id).is_some()
            && (deferred_enter || !self.agent_presence.asks_the_user(&session_id))
        {
            self.rooms
                .warm
                .note_input(&session_id, &bytes, deferred_enter);
        }
        let pasted = bytes.windows(6).any(|part| part == b"\x1b[200~");
        if !pasted && super::claude_interrupt::stops_a_turn(&bytes) {
            self.agent_presence.note_user_interrupt(&session_id);
        } else if deferred_enter || (!pasted && bytes.contains(&b'\r')) {
            self.agent_presence.clear_self_stopped(&session_id);
        }
        self.watch_claude_interrupt(&session_id, &bytes);
        if deferred_enter || agent_identity_may_change(&bytes) {
            self.watch_agent_identity();
        }
        // Typing from the phone claims the driver seat (most recent actor
        // wins) without changing the current viewport.
        let is_mobile = self
            .clients
            .get(&client_id)
            .is_some_and(|client| client.kind == ClientKind::Mobile);
        if is_mobile {
            self.claim_mobile_driver(client_id, &session_id, None);
        }
        Ok(true)
    }
}
