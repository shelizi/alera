use alera_core::agent_descriptor::agent_descriptor;
use alera_core::runtime::{RuntimeStore, Workspace, WorkspaceStatus, WorkspaceTabRecord};
use serde_json::Value;

use crate::agent_status::prepare_launch_environment_for_terminal;
use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::orchestration::agent_profile_launch_snapshot::AgentInitialDeliveryMechanismV1;
use crate::terminal_host::orchestration::agent_startup_command::{
    append_initial_prompt_argument_for, command_with_initial_prompt_for,
};
use crate::terminal_host::orchestration::codex_terminal_launch::{
    isolate_codex_command, isolate_managed_codex_launch,
};
use crate::terminal_host::orchestration::managed_agent_mcp_injection::inject_managed_agent_mcp;
use crate::terminal_host::protocol::TerminalHostLaunch;
use crate::terminal_host::session::Session;

use super::agent_hook_settings::AgentHookSettingsQuery;
use super::agent_resume_settings::{apply_resume_settings, CodexResumeSettings};
use super::ai_assist_open_code::{adapt_managed_tui, OpenCodeGeneration};
use super::local_native_terminal_checkpoint::{
    bare_local_hook_launch, executable_name, grok_terminal_route_for_tab,
    pin_native_grok_environment, prepare_exact_local_hook_resume, saved_local_hook_resume,
    ExactLocalNativeLaunch,
};
use super::pi_resume_checkpoint::{bare_pi_launch, prepare_exact_pi_resume};
use super::pty_event_forwarder::forward_pty_event;
use super::terminal_launch_defaults::default_terminal_launch;
use super::terminal_session_requests::{
    terminal_session_snapshot_matches, TerminalSessionSnapshot,
};
use super::terminal_startup_commands::{
    agent_profile_id, auto_close_setup_command, auto_closes_on_success,
    configure_new_native_session, configure_provider_resume, delivers_initial_command_once,
    delivers_initial_prompt_once, initial_command, initial_delivery_mechanism as mechanism,
    initial_managed_agent_launch, initial_prompt, pending_agent_type, provider_resume_id,
    resume_bare_agent_command_with_settings, saved_pi_resume_id, seed_native_session,
    tab_agent_type, terminal_session_id, user_agent_recovery_allowed,
    uses_exact_local_terminal_recovery, validate_codex_resume_checkpoint,
};
use super::workspace_tab_requests::WorkspaceTabStoreHandler;
use super::ServerActor;

const DEFAULT_TERMINAL_COLS: u16 = 80;
const DEFAULT_TERMINAL_ROWS: u16 = 24;

struct TerminalStartupTabPersistence<'a> {
    tabs: WorkspaceTabStoreHandler<'a>,
}

impl<'a> TerminalStartupTabPersistence<'a> {
    const fn new(runtime_store: &'a RuntimeStore) -> Self {
        Self {
            tabs: WorkspaceTabStoreHandler::new(runtime_store),
        }
    }

    async fn mark_local_native_startup(
        &self,
        tab: &WorkspaceTabRecord,
        agent: &str,
    ) -> HostResult<()> {
        use super::agent_title_state::AgentTitleState;

        let Some(mut next) = self.tabs.find(&tab.id).await? else {
            return Err(HostError::state(
                "Agent tab disappeared before its startup command",
            ));
        };
        if next.workspace_id != tab.workspace_id || tab_agent_type(&next) != Some(agent) {
            return Err(HostError::state(
                "Agent tab changed before its startup command",
            ));
        }
        let mut state = AgentTitleState::read(&next).unwrap_or_else(|| AgentTitleState::new(false));
        state.local_native_terminal_launch_started = Some(agent.to_owned());
        state.write(&mut next);
        self.tabs.upsert(next).await.map(|_| ())
    }

    async fn consume_initial_command(
        &self,
        tab: &WorkspaceTabRecord,
    ) -> HostResult<Option<WorkspaceTabRecord>> {
        self.consume_fields(tab, &["initialCommand", "initialCommandOnce"])
            .await
    }

    async fn consume_initial_prompt(
        &self,
        tab: &WorkspaceTabRecord,
    ) -> HostResult<Option<WorkspaceTabRecord>> {
        self.consume_fields(tab, &["initialPrompt", "initialPromptOnce"])
            .await
    }

    async fn consume_fields(
        &self,
        tab: &WorkspaceTabRecord,
        fields: &[&str],
    ) -> HostResult<Option<WorkspaceTabRecord>> {
        // A Hook or a freshly seeded provider UUID may have been persisted
        // since this caller's original snapshot was read. Consume the fields
        // on the latest tab, never overwrite newly captured resume state.
        let Some(mut next) = self.tabs.find(&tab.id).await? else {
            return Ok(None);
        };
        let Some(payload) = next.payload.as_object_mut() else {
            return Ok(None);
        };
        for field in fields {
            payload.remove(*field);
        }
        self.tabs.upsert(next).await.map(Some)
    }
}

pub(super) struct TerminalSpawnPersistence<'a> {
    runtime_store: &'a RuntimeStore,
    tabs: WorkspaceTabStoreHandler<'a>,
}

impl<'a> TerminalSpawnPersistence<'a> {
    pub(super) const fn new(runtime_store: &'a RuntimeStore) -> Self {
        Self {
            runtime_store,
            tabs: WorkspaceTabStoreHandler::new(runtime_store),
        }
    }

    pub(super) async fn list_workspaces(&self) -> HostResult<Vec<Workspace>> {
        self.runtime_store
            .list_all_workspaces()
            .await
            .map_err(|error| HostError::state(error.to_string()))
    }

    async fn find_workspace(&self, workspace_id: &str) -> HostResult<Option<Workspace>> {
        self.runtime_store
            .find_workspace(workspace_id)
            .await
            .map_err(|error| HostError::state(error.to_string()))
    }

    pub(super) async fn list_tabs(
        &self,
        workspace_id: &str,
    ) -> HostResult<Vec<WorkspaceTabRecord>> {
        self.tabs.list(workspace_id).await
    }

    async fn upsert_tab(&self, tab: WorkspaceTabRecord) -> HostResult<WorkspaceTabRecord> {
        self.tabs.upsert(tab).await
    }

    pub(super) async fn remove_tab(&self, tab_id: &str) -> HostResult<()> {
        self.tabs.remove(tab_id).await
    }
}

