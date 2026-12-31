use super::*;

impl Workbench {
    /// Register a separately identified Native window with an already
    /// running Host. Classic remains registered as its own App window.
    pub(super) fn connect_mcp_ui_bridge(&mut self, cx: &mut Context<Self>) {
        if self.mcp_ui_bridge.is_some() {
            return;
        }
        if self.runtime_bridge.is_none() {
            self.runtime_bridge = RuntimeCliBridge::discover().ok();
        }
        let Some(bridge) = self.runtime_bridge.as_ref() else {
            self.mcp_ui_status = "MCP: existing Alera CLI unavailable".into();
            cx.notify();
            return;
        };
        match bridge.start_native_mcp_ui(self.mcp_ui_window_id.clone()) {
            Ok(connection) => {
                self.mcp_ui_bridge = Some(connection);
                self.mcp_ui_status = "MCP: registering Native window…".into();
                self.mcp_ui_ready = false;
                self.refresh_mcp_host_workspaces(cx);
            }
            Err(error) => {
                self.mcp_ui_ready = false;
                self.mcp_ui_status = format!("MCP: {error}");
            }
        }
        cx.notify();
    }

    pub(super) fn refresh_mcp_host_workspaces(&mut self, cx: &mut Context<Self>) {
        if self.mcp_host_workspaces_loading {
            return;
        }
        let Some(bridge) = self.runtime_bridge.clone() else {
            return;
        };
        self.mcp_host_workspaces_loading = true;
        self.mcp_host_workspaces_request = self.mcp_host_workspaces_request.wrapping_add(1);
        let request = self.mcp_host_workspaces_request;
        let generation = self.workspace_generation;
        let store = self.session_store.clone();
        let known_orders = self.sidebar_tab_orders.known_ids();
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_spawn(async move {
                    bridge.list_registered_workspaces().map(|workspaces| {
                        let orders = store.map(|store| {
                            native_sidebar_tab_order_ui::load_saved_tab_orders(
                                &store,
                                &workspaces,
                                &known_orders,
                            )
                        });
                        (workspaces, orders.unwrap_or_default())
                    })
                })
                .await;
            view.update(cx, |view, cx| {
                if view.workspace_generation != generation
                    || view.mcp_host_workspaces_request != request
                {
                    return;
                }
                view.mcp_host_workspaces_loading = false;
                match result {
                    Ok((workspaces, orders)) => {
                        view.sidebar_tab_orders.add_saved(orders);
                        view.mcp_host_workspaces = workspaces;
                        view.reconcile_current_workspace_sessions(cx);
                    }
                    Err(_) => view.mcp_host_workspaces.clear(),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The Host authenticates the Agent and allowlists the path. Native
    /// independently rechecks its live Workspace registration and store,
    /// and acknowledges shared scalar settings only after Rust Host readback.
    /// Shared settings have one owner: Rust Runtime Host. The historical
    /// Native JSON store is migration-only and must never answer MCP get or
    /// update requests, including read-only safety and extended preferences.
    fn apply_native_mcp_setting(&mut self, command: &NativeMcpUiCommand, cx: &mut Context<Self>) {
        self.apply_shared_mcp_setting(command.clone(), cx);
    }

    /// Host has already authorized the target and parameters, but this window
    /// must independently confirm the target exists in its visible Workbench.
    /// Only implemented operations can produce a successful acknowledgment.
    fn apply_native_mcp_action(
        &mut self,
        command: &NativeMcpUiCommand,
        cx: &mut Context<Self>,
    ) -> Result<Option<String>, &'static str> {
        let target = self
            .mcp_host_workspaces
            .iter()
            .find(|workspace| workspace.id == command.workspace_id)
            .ok_or("workspace_missing")?;
        let target_path = dunce::canonicalize(&target.path).map_err(|_| "workspace_missing")?;
        if !target_path.is_dir() {
            return Err("workspace_missing");
        }

        if target_path != self.model.root() && command.action != "open_settings" {
            if !matches!(
                command.action.as_str(),
                "focus_workspace" | "open_file" | "reveal_file" | "select_tab" | "focus_agent"
            ) {
                return Err("not_visible");
            }
            self.switch_workspace_without_terminal(target_path.clone(), cx);
            if self.model.root() != target_path {
                return Err("not_visible");
            }
        }

        let args = command.arguments.as_object().ok_or("ui_not_ready")?;
        match command.action.as_str() {
            "open_settings" => {
                let section = args
                    .get("sectionId")
                    .and_then(|value| value.as_str())
                    .unwrap_or("application");
                self.show_native_settings_section(section, cx)?;
                self.model
                    .set_status(format!("Native Settings · {section}"));
                cx.notify();
                if self.settings_section.as_deref() == Some(section) {
                    Ok(None)
                } else {
                    Err("not_visible")
                }
            }
            "focus_workspace" => {
                if self.model.root() != target_path {
                    return Err("not_visible");
                }
                cx.notify();
                Ok(None)
            }
            "reveal_file" | "open_file" => {
                let relative = args
                    .get("relativePath")
                    .and_then(|path| path.as_str())
                    .ok_or("invalid_path")?;
                let relative_path = Path::new(relative);
                if !Self::valid_editor_layout_key(relative_path) || relative.len() > 1024 {
                    return Err("invalid_path");
                }
                let target_file = dunce::canonicalize(self.model.root().join(relative_path))
                    .map_err(|_| "file_missing")?;
                if !target_file.starts_with(self.model.root()) || !target_file.is_file() {
                    return Err("invalid_path");
                }
                if command.action == "reveal_file" {
                    let Some(tree) = self.tree.as_mut() else {
                        return Err("ui_not_ready");
                    };
                    if !tree.reveal(relative_path).map_err(|_| "not_visible")? {
                        return Err("not_visible");
                    }
                    self.tree_mode = true;
                    self.explorer_selection = Some(target_file);
                    cx.notify();
                    return Ok(None);
                }
                // Reuse the Host's already-authorized external-editor choice,
                // but independently enforce the workspace boundary and line/
                // column arguments before acknowledging a process spawn.
                let mode = args
                    .get("openMode")
                    .and_then(|value| value.as_str())
                    .unwrap_or("reuse");
                let editor_choice = args
                    .get("editor")
                    .and_then(|value| value.as_str())
                    .unwrap_or("alera");
                let line = args
                    .get("line")
                    .map(|value| value.as_u64().ok_or("invalid_path"))
                    .transpose()?;
                let column = args
                    .get("column")
                    .map(|value| value.as_u64().ok_or("invalid_path"))
                    .transpose()?;
                if column.is_some() && line.is_none() {
                    return Err("invalid_path");
                }
                if !matches!(mode, "reuse" | "new") || (editor_choice != "alera" && mode != "reuse")
                {
                    return Err("ui_not_ready");
                }
                if matches!(editor_choice, "zed" | "vscode") {
                    match alera_gpui_desktop::git_external_open::launch_mcp_external_editor(
                        self.model.root(),
                        relative_path,
                        editor_choice,
                        line,
                        column,
                    ) {
                        Ok(()) => {
                            self.model.set_status(format!(
                                "MCP: opened {} in {}",
                                relative_path.display(),
                                if editor_choice == "zed" {
                                    "Zed"
                                } else {
                                    "VS Code"
                                },
                            ));
                            cx.notify();
                            return Ok(None);
                        }
                        Err(error) => {
                            self.model
                                .set_status(format!("MCP external editor unavailable: {error}"));
                            cx.notify();
                            return Err("ui_not_ready");
                        }
                    }
                }
                if editor_choice != "alera" {
                    return Err("ui_not_ready");
                }
                let already_open = self.editor_instance_for_path(&target_file, cx).is_some()
                    || self.detached_editor_for_path(&target_file, cx).is_some();
                // "new" is a real new file-backed Tab when this path has no
                // editor. Reopening an already-editable path as another
                // mutable buffer is not safe in Native's two-pane document
                // ownership model; reject rather than fake a new Tab.
                let requires_new = match native_mcp_file_open_requires_new(mode, already_open) {
                    Ok(create) => create,
                    Err(code) => {
                        if mode == "new" && already_open {
                            self.model.set_status(
                                "This file already has a writable Editor tab. Native cannot create a second independent writable buffer; use openMode=reuse.",
                            );
                            cx.notify();
                        }
                        return Err(code);
                    }
                };
                let location = if let Some(line) = line {
                    let line: usize = line.try_into().map_err(|_| "invalid_path")?;
                    let column: usize =
                        column.unwrap_or(1).try_into().map_err(|_| "invalid_path")?;
                    if line == 0 || column == 0 {
                        return Err("invalid_path");
                    }
                    Some((line, column))
                } else {
                    None
                };
                if let Some(focused) = self.focus_detached_editor_path(&target_file, location, cx) {
                    return if focused {
                        Ok(None)
                    } else {
                        Err("not_visible")
                    };
                }
                self.open_main_working_editor_path(&target_file, cx)?;
                let Some(editor) = self.focused_editor() else {
                    return Err("ui_not_ready");
                };
                if editor.read(cx).document().path() != Some(target_file.as_path())
                    || self.center_view != CenterView::Editor
                    || (requires_new && self.editor_instance_for_path(&target_file, cx).is_none())
                {
                    return Err("not_visible");
                }
                if let Some(line) = line {
                    let line: usize = line.try_into().map_err(|_| "invalid_path")?;
                    let column: usize =
                        column.unwrap_or(1).try_into().map_err(|_| "invalid_path")?;
                    if line == 0 || column == 0 {
                        return Err("invalid_path");
                    }
                    editor
                        .update(cx, |editor, cx| {
                            editor.navigate_to_content_hit(&target_file, line, column, cx)
                        })
                        .map_err(|_| "not_visible")?;
                }
                cx.notify();
                Ok(None)
            }
            "select_tab" | "focus_agent" => {
                let tab_id = args
                    .get("tabId")
                    .and_then(|id| id.as_str())
                    .ok_or("tab_missing")?;
                if self.terminals.session_list_is_stale() {
                    return Err("tab_missing");
                }
                let handle = matching_host_tab_handle(command, &self.terminals.sessions)
                    .ok_or("tab_missing")?
                    .to_owned();
                self.select_terminal(handle.clone(), cx);
                let active = self
                    .terminals
                    .active_tab
                    .and_then(|index| self.terminals.tabs.get(index))
                    .is_some_and(|tab| tab.handle == handle);
                if !active {
                    return Err("not_visible");
                }
                Ok(Some(tab_id.to_owned()))
            }
            // Background Git Graph selection, compare and creation paths all
            // have dedicated request-ticket owners and deferred receipts.
            _ => Err("ui_not_ready"),
        }
    }

    fn start_native_mcp_git_graph(&mut self, command: NativeMcpUiCommand, cx: &mut Context<Self>) {
        let registered = self.mcp_host_workspaces.iter().any(|workspace| {
            workspace.id == command.workspace_id
                && dunce::canonicalize(&workspace.path).ok().as_deref() == Some(self.model.root())
        });
        let args = command.arguments.as_object();
        let supported = args.is_some_and(|args| {
            args.keys().all(|key| {
                matches!(
                    key.as_str(),
                    "allBranches" | "favoritesOnly" | "selectedRef" | "filePath" | "gitDiffRoot"
                )
            }) && ["allBranches", "favoritesOnly"]
                .into_iter()
                .all(|key| args.get(key).is_none_or(serde_json::Value::is_boolean))
                && args.get("selectedRef").is_none_or(|value| {
                    value.as_str().is_some_and(|name| {
                        !name.is_empty() && name.len() <= 128 && !name.chars().any(char::is_control)
                    })
                })
                && ["filePath", "gitDiffRoot"].into_iter().all(|key| {
                    args.get(key).is_none_or(|value| {
                        value.as_str().is_some_and(|path| {
                            !path.is_empty()
                                && path.len() <= 1024
                                && !path.chars().any(char::is_control)
                        })
                    })
                })
        });
        if !registered || !supported {
            if let Some(bridge) = self.mcp_ui_bridge.as_mut() {
                let _ = bridge.complete(
                    &command.request_id,
                    false,
                    None,
                    Some(if !registered {
                        "workspace_missing"
                    } else {
                        "ui_not_ready"
                    }),
                );
            }
            return;
        }
        if self.mixed_panes.active_in(self.mixed_panes.focused_pane())
            != Some(&WorkbenchTabIdentity::GitHistory)
            && !self.allow_terminal_handoff(cx)
        {
            if let Some(bridge) = self.mcp_ui_bridge.as_mut() {
                let _ = bridge.complete(&command.request_id, false, None, Some("not_visible"));
            }
            return;
        }
        let args = command
            .arguments
            .as_object()
            .expect("validated graph arguments");
        self.git_history_options.all_branches = args
            .get("allBranches")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(self.git_history_options.all_branches);
        self.git_history_options.favorites_only = args
            .get("favoritesOnly")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(self.git_history_options.favorites_only);
        if self.git_history_options.favorites_only {
            self.git_history_options.all_branches = true;
        }
        self.git_history_options.selected_ref = args
            .get("selectedRef")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned);
        self.git_history_options.file_path = args
            .get("filePath")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned);
        self.git_history_options.git_diff_root = args
            .get("gitDiffRoot")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned);
        self.activate_center_git_graph_tab(cx);
        self.load_git_history(Some(command), cx);
    }

