//! Lead-only tools to read the rendered screen of an Agent Terminal and send
//! safe key sequences while keeping permissions, billing, and sign-in with the
//! user.
use super::agent_key_screen::{
    classify_screen, encode_keys, is_dismiss_only, redact_secret_text, render_terminal_screen,
    RenderedScreen, ScreenDecision, MAX_NOTE_CHARS, MAX_RENDER_BYTES,
};
use super::room_requests::stored;
use super::ServerActor;
use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::session::PtyWriteCompletion;
use chrono::Utc;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::time::Duration;

const POST_KEY_POLL_MS: u64 = 50;
const POST_KEY_MAX_WAIT_MS: u64 = 200;

impl ServerActor {
    async fn calling_keys_lead(&self, generation: &str) -> HostResult<(String, String)> {
        let bot = self.calling_bot(generation).await?;
        let state = self.runtime_store.room_state().await.map_err(stored)?;
        if state.lead_bot_id.as_deref() != Some(bot.as_str()) {
            return Err(HostError::state(
                "Only the lead of the group chat can use this tool.",
            ));
        }
        let bots = self.runtime_store.management_bots().await.map_err(stored)?;
        let name = bots
            .bot(&bot)
            .map(|entry| entry.name.clone())
            .unwrap_or_else(|| "Lead".to_owned());
        Ok((bot, name))
    }

    async fn allowed_project_roots(&self) -> HostResult<Vec<PathBuf>> {
        let mut roots = Vec::new();
        for project in self.runtime_store.list_projects().await.map_err(stored)? {
            roots.push(PathBuf::from(project.repo_path));
        }
        for workspace in self
            .runtime_store
            .list_all_workspaces()
            .await
            .map_err(stored)?
        {
            roots.push(PathBuf::from(workspace.path));
        }
        Ok(roots)
    }

    pub(super) fn snapshot_rendered_screen(&self, handle: &str) -> HostResult<RenderedScreen> {
        let session = self
            .sessions
            .get(handle)
            .ok_or_else(|| HostError::state("Terminal no longer exists."))?;
        // Avoid line-aligned tail snapshots: skipping to the next newline can
        // drop row 1 of a redraw where a trust or permission prompt sits.
        let raw = session.exact_tail_bytes(MAX_RENDER_BYTES);
        render_terminal_screen(session.instance_id(), &raw, session.current_dims)
            .map_err(HostError::state)
    }

