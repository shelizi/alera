use alera_core::runtime::{AutomationActor, RuntimeStore, WorkspaceTabRecord};
use serde_json::{json, Value};

use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::protocol::{int_or, require_object, TerminalHostLaunch};
use crate::terminal_host::session::Session;

use super::pty_event_forwarder::forward_pty_event;
use super::requests::require_string;
use super::terminal_startup_commands::{terminal_session_id, uses_exact_local_terminal_recovery};
use super::workspace_tab_requests::WorkspaceTabStoreHandler;
use super::ServerActor;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct TerminalSessionSnapshot {
    instance_id: u64,
    workspace_id: String,
    tab_id: String,
    running: bool,
}

impl TerminalSessionSnapshot {
    pub(super) fn capture(session: Option<&Session>) -> Option<Self> {
        session.map(|session| Self {
            instance_id: session.instance_id(),
            workspace_id: session.workspace_id.clone(),
            tab_id: session.tab_id.clone(),
            running: session.running(),
        })
    }

    fn matches(&self, session: &Session) -> bool {
        self.instance_id == session.instance_id()
            && self.workspace_id == session.workspace_id
            && self.tab_id == session.tab_id
            && self.running == session.running()
    }
}

pub(super) fn terminal_session_snapshot_matches(
    expected: Option<&TerminalSessionSnapshot>,
    current: Option<&Session>,
) -> bool {
    match (expected, current) {
        (None, None) => true,
        (Some(expected), Some(current)) => expected.matches(current),
        _ => false,
    }
}

#[derive(Debug)]
enum MovedTerminalDirectoryFailure {
    Original,
    Requested,
}

async fn canonicalize_moved_terminal_directories(
    original: String,
    requested: String,
) -> HostResult<(std::path::PathBuf, std::path::PathBuf)> {
    let original_for_error = original.clone();
    let worker = tokio::task::spawn_blocking(move || {
        let original_path =
            dunce::canonicalize(original).map_err(|_| MovedTerminalDirectoryFailure::Original)?;
        let requested_path =
            dunce::canonicalize(requested).map_err(|_| MovedTerminalDirectoryFailure::Requested)?;
        Ok::<_, MovedTerminalDirectoryFailure>((original_path, requested_path))
    });
    match worker.await {
        Ok(Ok(paths)) => Ok(paths),
        Ok(Err(MovedTerminalDirectoryFailure::Original)) | Err(_) => {
            Err(HostError::state(format!(
                "Transferred Terminal original launch directory is unavailable: {original_for_error}. The tab was preserved."
            )))
        }
        Ok(Err(MovedTerminalDirectoryFailure::Requested)) => Err(HostError::state(
            "Requested Terminal launch directory does not exist; no new process was started.",
        )),
    }
}

fn same_transferred_launch_directory_record(
    expected: &WorkspaceTabRecord,
    current: Option<&WorkspaceTabRecord>,
    original_directory: &str,
) -> bool {
    current.is_some_and(|current| {
        current.id == expected.id
            && current.kind == "terminal"
            && current.workspace_id == expected.workspace_id
            && terminal_session_id(current) == terminal_session_id(expected)
            && current.payload["lastTerminalTabTransfer"]
                == expected.payload["lastTerminalTabTransfer"]
            && current.payload["terminalExecutionWorkingDirectory"].as_str()
                == Some(original_directory)
    })
}

struct TerminalAttachPersistence<'a> {
    runtime_store: &'a RuntimeStore,
    tabs: WorkspaceTabStoreHandler<'a>,
}

impl<'a> TerminalAttachPersistence<'a> {
    const fn new(runtime_store: &'a RuntimeStore) -> Self {
        Self {
            runtime_store,
            tabs: WorkspaceTabStoreHandler::new(runtime_store),
        }
    }

    async fn find_tab(&self, tab_id: &str) -> HostResult<Option<WorkspaceTabRecord>> {
        self.tabs.find(tab_id).await
    }

    async fn touch_tab(&self, mut tab: WorkspaceTabRecord) -> HostResult<WorkspaceTabRecord> {
        tab.updated_at = chrono::Utc::now();
        self.tabs.upsert(tab).await
    }

    async fn mark_run_taken_over(&self, run_id: &str, actor: AutomationActor) -> HostResult<()> {
        self.runtime_store
            .mark_automation_run_taken_over(run_id, actor)
            .await
            .map(|_| ())
            .map_err(|error| HostError::state(error.to_string()))
    }
}