    pub(super) fn shows_mcp_workspace(&self, workspace_id: &str) -> bool {
        !self.bot_chat_visible()
            && !self.global_agent_maximized
            && self.mcp_host_workspaces.iter().any(|workspace| {
                workspace.id == workspace_id
                    && dunce::canonicalize(&workspace.path)
                        .is_ok_and(|path| path == self.model.root())
            })
    }

    /// Use the Host-owned workflow and only select from the caller's view.
    fn start_native_mcp_workspace_create(
        &mut self,
        command: NativeMcpUiCommand,
        cx: &mut Context<Self>,
    ) {
        // The Host already verified the caller. The last-used window can be
        // showing a different Workspace, or none, when it receives creation.
        let request = HostManagedWorkspaceRequest::from_host_arguments(&command.arguments);
        let select = self.shows_mcp_workspace(&command.workspace_id);
        let blocked = self.mcp_workspace_create_busy
            || self.worktree_busy
            || (select && self.workspace_leave_refusal(true, cx).is_some());
        let Some(bridge) = self.runtime_bridge.clone() else {
            if let Some(mcp) = self.mcp_ui_bridge.as_mut() {
                let _ = mcp.complete(&command.request_id, false, None, Some("ui_not_ready"));
            }
            return;
        };
        if request.is_err() || blocked {
            if let Some(mcp) = self.mcp_ui_bridge.as_mut() {
                let code = if blocked {
                    "ui_not_ready"
                } else {
                    "workspace_create_failed"
                };
                let _ = mcp.complete(&command.request_id, false, None, Some(code));
            }
            return;
        }
        let request = request.expect("Host Workspace args checked");
        self.mcp_workspace_create_busy = true;
        self.mcp_workspace_create_request = self.mcp_workspace_create_request.wrapping_add(1);
        let ticket = self.mcp_workspace_create_request;
        let generation = self.workspace_generation;
        if select {
            self.model
                .set_status("Creating Host-managed Workspace for MCP Agent…");
        }
        cx.notify();
        cx.spawn(async move |view, cx| {
            let result = cx.background_spawn(async move { bridge.create_mcp_workspace(&request) }).await;
            view.update(cx, |view, cx| {
                if view.mcp_workspace_create_request != ticket {
                    return;
                }
                view.mcp_workspace_create_busy = false;
                let select = select
                    && view.workspace_generation == generation
                    && view.shows_mcp_workspace(&command.workspace_id);
                match result {
                    Ok(created) => {
                        if select {
                            view.switch_workspace(created.path.clone(), cx);
                        } else {
                            view.refresh_mcp_host_workspaces(cx);
                        }
                        if !select || view.model.root() == created.path {
                            if let Some(mcp) = view.mcp_ui_bridge.as_mut() {
                                if mcp.complete_workspace(&command.request_id, &created.id).is_err() {
                                    view.model.set_status("MCP: could not acknowledge Host UI request");
                                } else if select {
                                    view.model.set_status("Host-managed MCP Workspace created and selected");
                                }
                            }
                        } else {
                            view.model.set_status("Host created the Workspace, but Native did not switch. Reopen it from Projects; do not create a duplicate");
                            if let Some(mcp) = view.mcp_ui_bridge.as_mut() {
                                let _ = mcp.complete(&command.request_id, false, None, Some("not_visible"));
                            }
                        }
                    }
                    Err(error) => {
                        view.model.set_status(format!("MCP Workspace creation not confirmed: {error}; check Host workspaces before retrying"));
                        if let Some(mcp) = view.mcp_ui_bridge.as_mut() {
                            let _ = mcp.complete(&command.request_id, false, None, Some("workspace_create_failed"));
                        }
                    }
                }
                cx.notify();
            }).ok();
        }).detach();
    }