    pub(super) async fn read_terminal_screen_for_lead(
        &self,
        generation: &str,
        workspace_id: &str,
        tab_id: &str,
        handle: &str,
    ) -> HostResult<Value> {
        self.calling_keys_lead(generation).await?;
        let workspace = self.management_workspace_target(workspace_id).await?;
        let target = self
            .capture_management_terminal_target(workspace, tab_id, handle, false)
            .await?;
        let screen = self.snapshot_rendered_screen(handle)?;
        let running = self
            .sessions
            .get(handle)
            .is_some_and(|session| session.running());
        let roots = self.allowed_project_roots().await?;
        let decision = classify_screen(&screen, &roots);
        let mut reply = json!({
            "kind": "terminalScreen",
            "workspaceId": workspace_id,
            "tabId": tab_id,
            "handle": handle,
            "provider": target.provider,
            "running": running,
            "screenId": screen.screen_id,
            "screen": screen.text,
            "truncated": screen.truncated,
            "classification": decision.label(),
            "untrustedOutput": true,
        });
        if let Some(reason) = decision.blocked_reason() {
            reply["blockedReason"] = json!(reason);
        }
        Ok(reply)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) async fn send_agent_keys_for_lead(
        &mut self,
        generation: &str,
        workspace_id: &str,
        tab_id: &str,
        handle: &str,
        expected_screen_id: &str,
        keys: &[String],
        reason: &str,
    ) -> HostResult<Value> {
        let (lead_id, lead_name) = self.calling_keys_lead(generation).await?;
        let workspace = self.management_workspace_target(workspace_id).await?;
        let target = self
            .capture_management_terminal_target(workspace, tab_id, handle, true)
            .await?;
        if self.orchestration_delivery_in_flight.contains(handle)
            || self.orchestration_delivery_backpressured.contains(handle)
        {
            return Err(HostError::state(
                "Another Agent delivery owns this Terminal. Nothing was sent.",
            ));
        }

        let current = self.snapshot_rendered_screen(handle)?;
        let roots = self.allowed_project_roots().await?;
        let decision = classify_screen(&current, &roots);
        if current.screen_id != expected_screen_id {
            let mut reply = json!({
                "kind": "agentKeysResult",
                "sent": false,
                "reason": "screenChanged",
                "workspaceId": workspace_id,
                "tabId": tab_id,
                "handle": handle,
                "provider": target.provider,
                "screenId": current.screen_id,
                "screen": current.text,
                "truncated": current.truncated,
                "classification": decision.label(),
                "untrustedOutput": true,
            });
            if let Some(blocked) = decision.blocked_reason() {
                reply["blockedReason"] = json!(blocked);
            }
            return Ok(reply);
        }

        match decision {
            ScreenDecision::Blocked {
                reason: blocked, ..
            } => {
                return Err(HostError::state(blocked));
            }
            ScreenDecision::DismissOnly { reason: blocked } if !is_dismiss_only(keys) => {
                return Err(HostError::state(blocked));
            }
            ScreenDecision::AllowedMenu | ScreenDecision::DismissOnly { .. } => {}
        }

        let bytes = encode_keys(keys, current.application_cursor).map_err(HostError::format)?;
        let session = self
            .sessions
            .get_mut(handle)
            .ok_or_else(|| HostError::state("Terminal closed before keys were sent."))?;
        session.queue_write(
            PtyWriteCompletion::LeadKeyInput {
                session_instance_id: target.session_instance_id,
            },
            &bytes,
        )?;

        let safe_reason = redact_secret_text(reason.trim());
        let worker_agent = match target.provider.as_deref() {
            Some(label) if !label.is_empty() => None,
            _ => self
                .bot_worker(handle)
                .await
                .ok()
                .flatten()
                .map(|work| work.agent_type),
        };
        let agent_label = target
            .provider
            .as_deref()
            .filter(|label| !label.is_empty())
            .or(worker_agent.as_deref())
            .filter(|label| !label.is_empty())
            .unwrap_or("terminal");
        let keys_joined = keys.join(", ");
        let raw_note = format!("Keys [{agent_label}] {keys_joined} - {safe_reason}");
        let note: String = raw_note
            .chars()
            .filter(|ch| !ch.is_control())
            .take(MAX_NOTE_CHARS)
            .collect();
        self.runtime_store
            .post_room_bot_note(&lead_id, &lead_name, &note, Utc::now())
            .await
            .map_err(stored)?;
        self.notice_room(None);

        let previous_id = current.screen_id.clone();
        let mut after = current;
        let mut waited = 0u64;
        while waited < POST_KEY_MAX_WAIT_MS
            && self
                .sessions
                .get(handle)
                .is_some_and(|session| session.running())
        {
            tokio::time::sleep(Duration::from_millis(POST_KEY_POLL_MS)).await;
            waited += POST_KEY_POLL_MS;
            if let Ok(updated) = self.snapshot_rendered_screen(handle) {
                let changed = updated.screen_id != previous_id;
                after = updated;
                if changed {
                    break;
                }
            } else {
                break;
            }
        }
        let after_decision = classify_screen(&after, &roots);
        let mut reply = json!({
            "kind": "agentKeysResult",
            "sent": true,
            "workspaceId": workspace_id,
            "tabId": tab_id,
            "handle": handle,
            "provider": target.provider,
            "keys": keys,
            "reason": safe_reason,
            "previousScreenId": previous_id,
            "screenId": after.screen_id,
            "changed": after.screen_id != previous_id,
            "screen": after.text,
            "truncated": after.truncated,
            "classification": after_decision.label(),
            "recordedInChat": true,
            "untrustedOutput": true,
        });
        if let Some(blocked) = after_decision.blocked_reason() {
            reply["blockedReason"] = json!(blocked);
        }
        Ok(reply)
    }
}

#[cfg(test)]
#[path = "agent_keys_tests.rs"]
mod agent_keys_tests;
