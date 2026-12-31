use std::time::Duration;

use serde_json::{json, Value};

use crate::terminal_host::control_file;
use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::protocol::TerminalHostConfig;
use crate::terminal_host::session::Session;

use super::{
    ServerActor, ServerCommand, DURABLE_OUTPUT_BATCH_DELAY, OUTPUT_BATCH_DELAY,
    OUTPUT_RESYNC_RETRY_DELAY,
};

#[cfg(test)]
mod tests;

/// Own the one idle-shutdown task instead of leaving superseded sleeps in
/// Tokio's timer wheel until their original (possibly long) deadline.
/// The actor's generation still rejects a tick that raced cancellation and
/// was already queued on its mailbox.
#[derive(Default)]
pub(super) struct ShutdownTimer {
    task: Option<tokio::task::JoinHandle<()>>,
}

impl ShutdownTimer {
    fn arm(
        &mut self,
        delay: Duration,
        generation: u64,
        inbox: tokio::sync::mpsc::UnboundedSender<ServerCommand>,
    ) {
        self.cancel();
        self.task = Some(tokio::spawn(async move {
            tokio::time::sleep(delay).await;
            let _ = inbox.send(ServerCommand::ShutdownTick { generation });
        }));
    }

    fn cancel(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}

impl Drop for ShutdownTimer {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl ServerActor {
    pub(super) fn promote_persistent(&mut self) -> HostResult<Value> {
        if !self.config.persistent {
            control_file::promote_persistent(&self.control_file_path)
                .map_err(|error| HostError::state(error.to_string()))?;
            self.config.persistent = true;
            self.cancel_shutdown_timer();
        }
        Ok(json!({"persistent": true}))
    }

    /// A saved desktop choice wins over stale full configure messages and
    /// survives Host restart. A null/missing value retains the existing
    /// launch-time Host configuration for older Classic clients.
    pub(super) async fn effective_login_shell(&self)->bool{
        self.runtime_store.desktop_shared_setting("terminal.loginShell").await
            .ok().and_then(|value|value.as_bool()).unwrap_or(self.config.login_shell)
    }

    /// Reuse the existing actor's configure and idle-timer path. Only
    /// explicitly present preferences may replace startup flags.
    pub(super) async fn apply_shared_terminal_host_settings(&mut self, snapshot: &Value) {
        use alera_core::desktop_settings_contract::{
            HOST_SCROLLBACK_PATH, HOST_EMPTY_SHUTDOWN_PATH, HOST_DETACHED_SHUTDOWN_PATH,
        };
        let mut config = self.config;
        for (path, field) in [
            (HOST_SCROLLBACK_PATH, &mut config.scrollback_bytes),
            (HOST_EMPTY_SHUTDOWN_PATH, &mut config.empty_shutdown_delay_seconds),
            (HOST_DETACHED_SHUTDOWN_PATH, &mut config.detached_session_shutdown_delay_seconds),
        ] {
            if snapshot["present"][path] == true {
                if let Some(next) = snapshot["values"][path].as_u64() {
                    *field = next;
                }
            }
        }
        if config.scrollback_bytes == self.config.scrollback_bytes
            && config.empty_shutdown_delay_seconds == self.config.empty_shutdown_delay_seconds
            && config.detached_session_shutdown_delay_seconds == self.config.detached_session_shutdown_delay_seconds
        {
            return;
        }
        self.apply_config(config).await;
    }