impl ServerActor {
    /// Recovery of a hidden Native preview is deliberately *not* a view
    /// subscription. It restores only an authenticated, still-live Worker
    /// into the Host Session map, allowing inactive tabs to survive a Host
    /// crash without subscribing their high-volume TUI output.
    pub(super) async fn recover_existing_worker(
        &mut self,
        _client_id: u64,
        payload: &Value,
    ) -> HostResult<Value> {
        let session_id = require_string(payload, "sessionId")?;
        let workspace_id = require_string(payload, "workspaceId")?;
        let tab_id = require_string(payload, "tabId")?;
        self.verify_terminal_attachment_owner(&session_id, &workspace_id, &tab_id)
            .await?;
        if let Some(session) = self.sessions.get(&session_id) {
            if !session.running()
                || session.workspace_id != workspace_id
                || session.tab_id != tab_id
            {
                return Err(HostError::state(
                    "A stopped or moved Terminal cannot be recovered by Native background observation",
                ));
            }
            return Ok(json!({"sessionId": session_id, "running": true, "recovered": false}));
        }
        self.recover_only_existing_worker_for_observation(&session_id, &workspace_id, &tab_id)
            .await?;
        Ok(json!({"sessionId": session_id, "running": true, "recovered": true}))
    }

    /// Reconstitute an in-memory Host Session from a verified, already-live
    /// Worker. This method may only run for authenticated observation and
    /// cannot mint a process if the Worker registry is missing or changed.
    pub(super) async fn recover_only_existing_worker_for_observation(
        &mut self,
        session_id: &str,
        workspace_id: &str,
        tab_id: &str,
    ) -> HostResult<()> {
        if self.sessions.contains_key(session_id) {
            return Err(HostError::state(
                "A stopped Host Session cannot be reminted during Native observation",
            ));
        }
        // A Worker token/manifest alone is not sufficient authority: verify
        // the durable owner triple against the authenticated Runtime Store.
        let stored = self
            .runtime_store
            .find_workspace_tab(tab_id)
            .await
            .map_err(|error| HostError::state(error.to_string()))?
            .ok_or_else(|| {
                HostError::state("A missing registered Terminal tab cannot recover its PTY Worker")
            })?;
        if stored.workspace_id != workspace_id || terminal_session_id(&stored) != session_id {
            return Err(HostError::state(
                "PTY Worker recovery owner does not match registered Workspace/Tab/Session",
            ));
        }
        #[cfg(any(windows, unix))]
        if !crate::terminal_host::session::pty_worker::has_recoverable_worker(
            &self.runtime_dir,
            session_id,
            tab_id,
        ) {
            return Err(HostError::state(
                "No verified live PTY Worker exists; refusing to create a Shell",
            ));
        }
        #[cfg(not(any(windows, unix)))]
        return Err(HostError::state(
            "PTY Worker recovery is unsupported on this platform",
        ));

        let max_bytes = self.config.scrollback_bytes as usize;
        let (snapshot, previous_cursor) = self
            .take_terminal_restart_state(session_id, workspace_id, tab_id, max_bytes)
            .await;
        // Never pass Native-supplied shell/command/environment into recovery.
        // Session::start(recover_only=true) is a second, race-safe no-spawn
        // guard even if the Worker disappears after the registry check.
        let launch = TerminalHostLaunch {
            label: "Existing Worker (no launch)".into(),
            shell: "__alera_recover_only_never_spawn__".into(),
            arguments: Vec::new(),
            environment: Default::default(),
        };
        let inbox = self.inbox.clone();
        let reader_id = session_id.to_owned();
        let restored = Session::start(
            session_id.to_owned(),
            workspace_id.to_owned(),
            tab_id.to_owned(),
            String::new(),
            &self.runtime_dir,
            true,
            true,
            &launch,
            80,
            24,
            max_bytes,
            &snapshot,
            previous_cursor,
            &self.history,
            move |instance_id, event| forward_pty_event(&inbox, &reader_id, instance_id, event),
        )
        .await?;
        let mut restored = restored;
        restored.agent_identity.declared =
            super::terminal_startup_commands::tab_agent_type(&stored)
                .and_then(alera_core::agent_descriptor::canonical_agent_id)
                .map(str::to_owned);
        restored.agent_identity.unheard = true;
        self.sessions.insert(session_id.to_owned(), restored);
        // Its Agent may be idle, and then reports nothing by itself.
        self.look_for_resumed_agent();
        Ok(())
    }