impl ServerActor {
    /// During checkout deletion, prove the new PTY's actual execution scope
    /// and owner. Do not recover an unknown worker or resurrect a moved tab.
    pub(super) async fn permits_scoped_terminal_launch(
        &self,
        workspace_id: &str,
        tab_id: &str,
        session_id: &str,
        cwd: &str,
    ) -> bool {
        if !self.mutation_queue.has_runtime_mutations() {
            return true;
        }
        let Ok(Some(tab)) = self.runtime_store.find_workspace_tab(tab_id).await else {
            return false;
        };
        if tab.workspace_id != workspace_id
            || !matches!(tab.kind.as_str(), "terminal" | "codex")
            || terminal_session_id(&tab) != session_id
            || super::terminal_tab_transfer::has_transfer_recovery_evidence(&tab)
            || self.sessions.values().any(|session| {
                (session.id == session_id || session.tab_id == tab_id)
                    && (session.workspace_id != workspace_id
                        || session.tab_id != tab_id
                        || session.id != session_id
                        || !session.moved_workspace_fence.is_empty())
            })
        {
            return false;
        }
        #[cfg(any(windows, unix))]
        if crate::terminal_host::session::pty_worker::has_recoverable_worker(
            &self.runtime_dir,
            session_id,
            tab_id,
        ) {
            return false;
        }
        self.mutation_queue
            .permits_workspace_execution(&self.runtime_store, workspace_id, Some(cwd))
            .await
    }

    pub(super) async fn upsert_workspace_tab_and_spawn(
        &mut self,
        mut tab: WorkspaceTabRecord,
    ) -> HostResult<WorkspaceTabRecord> {
        // Retain a previously saved provider session on a failed retry.
        let prior = self
            .runtime_store
            .find_workspace_tab(&tab.id)
            .await
            .map_err(|error| HostError::state(error.to_string()))?;
        if let Some(stored) = prior.as_ref() {
            // A stale window can still send a projected tab.upsert after the
            // terminal was moved in another window. Never silently put that
            // running PTY's persisted tab back into its old workspace; only
            // the atomic Host tab.transfer route may change terminal owners.
            if stored.kind == "terminal" && stored.workspace_id != tab.workspace_id {
                return Err(HostError::state(
                    "Terminal belongs to another workspace. Use tab.transfer to move its existing PTY.",
                ));
            }
            if stored.kind == "terminal"
                && stored.payload["lastTerminalTabTransfer"].is_object()
                && spawns_on_create(&tab)
                && !self
                    .sessions
                    .get(&terminal_session_id(stored))
                    .is_some_and(Session::running)
            {
                return Err(HostError::state(
                    "Cannot upsert/restart a transferred Terminal with no original live PTY. Resolve the transfer before changing its launch state.",
                ));
            }
        }
        self.initialize_agent_title_if_new(&mut tab).await?;
        let saved = TerminalSpawnPersistence::new(&self.runtime_store)
            .upsert_tab(tab)
            .await?;
        let saved = match self.ensure_spawn_on_create_terminal(&saved).await {
            Ok(rewritten) => rewritten.unwrap_or(saved),
            Err(error) => {
                let preserves_saved_agent = prior.as_ref().is_some_and(|stored| {
                    (provider_resume_id(stored).is_some() && user_agent_recovery_allowed(stored))
                        || uses_exact_local_terminal_recovery(stored)
                });
                if !saved.payload["lastTerminalTabTransfer"].is_object() && !preserves_saved_agent {
                    let _ = TerminalSpawnPersistence::new(&self.runtime_store)
                        .remove_tab(&saved.id)
                        .await;
                    self.terminate_sessions_for_tab(&saved.id).await;
                }
                return Err(error);
            }
        };
        self.broadcast_workspace_tabs_changed(Some(&saved.workspace_id));
        Ok(saved)
    }

    #[cfg(any(windows, unix))]
    pub(super) fn worker_outlives_host(&self, session_id: &str, tab_id: &str) -> bool {
        crate::terminal_host::session::pty_worker::has_recoverable_worker(
            &self.runtime_dir,
            session_id,
            tab_id,
        )
    }

