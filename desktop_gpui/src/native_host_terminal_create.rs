use super::*;

impl Workbench {
    /// Classic's New Tab menu lists installed Agent CLIs from PATH without
    /// needing a Host connection. Keep this slow scan off the UI thread.
    /// Inventory is machine-wide. Request IDs reject stale scan results.
    pub(super) fn refresh_installed_agent_clis(&mut self, cx: &mut Context<Self>) {
        if self.installed_agent_clis_loading {
            return;
        }
        self.installed_agent_clis_loading = true;
        self.installed_agent_clis_request = self.installed_agent_clis_request.wrapping_add(1);
        let request = self.installed_agent_clis_request;
        let paths = self
            .native_settings
            .agent_executable_paths
            .clone()
            .into_iter()
            .collect::<HashMap<_, _>>();
        cx.spawn(async move |view, cx| {
            let found = cx
                .background_spawn(async move { detect_installed_agent_clis(&paths) })
                .await;
            view.update(cx, |view, cx| {
                if view.installed_agent_clis_request != request {
                    return;
                }
                view.installed_agent_clis_loading = false;
                view.installed_agent_clis = found;
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    pub(super) fn refresh_agent_profiles(&mut self, cx: &mut Context<Self>) {
        if self.agent_profiles_loading {
            return;
        }
        if self.runtime_bridge.is_none() {
            self.runtime_bridge = RuntimeCliBridge::discover().ok();
        }
        let Some(bridge) = self.runtime_bridge.clone() else {
            self.agent_status = "Alera CLI not installed; cannot list Agent Profiles".into();
            cx.notify();
            return;
        };
        self.agent_profiles_loading = true;
        self.agent_profiles_request = self.agent_profiles_request.wrapping_add(1);
        let request = self.agent_profiles_request;
        let generation = self.workspace_generation;
        self.agent_status = "Listing Host Agent Profiles…".into();
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_spawn(async move { bridge.list_agent_profiles() })
                .await;
            view.update(cx, |view, cx| {
                if view.workspace_generation != generation || view.agent_profiles_request != request
                {
                    return;
                }
                view.agent_profiles_loading = false;
                match result {
                    Ok(profiles) => {
                        view.agent_status =
                            format!("{} Agent Profile(s) available", profiles.len());
                        if !view
                            .agent_selected_profile
                            .as_ref()
                            .is_some_and(|id| profiles.iter().any(|profile| profile.id == *id))
                        {
                            view.agent_selected_profile = view
                                .native_settings
                                .default_agent_profile_id
                                .as_ref()
                                .filter(|id| profiles.iter().any(|profile| &profile.id == *id))
                                .cloned()
                                .or_else(|| profiles.first().map(|profile| profile.id.clone()));
                        }
                        view.agent_profiles = profiles;
                        view.sync_agent_profile_editor(cx);
                    }
                    Err(error) => {
                        view.agent_profiles.clear();
                        view.agent_selected_profile = None;
                        view.agent_status = format!("Agent Profiles unavailable: {error}");
                        view.note_agent_profiles_unavailable(&error);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Classic's installed Agent menu starts a Host-owned PTY for the chosen
    /// adapter immediately. Configured Host Profiles remain a distinct entry.
    pub(super) fn prepare_detected_agent_in_pane(
        &mut self,
        agent_id: &str,
        target: &PaneAttachGuard,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !target.still_valid(self.workspace_generation, &self.mixed_panes) {
            self.model.set_status("Pane changed; reopen New Agent");
            cx.notify();
            return;
        }
        if !self
            .installed_agent_clis
            .iter()
            .any(|agent| agent.id == agent_id)
        {
            self.model
                .set_status("Agent availability changed; rescan installed Agents");
            cx.notify();
            return;
        }
        self.create_host_agent_in_pane(target.clone(), agent_id.to_owned(), cx);
    }

    fn launch_selected_agent(&mut self, cx: &mut Context<Self>) {
        if self.refuse_without_project(cx) {
            return;
        }
        if self.agent_launch_busy || self.agent_pending_tab.is_some() {
            self.agent_status =
                "Finish confirming the previous Agent tab first; use Refresh or Dismiss tracking"
                    .into();
            cx.notify();
            return;
        }
        let Some(profile_id) = self
            .agent_selected_profile
            .clone()
            .filter(|id| self.agent_profiles.iter().any(|profile| &profile.id == id))
        else {
            self.agent_status = "Select an existing Agent Profile first".into();
            cx.notify();
            return;
        };
        let input = self.agent_prompt_input.read(cx);
        if input.composing() {
            self.agent_status = "Finish IME composition before launching an Agent".into();
            cx.notify();
            return;
        }
        let prompt = input.query().trim().to_owned();
        if prompt.is_empty() {
            self.agent_status = "Enter a task prompt before starting the Agent".into();
            cx.notify();
            return;
        }
        let selected_pane = self.agent_launch_pane.clone().or_else(|| {
            PaneAttachGuard::capture(
                self.workspace_generation,
                self.mixed_panes.focused_pane(),
                &self.mixed_panes,
            )
        });
        let Some(selected_pane) = selected_pane else {
            self.agent_status = "Original pane changed; reopen + → Agent".into();
            cx.notify();
            return;
        };
        if !selected_pane.still_valid(self.workspace_generation, &self.mixed_panes) {
            self.agent_status = "Agent's original pane closed; reopen + → Agent".into();
            cx.notify();
            return;
        }
        self.agent_launch_pane = Some(selected_pane);
        if self.runtime_bridge.is_none() {
            self.runtime_bridge = RuntimeCliBridge::discover().ok();
        }
        let Some(bridge) = self.runtime_bridge.clone() else {
            self.agent_status = "Alera CLI not installed; cannot start Agent".into();
            cx.notify();
            return;
        };
        let root = self.model.root().to_path_buf();
        let generation = self.workspace_generation;
        self.agent_launch_busy = true;
        self.agent_launch_request = self.agent_launch_request.wrapping_add(1);
        let ticket = self.agent_launch_request;
        self.agent_status =
            "Checking registered Host workspace and launching selected Agent…".into();
        cx.notify();
        cx.spawn(async move |view, cx| {
            let result = cx.background_spawn(async move {
                let workspace_id = bridge.ensure_host_workspace_for_explicit_profile_launch(&root)?;
                bridge.launch_agent_profile(&profile_id, &workspace_id, &prompt)
            }).await;
            view.update(cx, |view, cx| {
                if view.workspace_generation != generation || view.agent_launch_request != ticket {
                    return;
                }
                view.agent_launch_busy = false;
                match result {
                    Ok(created) => {
                        view.agent_pending_tab = Some(created);
                        view.agent_prompt_input.update(cx, |input, cx| input.clear(cx));
                        view.agent_status = "Agent launched; confirming the exact Host tab identity…".into();
                        view.refresh_terminals(cx);
                    }
                    Err(error) => {
                        view.agent_launch_pane = None;
                        let guidance = classify_agent_profile_launch_failure(&error).guidance();
                        view.agent_status = format!(
                            "Agent launch not confirmed: {guidance} Check the registered Workspace or the New Tab recovery menu before retrying; the Host might have created the tab."
                        );
                        view.refresh_terminals(cx);
                    }
                }
                cx.notify();
            }).ok();
        }).detach();
    }

    /// Read-only GUI recovery: an unconfirmed Host create survives application
    /// restart and workspace switching. Never infer "not created" from a
    /// missing CLI reply or use a saved marker to auto-attach a session.
    pub(super) fn restore_host_create_journal(&mut self) {
        self.terminal_create_journal = None;
        self.terminal_create_inventory_verified = false;
        let Some(store) = self.session_store.as_ref() else {
            return;
        };
        match store.pending_host_create(self.model.root()) {
            Ok(Some(record)) => {
                if self.terminal_create_flow.restore_outcome_unknown() {
                    self.terminal_create_journal = Some(record);
                    self.terminals.status =
                        "Previous Host create unresolved; inspect existing sessions before acknowledging (no new PTY)"
                            .into();
                    self.model
                        .set_status("Host create interrupted; inspect the registered Workspace or the New Tab recovery menu");
                }
            }
            Err(error) => {
                self.terminal_create_flow.restore_outcome_unknown();
                self.terminals.status = format!(
                    "Host create recovery record unavailable: {error}. Do not retry; preserve the file"
                );
                self.model
                    .set_status("Host create recovery blocked; inspect local journal");
            }
            Ok(None) => {}
        }
    }

    /// Retire the matching marker only after exact Host confirmation or a
    /// proven pre-submit failure. A failed retire still blocks retries.
    pub(super) fn retire_host_create_journal(&mut self) {
        let Some(record) = self.terminal_create_journal.as_ref() else {
            return;
        };
        let Some(store) = self.session_store.as_ref() else {
            self.terminal_create_flow.restore_outcome_unknown();
            self.terminals.status =
                "Host create journal store unavailable; manual recovery required".into();
            return;
        };
        match store.resolve_host_create(self.model.root(), record) {
            Ok(()) => {
                self.terminal_create_journal = None;
                self.terminal_create_inventory_verified = false;
            }
            Err(error) => {
                self.terminal_create_flow.restore_outcome_unknown();
                self.terminals.status =
                    format!("Host create recovery marker could not be cleared: {error}");
            }
        }
    }

    pub(super) fn create_host_terminal_in_pane(&mut self, target: PaneAttachGuard, cx: &mut Context<Self>) {
        self.create_host_terminal_targeted(target, None, None, cx);
    }

    fn create_host_agent_in_pane(
        &mut self,
        target: PaneAttachGuard,
        agent_id: String,
        cx: &mut Context<Self>,
    ) {
        self.create_host_terminal_targeted(target, Some(agent_id), None, cx);
    }

    /// Match Classic's empty-workspace initialization once per selection.
    /// Defer until startup restoration is complete; an explicit manual launch
    /// or any existing view takes precedence. Host checks its durable tabs.
    pub(super) fn maybe_open_initial_workspace_terminal(&mut self, cx: &mut Context<Self>) {
        if !self.initial_terminal_pending
            || self.startup_editor_restore_pending
            || self.startup_preview_restore_pending
            || self.terminal_list_loading
        {
            return;
        }
        self.initial_terminal_pending = false;
        if self.no_project_open()
            || self.terminal_create_flow.is_active()
            || self.agent_launch_busy
            || self.agent_pending_tab.is_some()
            || self.global_agent_maximized
            || !self.terminals.tabs.is_empty()
            || self
                .terminal_layout_restore
                .as_ref()
                .is_some_and(|layout| !layout.tabs.is_empty())
            || !self.model.tabs().is_empty()
            || !self.mixed_panes.tabs_in(PaneSlot::Primary).is_empty()
            || !self.mixed_panes.tabs_in(PaneSlot::Secondary).is_empty()
        {
            return;
        }
        if let Some(target) = PaneAttachGuard::capture(
            self.workspace_generation,
            PaneSlot::Primary,
            &self.mixed_panes,
        ) {
            self.create_host_terminal_targeted_inner(target, None, None, true, cx);
        }
    }

    pub(super) fn create_host_terminal_targeted(
        &mut self,
        target: PaneAttachGuard,
        agent_id: Option<String>,
        split_focus_window: Option<gpui::AnyWindowHandle>,
        cx: &mut Context<Self>,
    ) {
        self.initial_terminal_pending = false;
        self.create_host_terminal_targeted_inner(target, agent_id, split_focus_window, false, cx);
    }

    fn create_host_terminal_targeted_inner(
        &mut self,
        target: PaneAttachGuard,
        agent_id: Option<String>,
        split_focus_window: Option<gpui::AnyWindowHandle>,
        initial_only: bool,
        cx: &mut Context<Self>,
    ) {
        if self.refuse_without_project(cx) {
            return;
        }
        if !self.host_pane_target_is_current(&target) {
            self.terminals.status = "Workbench pane changed; reopen the New Tab menu".into();
            cx.notify();
            return;
        }
        if self.terminal_create_flow.is_active() {
            if self.queue_terminal_create(&target, agent_id.as_deref(), cx) {
                return;
            }
            self.terminals.status =
                "A Host terminal request is pending; confirm, retry its listing, or cancel first"
                    .into();
            self.model
                .set_status("Host request pending; use the New Tab (+) recovery actions");
            self.refresh_terminals(cx);
            cx.notify();
            return;
        }
        if self.runtime_bridge.is_none() {
            self.runtime_bridge = RuntimeCliBridge::discover().ok();
        }
        let Some(bridge) = self.runtime_bridge.clone() else {
            // A Diff or Editor can hide the terminal-only status panel. The
            // primary status bar must still explain why explicit New Terminal
            // could not create a tab; never start a Host during smoke tests.
            self.terminals.status = "Alera CLI missing; cannot create Host terminal".into();
            self.model.set_status(if agent_id.is_some() {
                "New Agent unavailable: Alera CLI not found"
            } else {
                "New Terminal unavailable: Alera CLI not found"
            });
            cx.notify();
            return;
        };
        let root = self.model.root().to_path_buf();
        let agent_executable = agent_id.as_deref().and_then(|id| {
            self.installed_agent_clis
                .iter()
                .find(|agent| agent.id == id)
                .map(|agent| agent.executable_path.to_string_lossy().into_owned())
        });
        if agent_id.is_some() && agent_executable.is_none() {
            self.model
                .set_status("Installed Agent executable is no longer available; rescan");
            cx.notify();
            return;
        }
        let is_agent = agent_id.is_some();
        let generation = self.workspace_generation;
        // Commit a per-workspace, create_new + fsync journal BEFORE any
        // potentially side-effecting Host startup/create RPC. Even if this
        // window crashes or a second GPUI window races, no blind retry.
        let Some(store) = self.session_store.as_ref() else {
            self.terminals.status =
                "Cannot create Host PTY without durable Native recovery storage".into();
            self.model
                .set_status("Host create refused: persistent recovery storage unavailable");
            cx.notify();
            return;
        };
        let journal = match store.reserve_host_create(&root, agent_id.as_deref()) {
            Ok(record) => record,
            Err(error) => {
                self.restore_host_create_journal();
                self.terminals.status = format!(
                    "Host create blocked by recovery journal: {error}. Check the registered Workspace or the New Tab recovery menu; no new PTY issued"
                );
                self.model
                    .set_status("Unresolved Host create: inspect existing sessions before retry");
                self.refresh_terminals(cx);
                cx.notify();
                return;
            }
        };

        let Some(request_id) = self.terminal_create_flow.start_request() else {
            return;
        };
        self.terminal_create_journal = Some(journal);
        self.terminal_create_inventory_verified = false;
        self.terminal_create_pane = Some(PendingTerminalPane {
            request_id,
            target,
            expected_agent_id: agent_id.clone(),
            split_focus_window,
            initial_command: None,
        });
        self.terminals.status = if is_agent {
            "Checking registered Host workspace before launching Agent…"
        } else {
            "Checking registered Host workspaces before creating terminal…"
        }
        .into();
        self.model.set_status(self.terminals.status.clone());
        cx.notify();
        let shell_setting = self.native_settings.powershell7_executable_path.clone();
        let shell_store = self.native_settings_store.clone();
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_spawn(async move {
                    // New Terminal or intentional Workspace selection may
                    // start the CLI Host and register an existing checkout.
                    // Passive refresh/read/write never start a Host or PTY.
                    if cfg!(windows) && agent_id.is_none() {
                        if let Some(store)=shell_store {
                            let saved=store.read().map_err(alera_gpui_desktop::terminal_bootstrap::HostCreateFailure::NotSubmitted)?;
                            if saved.powershell7_executable_path!=shell_setting {
                                return Err(alera_gpui_desktop::terminal_bootstrap::HostCreateFailure::NotSubmitted(
                                    std::io::Error::other("PowerShell setting changed in another window; reopen settings")));
                            }
                        }
                        bridge.create_workbench_desktop_shell_tracked(&root,shell_setting.as_deref().unwrap_or("auto"),initial_only)
                    } else if initial_only {
                        bridge.ensure_initial_workbench_terminal_tracked(&root)
                    } else {
                        bridge.create_workbench_terminal_tracked(
                            &root,
                            agent_id.as_deref().zip(agent_executable.as_deref()),
                        ).map(Some)
                    }
                })
                .await;
            view.update(cx, |view, cx| {
                if view.workspace_generation != generation {
                    return;
                }
                match result {
                    Ok(None) => {
                        // Authoritative no-op: existing persisted tabs must
                        // not be replaced, even if their PTYs are stopped.
                        if !view.terminal_create_flow.fail_request(request_id) {
                            return;
                        }
                        view.terminal_create_pane = None;
                        view.retire_host_create_journal();
                        view.refresh_mcp_host_workspaces(cx);
                        view.refresh_terminals(cx);
                    }
                    Ok(Some(created)) => {
                        if !view
                            .terminal_create_flow
                            .finish_request(request_id, created)
                        {
                            // Canceled Host RPCs may still have created a PTY.
                            // Never auto-attach a stale response.
                            return;
                        }
                        if !view.terminal_create_pane.as_ref().is_some_and(|pending| pending.target.is_new_split()) {
                            view.center_view = CenterView::Terminal;
                        }
                        view.terminals.status = if is_agent {
                            "Host Agent started; confirming session identity (30s limit)…"
                        } else {
                            "Host terminal created; confirming session identity (30s limit)…"
                        }.into();
                        view.model.set_status(view.terminals.status.clone());
                        view.refresh_terminals(cx);
                    }
                    Err(alera_gpui_desktop::terminal_bootstrap::HostCreateFailure::NotSubmitted(error)) => {
                        if !view.terminal_create_flow.fail_request(request_id) {
                            return;
                        }
                        view.terminal_create_pane = None;
                        view.retire_host_create_journal();
                        let message = if view.terminal_create_flow.is_active() {
                            format!("Host preflight failed: {error}; recovery marker could not be retired")
                        } else {
                            format!("Host preflight failed: {error}; no PTY created, safe to retry")
                        };
                        view.terminals.status = message.clone();
                        view.model.set_status(message);
                    }
                    Err(alera_gpui_desktop::terminal_bootstrap::HostCreateFailure::OutcomeUnknown(error)) => {
                        // The pending pane intent must belong to this exact
                        // request, not a stale callback after pane reuse.
                        if !view.terminal_create_pane.as_ref().is_some_and(|pending| {
                            pending.request_id == request_id
                        }) {
                            return;
                        }

                        if !view.terminal_create_flow.mark_request_outcome_unknown(request_id) {
                            return;
                        }
                        view.terminals.status = if error.kind() == std::io::ErrorKind::InvalidData {
                            // The Host RPC may already have created a PTY,
                            // even when the CLI reply failed validation.
                            // Never encourage a second create as a retry.
                            format!(
                                "Host reply unverified: {error}. Inspect the registered Workspace or the New Tab recovery menu, then dismiss the pending request before another New Terminal."
                            )
                        } else {
                            format!("Host create outcome unknown: {error}. Inspect existing sessions, then dismiss the pending request before another PTY.")
                        };
                        view.model.set_status(view.terminals.status.clone());
                        // Re-list existing Host sessions, never create a second PTY.
                        view.refresh_terminals(cx);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn retry_host_terminal_confirmation(&mut self, cx: &mut Context<Self>) {
        if self.terminal_create_flow.retry_confirmation() {
            self.terminals.status = "Rechecking the existing Host terminal (no new PTY)…".into();
            self.refresh_terminals(cx);
            cx.notify();
        }
    }

    pub(super) fn cancel_host_terminal_confirmation(&mut self, cx: &mut Context<Self>) {
        if !self.terminal_create_flow.is_active() {
            return;
        }
        if self.terminal_create_flow.is_creating() {
            self.terminals.status =
                "Host create still in progress; wait for its result, do not create a duplicate"
                    .into();
            cx.notify();
            return;
        }
        if !self.terminal_create_inventory_verified {
            self.terminals.status =
                "Cannot dismiss until a fresh authenticated Host session list succeeds".into();
            self.refresh_terminals(cx);
            cx.notify();
            return;
        }
        let (Some(store), Some(record)) = (
            self.session_store.as_ref(),
            self.terminal_create_journal.as_ref(),
        ) else {
            self.terminals.status =
                "Recovery record unavailable; preserve it and inspect manually".into();
            cx.notify();
            return;
        };
        if let Err(error) = store.resolve_host_create(self.model.root(), record) {
            self.terminals.status =
                format!("Cannot clear recovery record: {error}; no new PTY allowed");
            cx.notify();
            return;
        }

        if self.terminal_create_flow.cancel() {
            self.terminal_create_journal = None;
            self.terminal_create_inventory_verified = false;
            self.terminal_create_pane = None;
            // Authenticated Host inventory was checked; acknowledgement
            // retires only the UI marker and never stops a Host PTY.
            self.terminals.status =
                "Acknowledged after Host inventory; existing PTYs remain available via Attach"
                    .into();
            self.model
                .set_status("Host request dismissed; New Tab is available again");
            cx.notify();
        }
    }
}