    /// Native clients may subscribe to a *currently running* PTY only.
    ///
    /// Unlike createOrAttach this verb can never remint a stopped Host
    /// session, spawn a shell, or claim another window's view lease.
    pub(super) async fn observe_existing_terminal(
        &mut self,
        client_id: u64,
        payload: &Value,
    ) -> HostResult<Value> {
        let session_id = require_string(payload, "sessionId")?;
        let workspace_id = require_string(payload, "workspaceId")?;
        let tab_id = require_string(payload, "tabId")?;
        let lease = payload
            .get("viewLeaseId")
            .and_then(Value::as_str)
            .filter(|value| !value.trim().is_empty() && value.len() <= 128)
            .ok_or_else(|| {
                HostError::format("Native Terminal observation requires a valid viewLeaseId.")
            })?;
        let resume_cursor = payload.get("resumeCursor").and_then(Value::as_u64);
        // After a Host crash the original Worker remains alive, but the Host
        // Session map is empty. Rebuild strictly from that same live Worker;
        // observation is NEVER permission to create a new Shell.
        if !self.sessions.contains_key(&session_id) {
            self.verify_terminal_attachment_owner(&session_id, &workspace_id, &tab_id)
                .await?;
            self.recover_only_existing_worker_for_observation(&session_id, &workspace_id, &tab_id)
                .await?;
        }
        let existing = self
            .sessions
            .get(&session_id)
            .ok_or_else(|| HostError::state("Cannot observe a missing Terminal PTY."))?;
        if !existing.running() {
            return Err(HostError::state(
                "Cannot observe a stopped Terminal PTY; no process was started.",
            ));
        }
        self.verify_terminal_attachment_owner(&session_id, &workspace_id, &tab_id)
            .await?;
        let existing = self
            .sessions
            .get(&session_id)
            .ok_or_else(|| HostError::state("Terminal PTY disappeared during observation."))?;
        if !existing.running() {
            return Err(HostError::state("Terminal PTY stopped during observation."));
        }
        if !existing.can_register_view_lease(client_id, lease) {
            return Err(HostError::state(
                "Terminal view lease belongs to another Host client.",
            ));
        }
        self.note_terminal_human_takeover(client_id, &tab_id).await;
        self.attach_running_terminal(
            client_id,
            &session_id,
            Some(lease),
            resume_cursor,
            None,
            None,
        )
        .await
    }

    /// Classic Flutter and Native GPUI share one durable automation takeover
    /// policy. A human App attachment must outlive automation-run cleanup,
    /// while an agent/CLI attachment is not allowed to protect its own tab.
    async fn note_terminal_human_takeover(&self, client_id: u64, tab_id: &str) {
        let persistence = TerminalAttachPersistence::new(&self.runtime_store);
        if let Ok(Some(tab)) = persistence.find_tab(tab_id).await {
            if tab.payload.get("automationOwned").and_then(Value::as_bool) != Some(true) {
                return;
            }
            let run_id = tab
                .payload
                .get("automationRunId")
                .and_then(Value::as_str)
                .map(str::to_owned);
            let _ = persistence.touch_tab(tab).await;
            if let Some(run_id) = run_id {
                let (mobile, local_role, id, human_client) = self
                    .clients
                    .get(&client_id)
                    .map(|client| {
                        (
                            client.kind == super::ClientKind::Mobile,
                            client.local_role,
                            client
                                .mobile_device_id
                                .clone()
                                .or_else(|| Some(client_id.to_string())),
                            client.kind == super::ClientKind::Mobile
                                || (client.kind == super::ClientKind::Local
                                    && client.local_role
                                        == super::client_delivery::LocalClientRole::App),
                        )
                    })
                    .unwrap_or((
                        false,
                        super::client_delivery::LocalClientRole::Cli,
                        None,
                        false,
                    ));
                if human_client {
                    let actor = super::automation_actor::actor_for_client(mobile, local_role, id);
                    let _ = persistence.mark_run_taken_over(&run_id, actor).await;
                }
            }
        }
    }