    /// A deferred Host UI receipt. The comparison must be computed on a
    /// worker and actually installed in the visible Git pane before success.
    fn start_native_mcp_compare(&mut self, command: NativeMcpUiCommand, cx: &mut Context<Self>) {
        let authorized_root = self
            .mcp_host_workspaces
            .iter()
            .find(|entry| entry.id == command.workspace_id)
            .and_then(|entry| dunce::canonicalize(&entry.path).ok());
        let valid_workspace = authorized_root.as_deref() == Some(self.model.root());
        let arguments = command.arguments.as_object();
        let refs = arguments.and_then(|args| {
            Some((
                args.get("baseRef")?.as_str()?.to_owned(),
                args.get("headRef")?.as_str()?.to_owned(),
                args.get("gitDiffRoot")
                    .and_then(|value| value.as_str())
                    .map(str::to_owned),
            ))
        });
        if !valid_workspace || refs.is_none() || self.mcp_compare_busy || self.git_diff_loading {
            if let Some(bridge) = self.mcp_ui_bridge.as_mut() {
                let _ = bridge.complete(
                    &command.request_id,
                    false,
                    None,
                    Some(if !valid_workspace {
                        "workspace_missing"
                    } else {
                        "ui_not_ready"
                    }),
                );
            }
            return;
        }
        let (base, head, scope) = refs.expect("refs checked");
        if !self.start_branch_range_tab(base, head, scope, Some(command.clone()), cx) {
            if let Some(bridge) = self.mcp_ui_bridge.as_mut() {
                let _ = bridge.complete(&command.request_id, false, None, Some("not_visible"));
            }
        }
    }