    /// Spawns the PTY a `spawnOnCreate` tab asks for. Returns the tab record
    /// when spawning rewrote it, which happens for a one-shot initial command.
    pub(super) async fn ensure_spawn_on_create_terminal(
        &mut self,
        tab: &WorkspaceTabRecord,
    ) -> HostResult<Option<WorkspaceTabRecord>> {
        if !spawns_on_create(tab) {
            return Ok(None);
        }
        let session_id = terminal_session_id(tab);
        if self.sessions.get(&session_id).is_some_and(Session::running) {
            return Ok(None);
        }
        if tab.payload["lastTerminalTabTransfer"].is_object() {
            return Err(HostError::state(
                "Transferred Terminal has no original live PTY. Automatic spawn-on-create recovery is disabled.",
            ));
        }
        #[cfg(any(windows, unix))]
        if self.worker_outlives_host(&session_id, &tab.id) {
            // The original PTY can outlive its Host. Restore only that Worker,
            // for every kind of tab: a startup command typed now would land in
            // the live TUI and be submitted as a prompt.
            match self
                .recover_only_existing_worker_for_observation(
                    &session_id,
                    &tab.workspace_id,
                    &tab.id,
                )
                .await
            {
                Ok(()) => return Ok(None),
                Err(error) if self.worker_outlives_host(&session_id, &tab.id) => return Err(error),
                // It exited while being reached, so a normal launch is safe.
                Err(_) => {}
            }
        }
        // Refuse a saved Codex UUID that no longer points to the exact
        // verified native rollout. Reconciliation preserves the original tab.
        validate_codex_resume_checkpoint(tab)?;
        let pi_resume_id = saved_pi_resume_id(tab);
        let local_hook_resume = saved_local_hook_resume(tab);
        let exact_recovery = pi_resume_id.is_some() || local_hook_resume.is_some();
        let rearmed = if exact_recovery {
            None
        } else {
            self.rearm_terminal_after_ready_prompt(tab).await?
        };
        let tab = rearmed.as_ref().unwrap_or(tab);
        let workspace = TerminalSpawnPersistence::new(&self.runtime_store)
            .find_workspace(&tab.workspace_id)
            .await?
            .ok_or_else(|| {
                HostError::state(format!("workspace not found: {}", tab.workspace_id))
            })?;
        if workspace.status != WorkspaceStatus::Active {
            return Err(HostError::state(format!(
                "workspace is not active: {}",
                workspace.id
            )));
        }
        let moved = tab
            .payload
            .get("lastTerminalTabTransfer")
            .is_some_and(Value::is_object);
        let launch_directory = if moved {
            let original = tab
                .payload
                .get("terminalExecutionWorkingDirectory")
                .and_then(Value::as_str)
                .filter(|value| !value.trim().is_empty())
                .ok_or_else(|| {
                    HostError::state("Moved terminal lacks its original launch directory; refusing to run in the destination project.")
                })?;
            let original = original.to_owned();
            let session_before_validation =
                TerminalSessionSnapshot::capture(self.sessions.get(&session_id));
            if !directory_exists_in_background(original.clone()).await {
                return Err(HostError::state(format!(
                    "Moved terminal original launch directory no longer exists: {original}. The tab remains saved."
                )));
            }
            // A valid path cannot authorize a different persisted owner or PTY generation.
            let current_tab = self
                .runtime_store
                .find_workspace_tab(&tab.id)
                .await
                .map_err(|error| HostError::state(error.to_string()))?;
            if !same_spawn_on_create_target(tab, current_tab.as_ref(), &session_id, &original) {
                return Err(HostError::state(
                    "Moved Terminal metadata changed during launch-directory validation; no new process was started.",
                ));
            }
            let current_session = self.sessions.get(&session_id);
            if current_session.is_some_and(|session| {
                session.running()
                    && session.workspace_id == tab.workspace_id
                    && session.tab_id == tab.id
            }) {
                return Ok(None);
            }
            if !terminal_session_snapshot_matches(
                session_before_validation.as_ref(),
                current_session,
            ) {
                return Err(HostError::state(
                    "Terminal session changed while validating its launch directory; no new process was started.",
                ));
            }
            original
        } else {
            workspace.path.clone()
        };

        // Claude and Vibe can start with a caller-selected native session UUID.
        // Persist it BEFORE scheduling the first CLI input, so a quick close
        // or missed SessionStart Hook cannot lose this Tab's conversation.
        let mut managed_launch = initial_managed_agent_launch(tab)?;
        let track_local_startup = if !exact_recovery && user_agent_recovery_allowed(tab) {
            match tab_agent_type(tab) {
                Some(provider @ ("agy" | "grok")) => {
                    let standard = if let Some(launch) = managed_launch.as_ref() {
                        executable_name(&launch.executable, provider)
                    } else {
                        initial_command(tab)?
                            .as_deref()
                            .and_then(|command| bare_local_hook_launch(command, provider))
                            .is_some()
                    };
                    standard.then_some(provider)
                }
                _ => None,
            }
        } else {
            None
        };
        let mut seeded_record = tab.clone();
        let seeded_native = managed_launch
            .as_ref()
            .and_then(|launch| seed_native_session(&mut seeded_record, launch));
        let seeded_tab = if seeded_native.is_some() {
            Some(
                TerminalSpawnPersistence::new(&self.runtime_store)
                    .upsert_tab(seeded_record)
                    .await?,
            )
        } else {
            None
        };
        let tab = seeded_tab.as_ref().unwrap_or(tab);

        // Read only the checkpoint for the exact local conversation. Never
        // recover permissions from history or block the actor on file IO.
        let restore_settings = user_agent_recovery_allowed(tab);
        let resume_settings = if restore_settings {
            match (
                provider_resume_id(tab),
                super::agent_title_state::AgentTitleState::read(tab),
            ) {
                (Some(("codex", id)), Some(state)) => match state.codex_transcript_path {
                    Some(path) => {
                        let cwd = launch_directory.clone();
                        tokio::task::spawn_blocking(move || {
                            CodexResumeSettings::read(&id, &path, &cwd)
                        })
                        .await
                        .unwrap_or_default()
                    }
                    None => CodexResumeSettings::default(),
                },
                _ => CodexResumeSettings::default(),
            }
        } else {
            CodexResumeSettings::default()
        };

        let mut default_launch =
            default_terminal_launch(&launch_directory, self.effective_login_shell().await).await;
        let mut bare_exact_resume = None;
        let mut verified_grok_home = None;
        let mut bare_grok_bootstrap = None;
        if track_local_startup == Some("grok") {
            let launch_tab = tab.clone();
            let environment = default_launch.launch.environment.clone();
            if let Some(route) = tokio::task::spawn_blocking(move || {
                grok_terminal_route_for_tab(&launch_tab, &environment)
            })
            .await
            .ok()
            .flatten()
            {
                let was_managed = managed_launch.is_some();
                let mut launch = managed_launch
                    .take()
                    .or_else(|| {
                        initial_command(tab)
                            .ok()
                            .flatten()
                            .as_deref()
                            .and_then(|command| bare_local_hook_launch(command, "grok"))
                    })
                    .expect("a verified Grok route includes a launch");
                launch.executable = route
                    .launcher
                    .to_str()
                    .ok_or_else(|| {
                        HostError::state("Verified Grok executable path is unavailable")
                    })?
                    .to_owned();
                let home = route
                    .home
                    .to_str()
                    .ok_or_else(|| HostError::state("Verified Grok profile path is unavailable"))?;
                let launch = pin_native_grok_environment(
                    launch,
                    home,
                    route.portable,
                    &mut default_launch.launch.environment,
                )?;
                if was_managed {
                    managed_launch = Some(launch);
                } else {
                    bare_grok_bootstrap = Some(crate::terminal_host::orchestration::managed_launch_shell_rendering::render_managed_launch(
                        &launch, &default_launch.interactive_shell,
                    ));
                }
                verified_grok_home = Some(route.home);
            }
        }
        let tab_after_exact_prompt_cleanup = if exact_recovery {
            let launch = managed_launch.take();
            let was_managed = launch.is_some();
            let launch = match launch {
                Some(launch) => Some(launch),
                None => initial_command(tab)?.as_deref().and_then(|command| match local_hook_resume {
                    Some(agent) => bare_local_hook_launch(command, agent),
                    None => bare_pi_launch(command),
                }),
            }.ok_or_else(|| HostError::state(
                "Saved Agent session requires its original standard launcher. Keeping the Agent tab.",
            ))?;
            let cwd = std::path::PathBuf::from(&launch_directory);
            let environment = default_launch.launch.environment.clone();
            let saved_tab = tab.clone();
            let local_hook_resume = local_hook_resume.map(str::to_owned);
            let ExactLocalNativeLaunch {
                launch,
                grok_home,
                grok_portable,
            } = tokio::task::spawn_blocking(move || {
                if let Some(native_id) = pi_resume_id {
                    prepare_exact_pi_resume(launch, &native_id, &cwd, &environment).map(|launch| {
                        ExactLocalNativeLaunch {
                            launch,
                            grok_home: None,
                            grok_portable: false,
                        }
                    })
                } else if let Some(agent) = local_hook_resume {
                    prepare_exact_local_hook_resume(&saved_tab, &agent, launch, &cwd, &environment)
                } else {
                    Err(HostError::state("Saved Agent session is unavailable"))
                }
            })
            .await
            .map_err(|_| HostError::state("Saved Agent session lookup failed"))??;
            if let Some(home) = grok_home.as_ref() {
                verified_grok_home = Some(std::path::PathBuf::from(home));
            }
            let launch = if let Some(home) = grok_home {
                pin_native_grok_environment(
                    launch,
                    &home,
                    grok_portable,
                    &mut default_launch.launch.environment,
                )?
            } else {
                launch
            };
            if was_managed {
                managed_launch = Some(launch);
            } else {
                bare_exact_resume = Some(crate::terminal_host::orchestration::managed_launch_shell_rendering::render_managed_launch(
                    &launch, &default_launch.interactive_shell,
                ));
            }
            // Historical bootstrap data must not become an automatic new
            // message on the restored native conversation, even through an
            // older TerminalAfterReady profile's pending field.
            if tab
                .payload
                .get("pendingAgentPrompt")
                .is_some_and(|value| !value.is_null())
            {
                TerminalStartupTabPersistence::new(&self.runtime_store)
                    .consume_fields(tab, &["pendingAgentPrompt"])
                    .await?
            } else {
                None
            }
        } else {
            None
        };
        let tab = tab_after_exact_prompt_cleanup.as_ref().unwrap_or(tab);
        let max_bytes = self.config.scrollback_bytes as usize;
        let (initial_scrollback, initial_output_stream_bytes) = self
            .take_terminal_restart_state(&session_id, &workspace.id, &tab.id, max_bytes)
            .await;
        let opencode_generation = match managed_launch.as_mut() {
            Some(launch) => {
                adapt_managed_tui(
                    tab_agent_type(tab),
                    launch,
                    &default_launch.launch.environment,
                )
                .await
            }
            None => None,
        };
        if let Some(agent) = track_local_startup {
            // A missing Hook on the original *attempt* is not permission to
            // treat a later reopening as a new conversation.
            TerminalStartupTabPersistence::new(&self.runtime_store)
                .mark_local_native_startup(tab, agent)
                .await?;
        }
        // amp reads its opening text from a launch script, not from a later paste.
        // Refuse before the PTY exists, and do not fall back to the command line.
        if tab.payload.get("peerDispatch").and_then(Value::as_bool) == Some(true) {
            let task = initial_prompt(tab);
            let how = mechanism(tab)?.or_else(|| {
                tab_agent_type(tab)
                    .and_then(agent_descriptor)
                    .map(|item| AgentInitialDeliveryMechanismV1::from(item.startup_prompt))
            });
            if task.is_some() && how.as_ref() == Some(&AgentInitialDeliveryMechanismV1::StdinScript)
            {
                return Err(HostError::conflict(
                    super::peer_dispatch_shell::PROMPT_NOT_DELIVERABLE,
                    super::peer_dispatch_shell::PROMPT_NOT_DELIVERABLE_MESSAGE,
                    Value::Null,
                ));
            }
        }
        #[cfg(test)]
        let peer_launch_shell = default_launch.launch.shell.clone();
        #[cfg(test)]
        let peer_launch_arguments = default_launch.launch.arguments.clone();
        #[cfg(windows)]
        let (typed_path, typed_folder) = (
            default_launch
                .launch
                .environment
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case("PATH"))
                .map(|(_, value)| value.clone()),
            std::path::PathBuf::from(&launch_directory),
        );
        self.start_new_terminal_session(
            session_id.clone(),
            workspace.id,
            tab.id.clone(),
            launch_directory,
            default_launch.launch,
            DEFAULT_TERMINAL_COLS,
            DEFAULT_TERMINAL_ROWS,
            initial_scrollback,
            initial_output_stream_bytes,
            pending_agent_type(tab),
            opencode_generation,
            verified_grok_home,
            !exact_recovery,
        )
        .await?;
        let prompt = initial_prompt(tab);
        // The snapshot, or the descriptor for a legacy tab, owns prompt shape.
        let descriptor = tab_agent_type(tab).and_then(agent_descriptor);
        let delivery =
            mechanism(tab)?.or_else(|| descriptor.map(|item| item.startup_prompt.into()));
        let mut prompt_arguments = if exact_recovery {
            None
        } else {
            delivery.as_ref().zip(prompt.as_deref())
        };
        // The task from another computer is pasted after this fixed command.
        // It must not be an argument, or a .cmd shim hands it back to cmd.
        if tab.payload.get("peerDispatch").and_then(Value::as_bool) == Some(true) {
            prompt_arguments = None;
        }
        let mut resumes = exact_recovery;
        let command = if let Some(mut launch) = managed_launch {
            launch.keep_only_model_ids();
            if descriptor.is_some_and(|item| item.id == "opencode2") {
                launch.ensure_opencode2_isolation();
            }
            isolate_managed_codex_launch(descriptor.map(|item| item.id), &mut launch);
            // Only declared Managed Agent Profiles receive a
            // per-launch MCP config. The Host has already minted this PTY's
            // ephemeral environment capability; never write it into argv or
            // the user's global Codex/Claude configuration.
            let mcp_status = if agent_profile_id(tab).is_none() {
                "not_managed"
            } else if !descriptor.is_some_and(|item| matches!(item.id, "codex" | "claude")) {
                "unsupported"
            } else {
                match self
                    .runtime_store
                    .desktop_shared_setting("agents.builtinMcpEnabled")
                    .await
                {
                    Ok(value) if value.as_bool() == Some(false) => "disabled",
                    Ok(value) if value.as_bool() == Some(true) => {
                        if let (Some(descriptor), Ok(exe)) = (descriptor, std::env::current_exe()) {
                            if inject_managed_agent_mcp(
                                descriptor.id,
                                &mut launch,
                                &exe,
                                &self.runtime_dir,
                            ) {
                                "awaiting_discovery"
                            } else {
                                "not_injected"
                            }
                        } else {
                            "not_injected"
                        }
                    }
                    _ => "setting_unavailable",
                }
            };
            self.mcp_ui.record_launch(&session_id, mcp_status);
            self.broadcast_builtin_mcp_changed();
            // Use the provider conversation UUID stored per Host tab by
            // its Hook. Never guess another tab's conversation or replay
            // an initial prompt when resuming.
            if let Some((agent, id)) = seeded_native.as_ref() {
                // First launch uses --session-id; subsequent launches resume.
                if !configure_new_native_session(&mut launch, agent, id) {
                    return Err(HostError::state(
                        "Agent launch changed after its tab session ID was reserved.",
                    ));
                }
            } else if provider_resume_id(tab)
                .as_ref()
                .is_some_and(|(agent, id)| configure_provider_resume(&mut launch, agent, id))
            {
                if restore_settings {
                    if let Some((agent, _)) = provider_resume_id(tab) {
                        apply_resume_settings(&mut launch, agent, &resume_settings);
                    }
                }
                prompt_arguments = None;
                resumes = true;
            }
            if let Some((mechanism, prompt)) = prompt_arguments {
                append_initial_prompt_argument_for(mechanism, &mut launch.arguments, prompt);
            }
            use crate::terminal_host::orchestration::managed_launch_shell_rendering as rendering;
            let render = if matches!(
                prompt_arguments,
                Some((AgentInitialDeliveryMechanismV1::StdinScript, _))
            ) {
                rendering::render_managed_launch_for_script
            } else {
                rendering::render_managed_launch
            };
            let command = render(&launch, &default_launch.interactive_shell);
            // Direct installed Agents own the PTY's lifetime. Do not leave
            // an interactive wrapper shell alive after the provider exits.
            Some(if tab.payload["exitShellOnAgentExit"] == true {
                auto_close_setup_command(&command, &default_launch.interactive_shell)
            } else {
                command
            })
        } else {
            if descriptor.is_some() {
                self.mcp_ui.record_launch(&session_id, "not_managed");
                self.broadcast_builtin_mcp_changed();
            }
            initial_command(tab)?.map(|command| {
                // Command-mode profiles using a bare provider CLI can also
                // resume; never parse or rewrite a custom shell command.
                let resumed = bare_exact_resume.or_else(|| {
                    provider_resume_id(tab).and_then(|(agent, id)| {
                        resume_bare_agent_command_with_settings(
                            &command,
                            agent,
                            &id,
                            &default_launch.interactive_shell,
                            restore_settings.then_some(&resume_settings),
                        )
                    })
                });
                if resumed.is_some() {
                    resumes = true;
                    prompt_arguments = None;
                }
                let command = resumed
                    .or(bare_grok_bootstrap)
                    .unwrap_or_else(|| isolate_codex_command(command));
                let command = prompt_arguments
                    .map(|(mechanism, prompt)| {
                        command_with_initial_prompt_for(
                            mechanism,
                            &command,
                            prompt,
                            &default_launch.interactive_shell,
                        )
                    })
                    .unwrap_or(command);
                if auto_closes_on_success(tab) {
                    auto_close_setup_command(&command, &default_launch.interactive_shell)
                } else {
                    command
                }
            })
        };
        if resumes {
            // A text typed before it is there could land in the shell.
            self.rooms.reopened.insert(session_id.clone(), None);
        }
        if let Some(session) = self.sessions.get_mut(&session_id) {
            session.agent_identity.resumed = descriptor.filter(|_| resumes).map(|item| item.id);
        }
        // Also before it goes into a script, which cmd runs from the project.
        #[cfg(windows)]
        let command = command.map(|command| {
            crate::terminal_host::orchestration::typed_agent_command::with_resolved_agent(
                command,
                &default_launch.interactive_shell,
                typed_path.as_deref(),
                &typed_folder,
            )
        });
        let command = match (prompt_arguments, command) {
            (Some((AgentInitialDeliveryMechanismV1::StdinScript, prompt)), Some(command)) => {
                Some(self.stdin_prompt_command(&session_id, &command, prompt))
            }
            (_, command) => command,
        };
        if let Some(command) = command {
            let peer_task = if tab.payload.get("peerDispatch").and_then(Value::as_bool)
                == Some(true)
                && !resumes
            {
                initial_prompt(tab)
            } else {
                None
            };
            #[cfg(test)]
            if tab.payload.get("peerDispatch").and_then(Value::as_bool) == Some(true) {
                super::peer_dispatch_shell::note_peer_launch(
                    &peer_launch_shell,
                    &peer_launch_arguments,
                    &command,
                    peer_task.as_deref(),
                );
            }
            let instance_id = self
                .sessions
                .get(&session_id)
                .map(Session::instance_id)
                .expect("spawned terminal was inserted");
            self.schedule_terminal_startup_input(
                session_id,
                instance_id,
                default_launch.interactive_shell,
                command,
                peer_task,
            )?;
            // A one-shot command is spent as soon as it is on its way. Agent
            // tabs deliberately do not set the flag: they re-mint their command
            // on every new PTY, including after host recovery.
            if delivers_initial_command_once(tab) {
                return Ok(self.clear_initial_command(tab).await);
            }
            if delivers_initial_prompt_once(tab) {
                return Ok(self.clear_initial_prompt(tab).await);
            }
        }
        Ok(seeded_tab.or(rearmed).or(tab_after_exact_prompt_cleanup))
    }

    /// Rewrites a launch so the agent reads its prompt from stdin.
    ///
    /// Falls back to the bare launch if script creation fails, preserving a usable agent.
    fn stdin_prompt_command(&self, session_id: &str, command: &str, prompt: &str) -> String {
        let Some(directory) = self.setup_script_directory() else {
            tracing::warn!(
                session_id = %session_id,
                "no runtime directory for the agent prompt script; launching without the prompt"
            );
            return command.to_string();
        };
        match crate::agent_prompt_stdin_script::write_agent_prompt_stdin_script(
            &directory, session_id, command, prompt,
        ) {
            Ok(script) => script.command,
            Err(error) => {
                tracing::error!(
                    session_id = %session_id,
                    "failed to write the agent prompt script; launching without the prompt: {error}"
                );
                command.to_string()
            }
        }
    }

    async fn clear_initial_command(
        &mut self,
        tab: &WorkspaceTabRecord,
    ) -> Option<WorkspaceTabRecord> {
        match TerminalStartupTabPersistence::new(&self.runtime_store)
            .consume_initial_command(tab)
            .await
        {
            Ok(saved) => saved,
            Err(error) => {
                eprintln!(
                    "failed to clear the one-shot initial command of tab {}: {error}",
                    tab.id
                );
                None
            }
        }
    }

    async fn clear_initial_prompt(
        &mut self,
        tab: &WorkspaceTabRecord,
    ) -> Option<WorkspaceTabRecord> {
        match TerminalStartupTabPersistence::new(&self.runtime_store)
            .consume_initial_prompt(tab)
            .await
        {
            Ok(saved) => saved,
            Err(error) => {
                tracing::error!(
                    tab_id = %tab.id,
                    "failed to clear one-shot initial agent prompt: {error}"
                );
                None
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) async fn start_new_terminal_session(
        &mut self,
        session_id: String,
        workspace_id: String,
        tab_id: String,
        working_directory: String,
        mut launch: TerminalHostLaunch,
        cols: u16,
        rows: u16,
        initial_scrollback: Vec<u8>,
        initial_output_stream_bytes: u64,
        forced_agent_hook: Option<&str>,
        opencode_generation: Option<OpenCodeGeneration>,
        verified_grok_home: Option<std::path::PathBuf>,
        allow_reconnect: bool,
    ) -> HostResult<()> {
        // This is the final owner-creation boundary for client, automation,
        // and orchestration launches. Runtime mutations perform filesystem
        // cleanup concurrently with the actor. Permit only independently
        // verified registered owners outside the deletion's checkout scope.
        if !self
            .permits_scoped_terminal_launch(&workspace_id, &tab_id, &session_id, &working_directory)
            .await
        {
            return Err(HostError::state(
                "A runtime mutation is in progress. Wait for it to finish and retry.",
            ));
        }
        let tab_for_launch = WorkspaceTabStoreHandler::new(&self.runtime_store)
            .find(&tab_id)
            .await?;
        // Only a successful exact native-source verification may supply the
        // Hook-free provider identity for the Host's active Tab inventory.
        let mut verified_history_provider = None;
        if let Some(tab) = tab_for_launch.as_ref() {
            if let Some((key, directory)) =
                super::agent_history_resume::verified_history_launch_environment(
                    &self.runtime_store,
                    tab,
                )
                .await?
            {
                verified_history_provider = tab_agent_type(tab)
                    .filter(|provider| matches!(*provider, "codex" | "claude"))
                    .map(str::to_owned);
                // Bind the shell to the scanned provider account before the
                // hook overlay and login-shell environment are prepared.
                // Overrides any stale globally selected account and remains
                // reproducible when Alera reopens this Tab after a restart.
                launch.environment.insert(key.to_owned(), directory);
            }
        }
        let selected_agent = tab_for_launch
            .as_ref()
            .and_then(tab_agent_type)
            .or(forced_agent_hook);
        let declared_agent = selected_agent.map(|agent| {
            alera_core::agent_descriptor::canonical_agent_id(agent)
                .unwrap_or(agent)
                .to_owned()
        });
        let pinned_account = tab_for_launch
            .as_ref()
            .and_then(|tab| tab.payload.get("agyAccountId").and_then(Value::as_str));
        if let Some(account_id) = pinned_account.filter(|id| *id != "default") {
            if !matches!(selected_agent, Some("agy" | "antigravity")) {
                return Err(HostError::state(
                    "Only an Antigravity Agent tab may use an isolated Google account",
                ));
            }
            let settings = self
                .runtime_store
                .agent_quota_settings()
                .await
                .map_err(|error| HostError::state(error.to_string()))?;
            let profile = settings
                .agy_profiles
                .iter()
                .find(|entry| entry.account_id == account_id)
                .ok_or_else(|| HostError::state("Selected AGY account is no longer registered"))?;
            let route = crate::agy_ssh_route::verify_ssh_route(&self.runtime_store, profile)
                .await
                .map_err(|error| {
                    HostError::state(format!("Isolated AGY Host verification failed: {error}"))
                })?;
            let (shell, arguments) =
                crate::agy_ssh_route::interactive_ssh_launch(&route, &working_directory)
                    .map_err(|error| HostError::state(error.to_string()))?;
            launch.shell = shell;
            launch.arguments = arguments;
            launch.environment.remove("ALERA_ACCOUNT_AGY_ID");
        } else {
            crate::agent_account_environment::validate_agy_launch_account(
                &mut launch.environment,
                selected_agent,
            )
            .map_err(|error| HostError::state(error.to_string()))?;
        }
        self.disarm_terminal_pulse(&session_id);
        self.account_push.damper.reset_session(&session_id);
        let mut agent_settings = AgentHookSettingsQuery::new(&self.runtime_store)
            .load()
            .await?;
        if let Some(agent) = forced_agent_hook {
            agent_settings.set_enabled(agent, true);
        }
        // The canonical v2 profile still reports as opencode. Enable the
        // matching plugin for this launch only, never change saved settings.
        let canonical_opencode2 = selected_agent == Some("opencode")
            && opencode_generation == Some(OpenCodeGeneration::V2);
        if canonical_opencode2 && agent_settings.is_enabled("opencode") {
            agent_settings.set_enabled("opencode2", true);
        }
        // Capturing a provider UUID is a recovery guarantee, not an opt-in
        // presence notification. Enable hooks for Alera-owned, auto-launched
        // Agent tabs even if the user disabled status notifications.
        // Only this launch's settings are changed, not the persisted toggle.
        if let Some(provider @ ("codex" | "claude" | "pi" | "agy" | "grok")) = selected_agent {
            if tab_for_launch.as_ref().is_some_and(|tab| {
                tab.kind == "terminal"
                    && tab.payload["spawnOnCreate"] == true
                    && tab_agent_type(tab) == Some(provider)
                    && (matches!(provider, "codex" | "claude") || user_agent_recovery_allowed(tab))
                    && (provider != "grok" || verified_grok_home.is_some())
            }) {
                agent_settings.set_enabled(provider, true);
            }
        }
        let runtime_dir = self.runtime_dir.clone();
        let launch_session_id = session_id.clone();
        let launch_workspace_id = workspace_id.clone();
        let launch_tab_id = tab_id.clone();
        let mut environment = std::mem::take(&mut launch.environment);
        crate::agent_account_environment::resolve_account_launch_environment(&mut environment)
            .await
            .map_err(|error| HostError::state(error.to_string()))?;
        if let Some(path) = crate::login_shell_environment::login_shell_merged_path(
            environment.get("PATH").map(String::as_str),
        )
        .await
        {
            environment.insert("PATH".to_string(), path);
        }
        launch.environment = tokio::task::spawn_blocking(move || {
            prepare_launch_environment_for_terminal(
                &runtime_dir,
                &launch_session_id,
                &launch_workspace_id,
                &launch_tab_id,
                &agent_settings,
                &mut environment,
                verified_grok_home.as_deref(),
            )?;
            Ok::<_, anyhow::Error>(environment)
        })
        .await
        .map_err(|error| HostError::state(error.to_string()))?
        .map_err(|error| HostError::state(error.to_string()))?;
        // Never accept a route hint from an inherited or client environment.
        launch.environment.remove("ALERA_OPENCODE_HOOK_AGENT");
        if canonical_opencode2 {
            launch
                .environment
                .insert("ALERA_OPENCODE_HOOK_AGENT".into(), "opencode".into());
        }
        // Strip any inherited token before considering an app-owned Agent
        // profile. A nested shell may inherit its parent's environment, but
        // that is never evidence of authority for a newly created session.
        launch.environment.remove("ALERA_MCP_UI_TOKEN");
        let agent_tab = tab_for_launch.as_ref().and_then(tab_agent_type).is_some();
        if let Some(tab) = tab_for_launch {
            apply_host_owned_tab_identity(&mut launch, &tab, &workspace_id, &tab_id, &session_id);
            if tab_agent_type(&tab).is_some() || agent_profile_id(&tab).is_some() {
                let ui_capability = self.mcp_ui.mint_token(&session_id);
                launch
                    .environment
                    .insert("ALERA_MCP_UI_TOKEN".into(), ui_capability);
            }
        }
        // Tokens are minted only for Alera-managed Agent tabs, never for a
        // generic interactive shell. A recovered worker without the current
        // Host proof fails closed until its next fresh Agent launch.
        let inbox = self.inbox.clone();
        let reader_session_id = session_id.clone();
        let session = Box::pin(Session::start(
            session_id.clone(),
            workspace_id,
            tab_id,
            working_directory,
            &self.runtime_dir,
            allow_reconnect,
            false, // explicit create/restart retains its existing mint policy
            &launch,
            cols,
            rows,
            self.config.scrollback_bytes as usize,
            &initial_scrollback,
            initial_output_stream_bytes,
            &self.history,
            move |instance_id, event| {
                forward_pty_event(&inbox, &reader_session_id, instance_id, event)
            },
        ))
        .await;
        let mut session = match session {
            Ok(session) => session,
            Err(error) => {
                self.mcp_ui.revoke(&session_id);
                return Err(error);
            }
        };
        session.verified_history_provider = verified_history_provider;
        if agent_tab && !session.recovered && session.verified_history_provider.is_none() {
            session.agent_identity.first_message_start = Some(session.output_stream_range().1);
        }
        session.agent_identity.declared = declared_agent;
        let probe = session.agent_identity.first_message_start.is_some()
            || session.recovered
            || session.agent_identity.resumed.is_some();
        self.sessions.insert(session_id, session);
        if probe {
            self.look_for_resumed_agent();
        } else {
            self.watch_agent_identity();
        }
        Ok(())
    }

    pub(super) async fn take_terminal_restart_state(
        &mut self,
        session_id: &str,
        workspace_id: &str,
        tab_id: &str,
        max_bytes: usize,
    ) -> (Vec<u8>, u64) {
        self.disarm_terminal_pulse(session_id);
        if let Some(mut dead) = self.sessions.remove(session_id) {
            let scrollback = dead.buffer.to_bytes();
            let output_stream_bytes = dead.output_stream_range().1;
            dead.terminate(false, &self.history, max_bytes).await;
            self.agent_presence.remove(session_id);
            return (scrollback, output_stream_bytes);
        }
        if let Some(restored) = Session::restore_exited(
            session_id.to_string(),
            workspace_id.to_string(),
            tab_id.to_string(),
            &self.history,
            max_bytes,
        )
        .await
        {
            return (restored.buffer.to_bytes(), restored.output_stream_range().1);
        }
        (Vec::new(), 0)
    }
}

pub(super) fn spawns_on_create(tab: &WorkspaceTabRecord) -> bool {
    tab.kind == "terminal"
        && tab.payload.get("spawnOnCreate").and_then(Value::as_bool) == Some(true)
}

async fn directory_exists_in_background(path: String) -> bool {
    tokio::task::spawn_blocking(move || std::path::Path::new(&path).is_dir())
        .await
        .unwrap_or(false)
}

fn same_spawn_on_create_target(
    expected: &WorkspaceTabRecord,
    current: Option<&WorkspaceTabRecord>,
    session_id: &str,
    original_directory: &str,
) -> bool {
    current.is_some_and(|current| {
        current.id == expected.id
            && current.kind == "terminal"
            && current.workspace_id == expected.workspace_id
            && terminal_session_id(current) == session_id
            && spawns_on_create(current)
            && current.payload["lastTerminalTabTransfer"]
                == expected.payload["lastTerminalTabTransfer"]
            && current.payload["terminalExecutionWorkingDirectory"].as_str()
                == Some(original_directory)
    })
}

fn apply_host_owned_tab_identity(
    launch: &mut TerminalHostLaunch,
    tab: &WorkspaceTabRecord,
    workspace_id: &str,
    tab_id: &str,
    session_id: &str,
) {
    if let Some(profile_id) = agent_profile_id(tab) {
        launch
            .environment
            .insert("ALERA_AGENT_PROFILE_ID".to_string(), profile_id.to_string());
    }
    if let Some(conversation_id) = tab.payload.get("conversationId").and_then(Value::as_str) {
        launch.environment.insert(
            "ALERA_AGENT_CONVERSATION_ID".to_string(),
            conversation_id.to_string(),
        );
    }
    if tab.payload.get("automationOwned").and_then(Value::as_bool) == Some(true) {
        if let Some(run_id) = tab.payload.get("automationRunId").and_then(Value::as_str) {
            // These values come from the host-owned tab record, never from a
            // launch request. They bind automation CLI calls to the exact PTY
            // that the host created for the run.
            launch
                .environment
                .insert("ALERA_AUTOMATION_RUN_ID".to_string(), run_id.to_string());
            launch
                .environment
                .insert("ALERA_WORKSPACE_ID".to_string(), workspace_id.to_string());
            launch
                .environment
                .insert("ALERA_TAB_ID".to_string(), tab_id.to_string());
            launch.environment.insert(
                "ALERA_TERMINAL_SESSION_ID".to_string(),
                session_id.to_string(),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use alera_core::runtime::{RuntimeStore, WorkspaceTabRecord};
    use chrono::Utc;
    use serde_json::json;

    use super::{
        apply_host_owned_tab_identity, directory_exists_in_background, same_spawn_on_create_target,
        TerminalSpawnPersistence, TerminalStartupTabPersistence,
    };
    use crate::terminal_host::protocol::TerminalHostLaunch;

    #[tokio::test]
    async fn spawn_persistence_can_be_tested_without_server_actor() {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        let persistence = TerminalSpawnPersistence::new(&store);

        assert!(persistence.list_workspaces().await.unwrap().is_empty());
        assert!(persistence
            .find_workspace("workspace")
            .await
            .unwrap()
            .is_none());

        let now = Utc::now();
        let saved = persistence
            .upsert_tab(WorkspaceTabRecord {
                id: "tab".into(),
                workspace_id: "workspace".into(),
                kind: "terminal".into(),
                title: "Terminal".into(),
                created_at: now,
                updated_at: now,
                payload: json!({"spawnOnCreate": true}),
            })
            .await
            .unwrap();
        assert_eq!(saved.id, "tab");
        assert_eq!(persistence.list_tabs("workspace").await.unwrap().len(), 1);

        persistence.remove_tab("tab").await.unwrap();
        assert!(persistence.list_tabs("workspace").await.unwrap().is_empty());
    }

    #[test]
    fn host_owned_tab_metadata_populates_terminal_launch_identity_environment() {
        let now = Utc::now();
        let tab = WorkspaceTabRecord {
            id: "tab".into(),
            workspace_id: "workspace".into(),
            kind: "terminal".into(),
            title: "Agent".into(),
            created_at: now,
            updated_at: now,
            payload: json!({
                "agentProfileId": "profile",
                "conversationId": "conversation",
                "automationOwned": true,
                "automationRunId": "run",
            }),
        };
        let mut launch = TerminalHostLaunch {
            label: "shell".into(),
            shell: "shell".into(),
            arguments: vec![],
            environment: Default::default(),
        };

        apply_host_owned_tab_identity(&mut launch, &tab, "workspace", "tab", "session");

        assert_eq!(launch.environment["ALERA_AGENT_PROFILE_ID"], "profile");
        assert_eq!(
            launch.environment["ALERA_AGENT_CONVERSATION_ID"],
            "conversation"
        );
        assert_eq!(launch.environment["ALERA_AUTOMATION_RUN_ID"], "run");
        assert_eq!(launch.environment["ALERA_WORKSPACE_ID"], "workspace");
        assert_eq!(launch.environment["ALERA_TAB_ID"], "tab");
        assert_eq!(launch.environment["ALERA_TERMINAL_SESSION_ID"], "session");
    }

    #[tokio::test]
    async fn moved_terminal_directory_is_checked_off_the_actor_and_missing_is_false() {
        let directory = tempfile::tempdir().unwrap();
        let existing = directory.path().to_string_lossy().into_owned();
        let missing = directory
            .path()
            .join("missing-original-directory")
            .to_string_lossy()
            .into_owned();

        assert!(directory_exists_in_background(existing).await);
        assert!(!directory_exists_in_background(missing).await);
    }

    #[test]
    fn moved_terminal_spawn_requires_the_same_persisted_owner_after_validation() {
        let now = Utc::now();
        let tab = WorkspaceTabRecord {
            id: "tab".into(),
            workspace_id: "workspace".into(),
            kind: "terminal".into(),
            title: "Terminal".into(),
            created_at: now,
            updated_at: now,
            payload: json!({
                "terminalSessionId": "session",
                "spawnOnCreate": true,
                "lastTerminalTabTransfer": {"id": "transfer-1"},
                "terminalExecutionWorkingDirectory": "C:/source",
            }),
        };

        assert!(same_spawn_on_create_target(
            &tab,
            Some(&tab),
            "session",
            "C:/source"
        ));
        assert!(!same_spawn_on_create_target(
            &tab,
            None,
            "session",
            "C:/source"
        ));
        let mut replaced = tab.clone();
        replaced.payload["lastTerminalTabTransfer"]["id"] = json!("transfer-2");
        assert!(!same_spawn_on_create_target(
            &tab,
            Some(&replaced),
            "session",
            "C:/source"
        ));
    }

    #[tokio::test]
    async fn one_shot_startup_fields_can_be_consumed_without_server_actor() {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        let now = Utc::now();
        let tab = store
            .upsert_workspace_tab(WorkspaceTabRecord {
                id: "tab".into(),
                workspace_id: "workspace".into(),
                kind: "terminal".into(),
                title: "Terminal".into(),
                created_at: now,
                updated_at: now,
                payload: json!({
                    "initialCommand": "echo once",
                    "initialCommandOnce": true,
                    "initialPrompt": "prompt once",
                    "initialPromptOnce": true,
                    "keep": "value",
                }),
            })
            .await
            .unwrap();
        let persistence = TerminalStartupTabPersistence::new(&store);

        let after_command = persistence
            .consume_initial_command(&tab)
            .await
            .unwrap()
            .unwrap();
        assert!(after_command.payload.get("initialCommand").is_none());
        assert!(after_command.payload.get("initialCommandOnce").is_none());
        assert_eq!(after_command.payload["initialPrompt"], "prompt once");
        assert_eq!(after_command.payload["initialPromptOnce"], true);
        assert_eq!(after_command.payload["keep"], "value");

        let after_prompt = persistence
            .consume_initial_prompt(&after_command)
            .await
            .unwrap()
            .unwrap();
        assert!(after_prompt.payload.get("initialPrompt").is_none());
        assert!(after_prompt.payload.get("initialPromptOnce").is_none());
        assert_eq!(after_prompt.payload["keep"], "value");

        let stored = store.find_workspace_tab("tab").await.unwrap().unwrap();
        assert_eq!(stored.payload, after_prompt.payload);
    }

    #[tokio::test]
    async fn consuming_stale_startup_snapshot_preserves_new_native_resume_id() {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        let now = Utc::now();
        let tab = store
            .upsert_workspace_tab(WorkspaceTabRecord {
                id: "tab".into(),
                workspace_id: "workspace".into(),
                kind: "terminal".into(),
                title: "Codex".into(),
                created_at: now,
                updated_at: now,
                payload: json!({
                    "agentType": "codex",
                    "initialPrompt": "one-shot",
                    "initialPromptOnce": true,
                }),
            })
            .await
            .unwrap();

        // The Hook arrives after the original startup Tab was read, before
        // one-shot delivery cleanup runs. Its UUID must survive the cleanup.
        let id = "550e8400-e29b-41d4-a716-446655440081";
        let mut updated = tab.clone();
        let mut state = super::super::agent_title_state::AgentTitleState::new(false);
        state.observe("codex", Some(id), "", 0);
        state.write(&mut updated);
        store.upsert_workspace_tab(updated).await.unwrap();

        let after_cleanup = TerminalStartupTabPersistence::new(&store)
            .consume_initial_prompt(&tab)
            .await
            .unwrap()
            .unwrap();
        assert!(after_cleanup.payload.get("initialPrompt").is_none());
        assert_eq!(
            super::super::terminal_startup_commands::provider_resume_id(&after_cleanup),
            Some(("codex", id.to_owned()))
        );
    }
}