    /// Shared live-PTY attach contract for Classic and Native. Every delta is
    /// delivered on the Host output lane; snapshots use the response lane.
    async fn attach_running_terminal(
        &mut self,
        client_id: u64,
        session_id: &str,
        view_lease_id: Option<&str>,
        resume_cursor: Option<u64>,
        snapshot_prefix: Option<&Value>,
        snapshot_mode: Option<&str>,
    ) -> HostResult<Value> {
        self.flush_all_output(session_id);
        if let Some(cursor) = resume_cursor {
            let retained = self
                .sessions
                .get_mut(session_id)
                .expect("live PTY checked by caller")
                .attach_at_output_cursor(client_id, cursor);
            if retained {
                if let Some(view) = view_lease_id {
                    self.sessions
                        .get_mut(session_id)
                        .expect("live PTY checked by caller")
                        .register_view_lease(client_id, view);
                } else {
                    self.sessions
                        .get_mut(session_id)
                        .expect("live PTY checked by caller")
                        .mark_unscoped_attachment(client_id);
                }
                let data = {
                    let session = self.sessions.get(session_id).expect("live PTY checked");
                    let (base_cursor, _) = session.output_stream_range();
                    session.buffer.slice_from((cursor - base_cursor) as usize)
                };
                let bytes = data.len();
                if data.is_empty()
                    || self.send_terminal_output(
                        session_id,
                        client_id,
                        crate::terminal_host::client::ClientFrame::Output {
                            session_id: session_id.to_owned(),
                            data: data.into(),
                        },
                    )
                {
                    if bytes > 0 {
                        self.note_traffic(
                            super::terminal_traffic_tally::TerminalTraffic::Delta,
                            client_id,
                            bytes,
                        );
                    }
                    let session = self.sessions.get(session_id).expect("live PTY checked");
                    return Ok(session.delta_attachment_payload(true));
                }
            }
        }
        let raw_bytes = self.raw_snapshot_bytes(client_id);
        let session = self.sessions.get_mut(session_id).expect("live PTY checked");
        session.release_portable_history(client_id, view_lease_id, false);
        session.attach(client_id);
        if let Some(view) = view_lease_id {
            session.register_view_lease(client_id, view);
        } else {
            session.mark_unscoped_attachment(client_id);
        }
        let restore_bytes = self.config.restore_snapshot_bytes as usize;
        if snapshot_mode == Some("pagedRawV1") {
            let page = session.mobile_paged_attachment_payload(client_id, restore_bytes)?;
            self.note_snapshot(client_id, &page);
            return Ok(page);
        }
        // A completed complex snapshot is already verified and bounded;
        // do not scan the entire raw recording again on a warm attach.
        if snapshot_mode == Some("portablePagedV1") {
            if let Some(checkpoint) =
                session.mobile_portable_checkpoint(client_id, view_lease_id, restore_bytes)
            {
                self.note_snapshot(client_id, &checkpoint);
                return Ok(checkpoint);
            }
        }
        if matches!(snapshot_mode, Some("linePagedV1" | "portablePagedV1")) {
            if let Some(checkpoint) = session.mobile_line_checkpoint(restore_bytes) {
                self.note_snapshot(client_id, &checkpoint);
                return Ok(checkpoint);
            }
        }
        let attachment = if snapshot_prefix.is_some() {
            session.attachment_payload_with_snapshot_prefix(raw_bytes, snapshot_prefix)
        } else {
            session.attachment_payload(false, raw_bytes)
        };
        self.note_snapshot(client_id, &attachment);
        Ok(attachment)
    }

    /// The display workspace may differ from the original process working
    /// directory. Only validate this when reminting a dead PTY or explicitly
    /// restarting one; a live process must still be attachable if its old
    /// checkout was later deleted.
    async fn verify_moved_terminal_launch_directory(
        &self,
        session_id: &str,
        workspace_id: &str,
        tab_id: &str,
        requested_directory: &str,
    ) -> HostResult<bool> {
        let tab = self
            .runtime_store
            .find_workspace_tab(tab_id)
            .await
            .map_err(|error| HostError::state(error.to_string()))?;
        // First-time terminal sessions may precede the asynchronous tab
        // persistence. The original-directory guard only applies to a tab
        // with a verified transfer receipt; absence is not a transfer.
        let Some(tab) = tab else {
            return Ok(false);
        };
        if !tab
            .payload
            .get("lastTerminalTabTransfer")
            .is_some_and(Value::is_object)
        {
            return Ok(false);
        }
        let original = tab
            .payload
            .get("terminalExecutionWorkingDirectory")
            .and_then(Value::as_str)
            .filter(|path| !path.trim().is_empty())
            .ok_or_else(|| HostError::state(
                "Transferred terminal lacks its original execution path; refusing to start a shell in another project.",
            ))?;
        let (original_path, requested_path) = canonicalize_moved_terminal_directories(
            original.to_owned(),
            requested_directory.to_owned(),
        )
        .await?;
        if original_path != requested_path {
            return Err(HostError::state(
                "Transferred Terminal must restart in its original execution directory, not the destination project.",
            ));
        }
        // The check only authorizes the transfer receipt and PTY generation it read.
        self.verify_terminal_attachment_owner(session_id, workspace_id, tab_id)
            .await?;
        let current = self
            .runtime_store
            .find_workspace_tab(tab_id)
            .await
            .map_err(|error| HostError::state(error.to_string()))?;
        if !same_transferred_launch_directory_record(&tab, current.as_ref(), original) {
            return Err(HostError::state(
                "Transferred Terminal metadata changed during launch-directory validation; no new process was started.",
            ));
        }
        Ok(true)
    }