    fn finish_native_mcp_action(
        &mut self,
        command: &NativeMcpUiCommand,
        result: Result<Option<String>, &'static str>,
    ) {
        let (applied, tab_id, error) = match result {
            Ok(tab_id) => (true, tab_id, None),
            Err(code) => (false, None, Some(code)),
        };
        if let Some(bridge) = self.mcp_ui_bridge.as_mut() {
            if bridge
                .complete(&command.request_id, applied, tab_id.as_deref(), error)
                .is_err()
            {
                self.mcp_ui_status = "MCP: could not acknowledge Host UI request".into();
            } else if !applied {
                self.mcp_ui_status =
                    "MCP: UI command refused; unsupported or invisible target".into();
            }
        }
    }

    fn poll_pending_native_mcp_terminal_focus(&mut self, cx: &mut Context<Self>) {
        use alera_gpui_desktop::mcp_ui_bridge::NativeMcpTerminalFocusReadiness;
        if self.mcp_ui_bridge.is_none() {
            self.mcp_pending_terminal_focus.clear();
            return;
        }
        let pending = std::mem::take(&mut self.mcp_pending_terminal_focus);
        if pending.is_empty() {
            return;
        }
        for request in pending {
            match request.readiness(
                self.workspace_generation,
                Instant::now(),
                self.terminals.session_list_is_stale(),
                &self.terminals.sessions,
            ) {
                NativeMcpTerminalFocusReadiness::Wait => {
                    self.mcp_pending_terminal_focus.push(request)
                }
                NativeMcpTerminalFocusReadiness::Ready => {
                    let result = self.apply_native_mcp_action(&request.command, cx);
                    self.finish_native_mcp_action(&request.command, result);
                }
                NativeMcpTerminalFocusReadiness::Refused(code) => {
                    self.finish_native_mcp_action(&request.command, Err(code));
                }
            }
        }
        if !self.mcp_pending_terminal_focus.is_empty() {
            self.refresh_terminals(cx);
        }
        cx.notify();
    }

