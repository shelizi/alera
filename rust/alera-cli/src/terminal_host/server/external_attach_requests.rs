//! Guarded external-console access to an existing Host PTY. No creation,
//! restart, termination or transfer authority is granted by this surface.
use serde_json::{json, Value};

use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::session::Session;

use super::terminal_startup_commands::terminal_session_id;
use super::terminal_tab_transfer::{has_transfer_recovery_evidence, pty_instance_token};
use super::ServerActor;

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 256
        && !value.starts_with('-')
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'))
}

impl ServerActor {
    fn external_attach_session(
        &self,
        payload: &Value,
        require_instance: bool,
        require_running: bool,
    ) -> HostResult<&Session> {
        let field = |name| {
            payload
                .get(name)
                .and_then(Value::as_str)
                .filter(|value| valid_id(value))
                .ok_or_else(|| {
                    HostError::state(
                        "External terminal requires exact Session, Workspace and Tab identifiers.",
                    )
                })
        };
        let handle = field("sessionId")?;
        let workspace = field("expectedWorkspaceId")?;
        let tab = field("expectedTabId")?;
        let session = self
            .sessions
            .get(handle)
            .filter(|session| {
                session.workspace_id == workspace
                    && session.tab_id == tab
                    && (!require_running || session.running())
            })
            .ok_or_else(|| {
                HostError::state("The original external terminal target changed or stopped.")
            })?;
        // A transferred PTY needs the original attached view and transfer
        // lease, not a polling console that could bypass its owner fence.
        if !session.moved_workspace_fence.is_empty() || self.mutation_queue.is_removing_tab(tab) {
            return Err(HostError::state(
                "External terminal target is being removed or requires its transferred view lease.",
            ));
        }
        if require_instance || payload.get("expectedPtyInstance").is_some() {
            if payload.get("expectedPtyInstance").and_then(Value::as_str)
                != Some(pty_instance_token(session.instance_id()).as_str())
            {
                return Err(HostError::state(
                    "The original external terminal process was replaced.",
                ));
            }
        }
        Ok(session)
    }

    /// Read-only preflight before launching the emulator, and again on the
    /// console's own connection before entering raw input mode.
    pub(super) async fn inspect_external_attach(&self, payload: &Value) -> HostResult<Value> {
        let session = self.external_attach_session(payload, false, true)?;
        let tab = self
            .runtime_store
            .find_workspace_tab(&session.tab_id)
            .await
            .map_err(|error| HostError::state(error.to_string()))?
            .ok_or_else(|| HostError::state("Original Terminal Tab not found."))?;
        if tab.workspace_id != session.workspace_id
            || !matches!(tab.kind.as_str(), "terminal" | "codex")
            || terminal_session_id(&tab) != session.id
            || has_transfer_recovery_evidence(&tab)
        {
            return Err(HostError::state(
                "External terminal requires an unchanged, non-transferred Terminal Tab.",
            ));
        }
        self.verify_terminal_attachment_owner(&session.id, &session.workspace_id, &session.tab_id)
            .await?;
        Ok(json!({
            "handle": session.id,
            "workspaceId": session.workspace_id,
            "tabId": session.tab_id,
            "ptyInstance": pty_instance_token(session.instance_id()),
            "workingDirectory": session.working_directory
        }))
    }

    /// Validate on every I/O request in the actor, not a separate check
    /// followed by unguarded I/O. Reads may drain the original stopped PTY.
    pub(super) fn verify_external_attach_operation(
        &self,
        payload: &Value,
        require_running: bool,
    ) -> HostResult<String> {
        Ok(self
            .external_attach_session(payload, true, require_running)?
            .id
            .clone())
    }

    pub(super) fn queue_external_attach_input(
        &mut self,
        client_id: u64,
        request_id: i64,
        payload: &Value,
    ) -> HostResult<bool> {
        self.verify_external_attach_operation(payload, true)?;
        if payload
            .get("dataBase64")
            .and_then(Value::as_str)
            .is_none_or(|data| data.len() > 11_000)
            || payload.get("deferredEnter").and_then(Value::as_bool) == Some(true)
            || payload.get("bracketedPaste").and_then(Value::as_bool) == Some(true)
        {
            return Err(HostError::state(
                "External terminal accepts bounded raw input only.",
            ));
        }
        self.queue_terminal_input(client_id, request_id, payload)
    }
}