    /// Private desktop-created terminal recovery state overrides an old
    /// client's default shell on fresh spawn/restart only. Resolve before
    /// teardown; a live attachment never requires the executable on disk.
    async fn apply_saved_desktop_shell(
        &self,
        stored: Option<&WorkspaceTabRecord>,
        workspace_id: &str,
        launch: &mut TerminalHostLaunch,
    ) -> HostResult<()> {
        let Some(tab) = stored else {
            return Ok(());
        };
        let Some(value) = tab
            .payload
            .get(alera_core::windows_terminal_shell::DESKTOP_WINDOWS_SHELL_KEY)
        else {
            return Ok(());
        };
        if tab.kind != "terminal" || tab.workspace_id != workspace_id {
            return Err(HostError::state("Saved desktop shell owner mismatch"));
        }
        let executable = value
            .as_str()
            .ok_or_else(|| HostError::state("Invalid saved desktop shell"))?
            .to_owned();
        let workspace = self
            .runtime_store
            .find_workspace(workspace_id)
            .await
            .map_err(|error| HostError::state(error.to_string()))?
            .ok_or_else(|| HostError::state("Saved desktop shell workspace is missing"))?;
        let selected = tokio::task::spawn_blocking(move || {
            alera_core::windows_terminal_shell::restore_windows_terminal_shell(
                &executable,
                std::path::Path::new(&workspace.path),
            )
        })
        .await
        .map_err(|error| HostError::state(error.to_string()))?
        .map_err(|error| HostError::state(error.to_string()))?;
        launch.shell = selected
            .executable
            .to_str()
            .ok_or_else(|| HostError::state("Saved shell path is not UTF-8"))?
            .to_owned();
        launch.arguments = selected.arguments;
        Ok(())
    }

    pub(super) async fn create_or_attach(
        &mut self,
        client_id: u64,
        payload: &Value,
    ) -> HostResult<Value> {
        let session_id = require_string(payload, "sessionId")?;
        let workspace_id = require_string(payload, "workspaceId")?;
        let tab_id = require_string(payload, "tabId")?;
        let working_directory = require_string(payload, "workingDirectory")?;
        let resume_cursor = payload.get("resumeCursor").and_then(Value::as_u64);
        let snapshot_mode = payload
            .get("snapshotMode")
            .and_then(Value::as_str)
            .filter(|mode| {
                matches!(*mode, "pagedRawV1" | "linePagedV1" | "portablePagedV1")
                    && self.is_mobile_client(client_id)
                    && resume_cursor.is_none()
                    && payload.get("snapshotPrefix").is_none()
            });
        let view_lease_id = payload.get("viewLeaseId").and_then(Value::as_str);
        if payload.get("viewLeaseId").is_some()
            && !view_lease_id.is_some_and(|id| !id.trim().is_empty() && id.len() <= 128)
        {
            return Err(HostError::format(
                "Terminal viewLeaseId must be a non-empty string of at most 128 bytes.",
            ));
        }
        self.verify_terminal_attachment_owner(&session_id, &workspace_id, &tab_id)
            .await?;
        let stored_tab = TerminalAttachPersistence::new(&self.runtime_store)
            .find_tab(&tab_id)
            .await?;
        if let Some(tab) = stored_tab.as_ref() {
            if tab.payload["lastTerminalTabTransfer"].is_object() && view_lease_id.is_none() {
                return Err(HostError::state(
                    "Transferred Terminal requires a per-window viewLeaseId; this older client cannot safely attach.",
                ));
            }
        }
        if let (Some(view), Some(session)) = (view_lease_id, self.sessions.get(&session_id)) {
            if !session.can_register_view_lease(client_id, view) {
                return Err(HostError::state(
                    "Terminal view lease is already registered on another Host client.",
                ));
            }
        }

        // The human takeover marker must be identical for Classic and Native.
        self.note_terminal_human_takeover(client_id, &tab_id).await;

        let max_bytes = self.config.scrollback_bytes as usize;
        let restore_bytes = self.raw_snapshot_bytes(client_id);

        // Live session: attach only. Dead session: remint with the same handle so
        // ALERA_TERMINAL_HANDLE / orchestration dispatch targets stay valid.
        if self.sessions.contains_key(&session_id) {
            let running = self.sessions.get(&session_id).is_some_and(Session::running);
            if running {
                return self
                    .attach_running_terminal(
                        client_id,
                        &session_id,
                        view_lease_id,
                        resume_cursor,
                        payload.get("snapshotPrefix"),
                        snapshot_mode,
                    )
                    .await;
            }
        }
        // Do not remint a shell if an authenticated worker outlived Host.
        #[cfg(any(windows, unix))]
        let recoverable = crate::terminal_host::session::pty_worker::has_recoverable_worker(
            &self.runtime_dir,
            &session_id,
            &tab_id,
        );
        if !recoverable {
            let session_before_validation =
                TerminalSessionSnapshot::capture(self.sessions.get(&session_id));
            if self
                .verify_moved_terminal_launch_directory(
                    &session_id,
                    &workspace_id,
                    &tab_id,
                    &working_directory,
                )
                .await?
                && !terminal_session_snapshot_matches(
                    session_before_validation.as_ref(),
                    self.sessions.get(&session_id),
                )
            {
                let current = self.sessions.get(&session_id);
                if current.is_some_and(|session| {
                    session.running()
                        && session.workspace_id == workspace_id
                        && session.tab_id == tab_id
                }) {
                    self.verify_terminal_attachment_owner(&session_id, &workspace_id, &tab_id)
                        .await?;
                    return self
                        .attach_running_terminal(
                            client_id,
                            &session_id,
                            view_lease_id,
                            resume_cursor,
                            payload.get("snapshotPrefix"),
                            snapshot_mode,
                        )
                        .await;
                }
                return Err(HostError::state(
                        "Terminal session changed while validating its launch directory; no new process was started.",
                    ));
            }
        }
        if let Some(tab) = stored_tab.as_ref().filter(|tab| {
            tab.kind == "terminal"
                && tab.payload["spawnOnCreate"] == true
                && tab.payload["lastTerminalTabTransfer"].is_null()
                && tab.workspace_id == workspace_id
                && terminal_session_id(tab) == session_id
                && uses_exact_local_terminal_recovery(tab)
        }) {
            // The Host can outlive the app/view. Reattach a live Worker or
            // verify the original conversation, never use caller fallback.
            self.ensure_spawn_on_create_terminal(tab).await?;
            return self
                .attach_running_terminal(
                    client_id,
                    &session_id,
                    view_lease_id,
                    resume_cursor,
                    payload.get("snapshotPrefix"),
                    snapshot_mode,
                )
                .await;
        }
        // Recover a verified existing Worker without minting a replacement.
        if recoverable
            && !self.sessions.contains_key(&session_id)
            && stored_tab.as_ref().is_some_and(|tab| {
                tab.payload
                    .get(alera_core::windows_terminal_shell::DESKTOP_WINDOWS_SHELL_KEY)
                    .is_some()
            })
        {
            self.recover_only_existing_worker_for_observation(&session_id, &workspace_id, &tab_id)
                .await?;
            return self
                .attach_running_terminal(
                    client_id,
                    &session_id,
                    view_lease_id,
                    resume_cursor,
                    payload.get("snapshotPrefix"),
                    snapshot_mode,
                )
                .await;
        }
        let mut launch = TerminalHostLaunch::from_json(&Value::Object(
            require_object(payload.get("launch"), "launch")?.clone(),
        ))?;
        self.apply_saved_desktop_shell(stored_tab.as_ref(), &workspace_id, &mut launch)
            .await?;
        let (initial_scrollback, initial_output_stream_bytes) = self
            .take_terminal_restart_state(&session_id, &workspace_id, &tab_id, max_bytes)
            .await;
        let cols = int_or(payload, "cols", 80) as u16;
        let rows = int_or(payload, "rows", 24) as u16;
        self.start_new_terminal_session(
            session_id.clone(),
            workspace_id,
            tab_id,
            working_directory,
            launch,
            cols,
            rows,
            initial_scrollback,
            initial_output_stream_bytes,
            None,
            None,
            None,
            true,
        )
        .await?;
        let session = self.sessions.get_mut(&session_id).expect("just inserted");
        session.attach(client_id);
        if let Some(view) = view_lease_id {
            session.register_view_lease(client_id, view);
        } else {
            session.mark_unscoped_attachment(client_id);
        }
        let attachment = session.attachment_payload(true, restore_bytes);
        self.note_snapshot(client_id, &attachment);
        Ok(attachment)
    }