    pub(super) async fn apply_config(&mut self, mut config: TerminalHostConfig) {
        use alera_core::desktop_settings_contract::{
            HOST_SCROLLBACK_PATH, HOST_EMPTY_SHUTDOWN_PATH, HOST_DETACHED_SHUTDOWN_PATH,
        };
        for (path, field, previous) in [
            (HOST_SCROLLBACK_PATH, &mut config.scrollback_bytes, self.config.scrollback_bytes),
            (HOST_EMPTY_SHUTDOWN_PATH, &mut config.empty_shutdown_delay_seconds, self.config.empty_shutdown_delay_seconds),
            (HOST_DETACHED_SHUTDOWN_PATH, &mut config.detached_session_shutdown_delay_seconds, self.config.detached_session_shutdown_delay_seconds),
        ] {
            match self.runtime_store.resolve_desktop_terminal_host_value(path, *field).await {
                Ok(value) => *field = value,
                Err(error) => {
                    tracing::warn!(%error, path, "Could not load local terminal Host limit; preserving active value");
                    *field = previous;
                }
            }
        }
        config.restore_snapshot_bytes=config.restore_snapshot_bytes.min(config.scrollback_bytes);
        self.config = TerminalHostConfig {
            persistent: self.config.persistent,
            ..config
        };
        let max_bytes = config.scrollback_bytes as usize;
        let session_ids: Vec<String> = self.sessions.keys().cloned().collect();
        for session_id in &session_ids {
            self.flush_all_output(session_id);
            if let Some(session) = self.sessions.get_mut(session_id) {
                session.set_max_bytes(max_bytes);
            }
        }
        // Disk trimming is write-behind housekeeping. The repository updates
        // its memory cap immediately and retries SQLite independently, so a
        // slow database can never park the host actor here.
        for session_id in session_ids {
            self.history.queue_trim(session_id, max_bytes);
        }
        self.schedule_shutdown_if_idle();
    }

    pub(super) fn has_authenticated_clients(&self) -> bool {
        self.clients.values().any(|client| client.authenticated)
    }

    fn has_running_sessions(&self) -> bool {
        self.sessions.values().any(Session::running)
    }

    pub(super) fn schedule_shutdown_if_idle(&mut self) {
        if self.disposed
            || self.config.persistent
            || self.has_authenticated_clients()
            || !self.ssh_bootstrap_jobs.is_empty()
            || self.managed_workspace_jobs > 0
            || self.mutation_queue.outstanding() > 0
            || !self.mutation_queue.pending_workspace_shutdowns.is_empty()
            || self.account_push.cloud_jobs > 0
            || !self.project_clone_jobs.is_empty()
            || self.mobile_gateway.is_some()
            || self.account_push.relay_task.is_some()
            || !self.coordinators.is_empty()
            || self.account_push.active_subscriptions > 0
            || self.automations_active
            || self.bot_schedules.keeps_host
            || self.bot_wakes.keeps_host
            || self.rooms.keeps_host
            // A merge can outlive the turn that asked for it.
            || !self.rooms.merges.running.is_empty()
            || self.management_agent.is_active()
        {
            self.cancel_shutdown_timer();
            return;
        }
        let seconds = if self.has_running_sessions() {
            self.config.detached_session_shutdown_delay_seconds
        } else {
            self.config.empty_shutdown_delay_seconds
        };
        self.shutdown_gen += 1;
        self.shutdown_timer.arm(
            Duration::from_secs(seconds),
            self.shutdown_gen,
            self.inbox.clone(),
        );
    }

    pub(super) fn spawn_output_batch_timer(&self, session_id: String, generation: u64) {
        let inbox = self.inbox.clone();
        tokio::spawn(async move {
            tokio::time::sleep(OUTPUT_BATCH_DELAY).await;
            let _ = inbox.send(ServerCommand::OutputBatchTick {
                session_id,
                generation,
            });
        });
    }

    pub(super) fn spawn_output_resync_timer(&self, session_id: String, client_id: u64) {
        let inbox = self.inbox.clone();
        tokio::spawn(async move {
            tokio::time::sleep(OUTPUT_RESYNC_RETRY_DELAY).await;
            let _ = inbox.send(ServerCommand::OutputResyncTick {
                session_id,
                client_id,
            });
        });
    }

    pub(super) fn spawn_durable_output_batch_timer(&self, session_id: String, generation: u64) {
        let inbox = self.inbox.clone();
        tokio::spawn(async move {
            tokio::time::sleep(DURABLE_OUTPUT_BATCH_DELAY).await;
            let _ = inbox.send(ServerCommand::DurableOutputBatchTick {
                session_id,
                generation,
            });
        });
    }

    pub(super) fn cancel_shutdown_timer(&mut self) {
        self.shutdown_gen += 1;
        self.shutdown_timer.cancel();
    }

    pub(super) async fn handle_shutdown_tick(&mut self, generation: u64) {
        if generation != self.shutdown_gen {
            return;
        }
        self.shutdown_timer.cancel();
        if !self.disposed
            && !self.has_authenticated_clients()
            && !self.management_agent.is_active()
            && self.mutation_queue.pending_workspace_shutdowns.is_empty()
        {
            self.dispose().await;
        }
    }
}
