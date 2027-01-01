//! What a starting Host does with the terminal tabs it finds: it takes over
//! every terminal that is still running, then starts the ones that ask for it.

use std::time::Instant;

use alera_core::runtime::WorkspaceTabRecord;
use serde_json::Value;

use super::terminal_restore_times::RestoreTimes;
use super::terminal_spawn::{spawns_on_create, TerminalSpawnPersistence};
use super::terminal_startup_commands::{
    tab_agent_type, terminal_session_id, user_agent_recovery_allowed,
    uses_exact_local_terminal_recovery,
};
use super::ServerActor;

enum Reconnection {
    Connected,
    /// The shell is still running, but this Host could not reach it.
    Unreached,
    NoWorker,
}

/// How many terminals a starting Host found, for its log.
#[derive(Default)]
pub(super) struct RestoredTerminals {
    pub(super) reconnected: usize,
    pub(super) started: usize,
    pub(super) failed: usize,
    pub(super) unreached: usize,
    pub(super) times: RestoreTimes,
}

impl ServerActor {
    pub(super) async fn restore_terminals_at_startup(&mut self) -> RestoredTerminals {
        let mut restored = RestoredTerminals::default();
        let listing = Instant::now();
        let listed = TerminalSpawnPersistence::new(&self.runtime_store)
            .list_workspaces()
            .await;
        restored.times.query.add(listing.elapsed());
        let workspaces = match listed {
            Ok(workspaces) => workspaces,
            Err(error) => {
                tracing::error!("failed to list workspaces for terminal reconciliation: {error}");
                return restored;
            }
        };
        let mut unreached = Vec::new();
        for workspace in workspaces {
            let listing = Instant::now();
            let listed = TerminalSpawnPersistence::new(&self.runtime_store)
                .list_tabs(&workspace.id)
                .await;
            restored.times.query.add(listing.elapsed());
            let tabs = match listed {
                Ok(tabs) => tabs,
                Err(error) => {
                    tracing::error!(
                        "failed to list terminal tabs for workspace {}: {error}",
                        workspace.id
                    );
                    continue;
                }
            };
            for tab in tabs.into_iter().filter(|tab| tab.kind == "terminal") {
                let attempt = Instant::now();
                match self.reconnect_surviving_terminal(&tab).await {
                    Reconnection::Connected => {
                        restored.times.reconnected.add(attempt.elapsed());
                        restored.reconnected += 1;
                        continue;
                    }
                    Reconnection::Unreached => {
                        restored.times.failed.add(attempt.elapsed());
                        unreached.push(tab);
                        continue;
                    }
                    Reconnection::NoWorker => restored.times.absent.add(attempt.elapsed()),
                }
                // Only a client may start the shell of any other tab.
                if !spawns_on_create(&tab) {
                    continue;
                }
                let attempt = Instant::now();
                if let Err(error) = self.ensure_spawn_on_create_terminal(&tab).await {
                    restored.times.failed.add(attempt.elapsed());
                    restored.failed += 1;
                    tracing::error!(
                        "failed to restore spawn-on-create terminal {}: {}",
                        tab.id,
                        error.wire_message()
                    );
                    if error.error_code()
                        == Some(super::peer_dispatch_shell::PROMPT_NOT_DELIVERABLE)
                    {
                        // The task cannot be pasted into this Agent. Leave the
                        // tab unspawned instead of putting the task on the
                        // command line.
                        tracing::warn!(
                            tab_id = %tab.id,
                            "preserving peer terminal because this shell cannot run its task"
                        );
                        continue;
                    }
                    if tab
                        .payload
                        .get("lastTerminalTabTransfer")
                        .is_some_and(Value::is_object)
                    {
                        // Never delete a moved tab just because its original
                        // launch folder is no longer mounted on Host restart.
                        // Keep its owner and transcript so the user can
                        // recover the directory and reattach explicitly.
                        tracing::warn!(
                            "preserving transferred terminal {} after unsafe restart was refused",
                            tab.id
                        );
                        continue;
                    }
                    if tab
                        .payload
                        .get("agyAccountId")
                        .and_then(Value::as_str)
                        .is_some_and(|id| id != "default")
                    {
                        // SSH unavailable on restart is temporary. Preserve
                        // the owner's tab and transcript rather than deleting
                        // a registered separate-user session.
                        tracing::warn!(
                            "preserving isolated AGY terminal {} after SSH startup refusal",
                            tab.id
                        );
                        continue;
                    }
                    // Do not erase a recoverable provider conversation just
                    // because its CLI or working directory is temporarily
                    // unavailable on Host restart.
                    if (matches!(tab_agent_type(&tab), Some("codex" | "claude" | "vibe"))
                        && user_agent_recovery_allowed(&tab))
                        || uses_exact_local_terminal_recovery(&tab)
                    {
                        tracing::warn!(tab_id = %tab.id, "preserving Agent tab after failed restore");
                        continue;
                    }
                    let _ = TerminalSpawnPersistence::new(&self.runtime_store)
                        .remove_tab(&tab.id)
                        .await;
                    self.terminate_sessions_for_tab(&tab.id).await;
                } else {
                    restored.times.started.add(attempt.elapsed());
                    restored.started += 1;
                }
            }
        }
        for tab in unreached {
            let attempt = Instant::now();
            let reconnection = self.reconnect_surviving_terminal(&tab).await;
            restored.times.retried.add(attempt.elapsed());
            match reconnection {
                // Opening the tab tries again. Removing it would leave a
                // running shell that nothing shows any more.
                Reconnection::Unreached => {
                    restored.unreached += 1;
                    tracing::warn!(tab_id = %tab.id, "a running terminal could not be reconnected");
                }
                Reconnection::Connected => restored.reconnected += 1,
                Reconnection::NoWorker => {}
            }
        }
        restored
    }

    /// Takes over the terminal of a tab whose shell outlived the last Host,
    /// however the tab was opened. It never starts a shell or types anything.
    async fn reconnect_surviving_terminal(&mut self, tab: &WorkspaceTabRecord) -> Reconnection {
        #[cfg(any(windows, unix))]
        {
            let session_id = terminal_session_id(tab);
            if !self.worker_outlives_host(&session_id, &tab.id) {
                return Reconnection::NoWorker;
            }
            match self
                .recover_only_existing_worker_for_observation(
                    &session_id,
                    &tab.workspace_id,
                    &tab.id,
                )
                .await
            {
                Ok(()) => Reconnection::Connected,
                Err(error) if self.worker_outlives_host(&session_id, &tab.id) => {
                    tracing::warn!(
                        tab_id = %tab.id,
                        "terminal reconnection failed: {}",
                        error.wire_message()
                    );
                    Reconnection::Unreached
                }
                Err(_) => Reconnection::NoWorker,
            }
        }
        #[cfg(not(any(windows, unix)))]
        {
            let _ = tab;
            Reconnection::NoWorker
        }
    }
}

#[cfg(test)]
#[path = "terminal_startup_reconciliation_tests.rs"]
mod tests;