    pub(super) async fn restart_terminal(
        &mut self,
        client_id: u64,
        payload: &Value,
    ) -> HostResult<Value> {
        let session_id = require_string(payload, "sessionId")?;
        let workspace_id = require_string(payload, "workspaceId")?;
        let tab_id = require_string(payload, "tabId")?;
        let working_directory = require_string(payload, "workingDirectory")?;
        let view_lease_id = payload.get("viewLeaseId").and_then(Value::as_str);
        if payload.get("viewLeaseId").is_some()
            && !view_lease_id.is_some_and(|id| !id.trim().is_empty() && id.len() <= 128)
        {
            return Err(HostError::format(
                "Terminal restart viewLeaseId must be non-empty and at most 128 bytes.",
            ));
        }
        if let (Some(view), Some(existing)) = (view_lease_id, self.sessions.get(&session_id)) {
            if !existing.can_register_view_lease(client_id, view) {
                return Err(HostError::state(
                    "Terminal restart viewLeaseId belongs to a different attached Host client.",
                ));
            }
        }
        self.verify_terminal_attachment_owner(&session_id, &workspace_id, &tab_id)
            .await?;
        // Validate before any terminal exit/agent cleanup, so a missing
        // original project cannot destroy the still-running PTY.
        // A transferred PTY cannot be replaced by an unaudited new process
        // generation while its original transfer receipt is still authoritative.
        let stored_tab = TerminalAttachPersistence::new(&self.runtime_store)
            .find_tab(&tab_id)
            .await?;
        if let Some(stored) = stored_tab.as_ref() {
            if stored.payload["lastTerminalTabTransfer"].is_object() {
                return Err(HostError::state(
                    "Transferred Terminal cannot restart until its original PTY generation is authoritatively resolved. The existing process was preserved.",
                ));
            }
        }
        let session_before_validation =
            TerminalSessionSnapshot::capture(self.sessions.get(&session_id));
        if self
            .verify_moved_terminal_launch_directory(
                &session_id,
                &workspace_id,
                &tab_id,
                &working_directory,
            )
            .await?
            && !terminal_session_snapshot_matches(
                session_before_validation.as_ref(),
                self.sessions.get(&session_id),
            )
        {
            return Err(HostError::state(
                "Terminal session changed while validating its launch directory; no new process was started.",
            ));
        }
        if !self.sessions.get(&session_id).is_some_and(Session::running)
            && stored_tab.as_ref().is_some_and(|tab| {
                tab.kind == "terminal"
                    && tab.payload["spawnOnCreate"] == true
                    && tab.workspace_id == workspace_id
                    && terminal_session_id(tab) == session_id
                    && uses_exact_local_terminal_recovery(tab)
            })
        {
            // Restarting an already-closed Agent uses the same exact recovery
            // path as reattaching, not the client's shell launch metadata.
            return self.create_or_attach(client_id, payload).await;
        }
        let mut launch = TerminalHostLaunch::from_json(&Value::Object(
            require_object(payload.get("launch"), "launch")?.clone(),
        ))?;
        self.apply_saved_desktop_shell(stored_tab.as_ref(), &workspace_id, &mut launch)
            .await?;
        let cols = int_or(payload, "cols", 80) as u16;
        let rows = int_or(payload, "rows", 24) as u16;

        if let Some(session) = self.sessions.get(&session_id) {
            if session.workspace_id != workspace_id || session.tab_id != tab_id {
                return Err(HostError::state(
                    "Terminal restart metadata does not match the live session.",
                ));
            }
        }

        let attached_clients = self
            .sessions
            .get(&session_id)
            .map(|session| session.clients.iter().copied().collect::<Vec<_>>())
            .unwrap_or_default();
        self.queue_terminal_exit_push(&session_id, None).await;
        self.cleanup_orchestration_for_closed_session(
            &session_id,
            "terminal was explicitly restarted",
        )
        .await;
        self.flush_all_output(&session_id);
        let max_bytes = self.config.scrollback_bytes as usize;
        let restore_bytes = self.raw_snapshot_bytes(client_id);
        let (initial_scrollback, initial_output_stream_bytes) = self
            .take_terminal_restart_state(&session_id, &workspace_id, &tab_id, max_bytes)
            .await;
        self.start_new_terminal_session(
            session_id.clone(),
            workspace_id,
            tab_id,
            working_directory,
            launch,
            cols,
            rows,
            initial_scrollback,
            initial_output_stream_bytes,
            None,
            None,
            None,
            false,
        )
        .await?;

        let resync_clients = attached_clients
            .into_iter()
            .filter(|attached_client_id| {
                *attached_client_id != client_id && self.clients.contains_key(attached_client_id)
            })
            .collect::<Vec<_>>();
        let session = self.sessions.get_mut(&session_id).expect("just inserted");
        session.attach(client_id);
        if let Some(view) = view_lease_id {
            session.register_view_lease(client_id, view);
        } else {
            session.mark_unscoped_attachment(client_id);
        }
        for attached_client_id in &resync_clients {
            session.attach_for_resync(*attached_client_id);
        }
        let attachment = session.attachment_payload(true, restore_bytes);
        for attached_client_id in resync_clients {
            self.spawn_output_resync_timer(session_id.clone(), attached_client_id);
        }
        self.note_snapshot(client_id, &attachment);
        Ok(attachment)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use alera_core::runtime::{
        AutomationActor, AutomationActorKind, AutomationRun, RuntimeStore, WorkspaceTabRecord,
    };
    use chrono::{Duration, Utc};
    use serde_json::json;

    use crate::terminal_host::client::ClientHandle;
    use crate::terminal_host::server::actor_test_harness::{local_client, test_actor};
    use crate::terminal_host::session::Session;

    use super::{
        canonicalize_moved_terminal_directories, terminal_session_snapshot_matches,
        TerminalAttachPersistence, TerminalSessionSnapshot,
    };

    fn automation_run(id: &str) -> AutomationRun {
        let now = Utc::now();
        serde_json::from_value(json!({
            "id": id,
            "automationId": "automation",
            "number": 1,
            "occurrenceKey": format!("manual|{id}"),
            "scheduledAt": now,
            "trigger": "manual",
            "actorKind": "managedAgent",
            "actorId": "profile",
            "status": "pending",
            "attemptCount": 0,
            "createdAt": now,
            "updatedAt": now,
        }))
        .unwrap()
    }

    #[tokio::test]
    async fn automation_takeover_persistence_can_be_tested_without_server_actor() {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        let old_updated_at = Utc::now() - Duration::minutes(1);
        store
            .upsert_workspace_tab(WorkspaceTabRecord {
                id: "tab".into(),
                workspace_id: "workspace".into(),
                kind: "terminal".into(),
                title: "Automation".into(),
                created_at: old_updated_at,
                updated_at: old_updated_at,
                payload: json!({
                    "automationOwned": true,
                    "automationRunId": "run",
                    "keep": "value",
                }),
            })
            .await
            .unwrap();
        store
            .insert_automation_run(&automation_run("run"))
            .await
            .unwrap();
        let persistence = TerminalAttachPersistence::new(&store);

        let tab = persistence.find_tab("tab").await.unwrap().unwrap();
        let touched = persistence.touch_tab(tab).await.unwrap();
        assert!(touched.updated_at > old_updated_at);
        assert_eq!(touched.payload["keep"], "value");

        persistence
            .mark_run_taken_over(
                "run",
                AutomationActor {
                    kind: AutomationActorKind::HumanDesktop,
                    id: Some("desktop".into()),
                    label: None,
                },
            )
            .await
            .unwrap();
        assert!(
            store
                .find_automation_run("run")
                .await
                .unwrap()
                .unwrap()
                .taken_over
        );
    }

    #[tokio::test]
    async fn moved_terminal_paths_are_canonicalized_in_background() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().to_string_lossy().into_owned();

        let (original, requested) = canonicalize_moved_terminal_directories(path.clone(), path)
            .await
            .unwrap();

        assert_eq!(original, requested);
    }