    pub(super) fn poll_native_mcp_commands(&mut self, cx: &mut Context<Self>) {
        let events = self
            .mcp_ui_bridge
            .as_mut()
            .map(NativeMcpUiBridge::take_events)
            .unwrap_or_default();
        if events.is_empty() {
            self.poll_pending_native_mcp_terminal_focus(cx);
            return;
        }
        for event in events {
            match event {
                NativeMcpUiEvent::Ready => {
                    self.mcp_ui_ready = true;
                    self.mcp_ui_status = "MCP: Native window registered with Host".into();
                    self.refresh_mcp_host_workspaces(cx);
                }
                NativeMcpUiEvent::Command(command) => {
                    if self.handle_native_mcp_editor_command(&command, cx) {
                        continue;
                    }
                    if matches!(command.action.as_str(), "get_setting" | "update_setting") {
                        self.apply_native_mcp_setting(&command, cx);
                        continue;
                    }
                    if command.action == "create_workspace" {
                        self.start_native_mcp_workspace_create(command, cx);
                        continue;
                    }
                    if command.action == "compare_branches" {
                        self.start_native_mcp_compare(command, cx);
                        continue;
                    }
                    if command.action == "open_git_graph" {
                        self.start_native_mcp_git_graph(command, cx);
                        continue;
                    }
                    let result = self.apply_native_mcp_action(&command, cx);
                    if result == Err("tab_missing")
                        && matches!(command.action.as_str(), "focus_agent" | "select_tab")
                        && self.mcp_pending_terminal_focus.len() < 16
                    {
                        // Host already validated this request, but the window
                        // may have an older inventory. Reuse the normal
                        // session-list owner; do not create or attach a new PTY.
                        let pending =
                            alera_gpui_desktop::mcp_ui_bridge::PendingNativeMcpTerminalFocus::new(
                                command,
                                self.workspace_generation,
                                Instant::now(),
                            );
                        self.mcp_pending_terminal_focus.push(pending);
                        self.refresh_terminals(cx);
                        continue;
                    }
                    self.finish_native_mcp_action(&command, result);
                }
                NativeMcpUiEvent::Disconnected => {
                    self.mcp_ui_ready = false;
                    self.mcp_ui_bridge = None;
                    self.mcp_pending_terminal_focus.clear();
                    self.mcp_ui_status = "MCP: Host window relay disconnected".into();
                }
            }
        }
        self.poll_pending_native_mcp_terminal_focus(cx);
        cx.notify();
    }
}