    #[tokio::test]
    async fn moved_terminal_missing_requested_directory_keeps_its_error() {
        let directory = tempfile::tempdir().unwrap();
        let original = directory.path().to_string_lossy().into_owned();
        let requested = directory
            .path()
            .join("missing-requested-directory")
            .to_string_lossy()
            .into_owned();

        let error = canonicalize_moved_terminal_directories(original, requested)
            .await
            .unwrap_err();

        assert_eq!(
            error.wire_message(),
            "Requested Terminal launch directory does not exist; no new process was started."
        );
    }

    #[tokio::test]
    async fn moved_terminal_missing_original_directory_keeps_error_precedence() {
        let directory = tempfile::tempdir().unwrap();
        let original = directory
            .path()
            .join("missing-original-directory")
            .to_string_lossy()
            .into_owned();
        let requested = directory.path().to_string_lossy().into_owned();

        let error = canonicalize_moved_terminal_directories(original.clone(), requested)
            .await
            .unwrap_err();

        assert_eq!(
            error.wire_message(),
            format!(
                "Transferred Terminal original launch directory is unavailable: {original}. The tab was preserved."
            )
        );
    }

    #[test]
    fn session_snapshot_rejects_a_closed_or_replaced_terminal() {
        let mut session = Session::driver_test_stub("s1", 80, 24);
        let snapshot = TerminalSessionSnapshot::capture(Some(&session));
        assert!(terminal_session_snapshot_matches(
            snapshot.as_ref(),
            Some(&session)
        ));

        let _ = session.handle_exit(0);
        assert!(!terminal_session_snapshot_matches(
            snapshot.as_ref(),
            Some(&session)
        ));

        let replacement = Session::driver_test_stub("s1", 80, 24);
        assert!(!terminal_session_snapshot_matches(
            snapshot.as_ref(),
            Some(&replacement)
        ));
    }

    #[tokio::test]
    async fn duplicate_create_or_attach_request_reuses_the_same_terminal_session() {
        let directory = tempfile::tempdir().unwrap();
        let (handle, mut responses) = ClientHandle::test_channels();
        let session = Session::driver_test_stub("s1", 80, 24);
        let original_instance = session.instance_id();
        let mut actor = test_actor(
            &directory,
            HashMap::from([(1, local_client(handle))]),
            HashMap::from([("s1".to_owned(), session)]),
        )
        .await;
        let request = json!({
            "id": 73,
            "type": "createOrAttach",
            "payload": {
                "sessionId": "s1",
                "workspaceId": "workspace",
                "tabId": "tab-s1",
                "workingDirectory": directory.path().to_string_lossy().into_owned(),
            },
        });

        actor.handle_line(1, request.to_string()).await;
        actor.handle_line(1, request.to_string()).await;

        for _ in 0..2 {
            let response = responses
                .recv()
                .await
                .expect("duplicate request response")
                .as_json()
                .expect("JSON response");
            assert_eq!(response["id"], 73);
            assert_eq!(response["ok"], true);
            assert_eq!(response["payload"]["created"], false);
        }
        assert_eq!(actor.sessions.len(), 1);
        assert_eq!(actor.sessions["s1"].instance_id(), original_instance);
    }
}
