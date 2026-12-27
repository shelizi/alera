//! Classic default workbench shortcuts route through the same owners as clicks.
use super::*;

pub(super) fn classic_workbench_key_bindings() -> [KeyBinding; 47] {
    [
        KeyBinding::new("f5", ReloadWorkbenchDocument, Some("AleraGpuiEditor")),
        KeyBinding::new("ctrl-shift-w", CloseWorkbenchSplit, None),
        KeyBinding::new("cmd-shift-w", CloseWorkbenchSplit, None),
        KeyBinding::new("ctrl-shift-d", SplitWorkbenchRight, None),
        KeyBinding::new("cmd-d", SplitWorkbenchRight, None),
        KeyBinding::new("ctrl-alt-d", SplitWorkbenchDown, None),
        KeyBinding::new("cmd-shift-d", SplitWorkbenchDown, None),
        KeyBinding::new("ctrl-,", OpenWorkbenchSettings, None),
        KeyBinding::new("cmd-,", OpenWorkbenchSettings, None),
        KeyBinding::new("ctrl-b", ToggleProjectsSidebar, None),
        KeyBinding::new("cmd-b", ToggleProjectsSidebar, None),
        KeyBinding::new("ctrl-shift-m", ToggleManagementAgent, None),
        KeyBinding::new("cmd-shift-m", ToggleManagementAgent, None),
        KeyBinding::new("alt-left", NavigateWorkspaceBack, None),
        KeyBinding::new("cmd-[", NavigateWorkspaceBack, None),
        KeyBinding::new("alt-right", NavigateWorkspaceForward, None),
        KeyBinding::new("cmd-]", NavigateWorkspaceForward, None),
        KeyBinding::new("ctrl-tab", NextMixedTab, None),
        KeyBinding::new("cmd-shift-]", NextMixedTab, None),
        KeyBinding::new("cmd-alt-right", NextMixedTab, None),
        KeyBinding::new("ctrl-shift-tab", PreviousMixedTab, None),
        KeyBinding::new("cmd-shift-[", PreviousMixedTab, None),
        KeyBinding::new("cmd-alt-left", PreviousMixedTab, None),
        KeyBinding::new("ctrl-w", CloseMixedTab, None),
        KeyBinding::new("cmd-w", CloseMixedTab, None),
        KeyBinding::new("ctrl-t", NewWorkbenchTerminal, None),
        KeyBinding::new("cmd-t", NewWorkbenchTerminal, None),
        KeyBinding::new("ctrl-alt-b", ToggleAgentDashboard, None),
        KeyBinding::new("cmd-alt-b", ToggleAgentDashboard, None),
        KeyBinding::new("ctrl-1", SelectMixedTab1, None),
        KeyBinding::new("cmd-1", SelectMixedTab1, None),
        KeyBinding::new("ctrl-2", SelectMixedTab2, None),
        KeyBinding::new("cmd-2", SelectMixedTab2, None),
        KeyBinding::new("ctrl-3", SelectMixedTab3, None),
        KeyBinding::new("cmd-3", SelectMixedTab3, None),
        KeyBinding::new("ctrl-4", SelectMixedTab4, None),
        KeyBinding::new("cmd-4", SelectMixedTab4, None),
        KeyBinding::new("ctrl-5", SelectMixedTab5, None),
        KeyBinding::new("cmd-5", SelectMixedTab5, None),
        KeyBinding::new("ctrl-6", SelectMixedTab6, None),
        KeyBinding::new("cmd-6", SelectMixedTab6, None),
        KeyBinding::new("ctrl-7", SelectMixedTab7, None),
        KeyBinding::new("cmd-7", SelectMixedTab7, None),
        KeyBinding::new("ctrl-8", SelectMixedTab8, None),
        KeyBinding::new("cmd-8", SelectMixedTab8, None),
        KeyBinding::new("ctrl-9", SelectMixedTab9, None),
        KeyBinding::new("cmd-9", SelectMixedTab9, None),
    ]
}

impl Workbench {
    pub(super) fn workbench_shortcut_ready(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.shortcut_ready_beside_bots(window, cx)
            && !self.bot_chat_visible()
            && self.management_panel.as_ref().is_none_or(|panel| !panel.read(cx).is_docked())
    }

    /// Whether nothing covers the window, apart from the chats of Bots.
    pub(super) fn shortcut_ready_beside_bots(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        !window.has_active_dialog(cx)
            && self.settings_section.is_none()
            && self.quick_open.is_none()
            && self.explorer_action.is_none()
            && !self.sidebar_options_modal_open
            && self.global_agent_inspector.is_none()
    }

    pub(super) fn reload_document_shortcut(
        &mut self,
        _: &ReloadWorkbenchDocument,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.workbench_shortcut_ready(window, cx) || self.global_agent_maximized {
            return;
        }
        let pane = self.mixed_panes.focused_pane();
        if let Some(target) = self.mixed_panes.active_in(pane).cloned() {
            if self.mixed_editor_file(&target, cx).is_some() {
                self.run_mixed_tab_file_action(
                    &target,
                    MixedContextAction::ReloadDocument,
                    window,
                    cx,
                );
            }
        }
    }

    pub(super) fn split_input_handoff_ready(&self, cx: &App) -> bool {
        !self.terminal_key_sending
            && self.terminal_key_queue.is_empty()
            && !self.terminal_input.read(cx).composing()
            && !self.secondary_terminal_input.read(cx).composing()
            && self
                .all_editor_owners()
                .all(|editor| editor.read(cx).can_receive_tab(cx))
    }

    pub(super) fn can_request_directional_split(
        &self,
        origin: &WorkbenchTabIdentity,
        cx: &App,
    ) -> bool {
        !self.mixed_panes.has_secondary()
            && self.mixed_panes.tabs_in(PaneSlot::Primary).contains(origin)
            && self.mixed_tab_is_current(origin, cx)
            && self.directional_split_ready(cx)
    }

    fn directional_split_ready(&self, cx: &App) -> bool {
        !self.mixed_panes.has_secondary()
            && self.mixed_layout_restore.is_none()
            && !self.startup_preview_restore_pending
            && self.terminal_panes.secondary.is_none()
            && self.detached_host_window.is_none()
            && !self.terminal_create_flow.is_active()
            && !self.agent_launch_busy
            && !self.worktree_busy
            && !self.mcp_workspace_create_busy
            && self.terminals.tabs.len() < alera_gpui_desktop::terminal::MAX_OPEN_TABS
            && self.split_input_handoff_ready(cx)
    }

    pub(super) fn request_directional_split(
        &mut self,
        origin: &WorkbenchTabIdentity,
        direction: PaneDirection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.workbench_shortcut_ready(window, cx)
            || self.global_agent_maximized
            || !self.can_request_directional_split(origin, cx)
        {
            self.model
                .set_error_status(tr(self.settings_menu_locale, "Two-pane split unavailable"));
            cx.notify();
            return;
        }
        let Some(target) = PaneAttachGuard::capture_split(
            self.workspace_generation,
            origin,
            direction,
            &self.mixed_panes,
        ) else {
            return;
        };
        self.create_host_terminal_targeted(target, None, Some(window.window_handle()), cx);
    }

    /// The read-only preview owns the visible Primary surface whether or not
    /// there is also a mixed tab underneath it.
    pub(super) fn exposed_legacy_preview_ticket(&self) -> Option<u64> {
        if (!self.explorer_preview_active && !self.mixed_tabs.entries().is_empty())
            || self.git_original_active
            || self.center_git_conflict.is_some()
        {
            return None;
        }
        self.model.active_tab().and_then(|index| self.model.preview_tab_ticket(index))
    }

    pub(super) fn can_split_legacy_preview(&self, generation: u64, ticket: u64, cx: &App) -> bool {
        if self.global_agent_maximized
            || self.workspace_generation != generation
            || self.exposed_legacy_preview_ticket() != Some(ticket)
            || !self.directional_split_ready(cx)
        {
            return false;
        }
        match self.mixed_panes.active_in(PaneSlot::Primary) {
            Some(origin @ (WorkbenchTabIdentity::Editor { .. } | WorkbenchTabIdentity::Host(_))) => {
                self.can_request_directional_split(origin, cx)
            }
            None => self.mixed_panes.tabs_in(PaneSlot::Primary).is_empty(),
            _ => false,
        }
    }

    pub(super) fn request_legacy_preview_split(
        &mut self,
        generation: u64,
        ticket: u64,
        direction: PaneDirection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_split_legacy_preview(generation, ticket, cx)
            || !self.workbench_shortcut_ready(window, cx)
        {
            self.model.set_error_status(tr(self.settings_menu_locale, "Two-pane split unavailable"));
            cx.notify();
            return;
        }
        let target = match self.mixed_panes.active_in(PaneSlot::Primary) {
            Some(origin) => PaneAttachGuard::capture_preview_split(
                generation, origin, direction, &self.mixed_panes, ticket,
            ),
            None => PaneAttachGuard::capture_preview_only_split(
                generation, direction, &self.mixed_panes, ticket,
            ),
        };
        if let Some(target) = target {
            self.create_host_terminal_targeted(target, None, Some(window.window_handle()), cx);
        }
    }

    pub(super) fn directional_split_shortcut(
        &mut self,
        direction: PaneDirection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.workbench_shortcut_ready(window, cx) || self.global_agent_maximized {
            return;
        }
        if self.mixed_panes.focused_pane() == PaneSlot::Primary {
            if let Some(ticket) = self.exposed_legacy_preview_ticket() {
                self.request_legacy_preview_split(self.workspace_generation, ticket, direction, window, cx);
                return;
            }
        }
        if let Some(origin) = self
            .mixed_panes
            .active_in(self.mixed_panes.focused_pane())
            .cloned()
        {
            self.request_directional_split(&origin, direction, window, cx);
        } else {
            self.model
                .set_info_status(tr(self.settings_menu_locale, "Open a tab to split"));
            cx.notify();
        }
    }

    pub(super) fn close_split_shortcut(
        &mut self,
        _: &CloseWorkbenchSplit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.workbench_shortcut_ready(window, cx) || self.global_agent_maximized {
            return;
        }
        self.close_mixed_split_and_focus(window, cx);
    }

    pub(super) fn close_mixed_split_and_focus(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.mixed_panes.has_secondary() {
            if self.terminal_create_pane.as_ref().is_some_and(|pending| {
                pending.target.is_new_split()
                    && pending
                        .target
                        .still_valid(self.workspace_generation, &self.mixed_panes)
            }) {
                self.mixed_panes.invalidate_split_reservations();
                self.model.set_info_status(tr(
                    self.settings_menu_locale,
                    "Split placement canceled; any created terminal remains available",
                ));
                cx.notify();
            }
            return;
        }
        let active = self
            .mixed_panes
            .active_in(self.mixed_panes.focused_pane())
            .cloned();
        let preserve_primary_preview = self.exposed_legacy_preview_ticket().is_some()
            && self.mixed_panes.tabs_in(PaneSlot::Primary).is_empty();
        if preserve_primary_preview && !self.split_input_handoff_ready(cx) {
            return;
        }
        self.unsplit_mixed_panes(cx);
        if !self.mixed_panes.has_secondary() {
            if preserve_primary_preview {
                window.focus(&self.explorer_keyboard_focus, cx);
            } else if let Some(target) = active {
                self.focus_mixed_tab(&target, window, cx);
            }
        }
    }

    pub(super) fn can_add_project_shortcut(&self) -> bool {
        !self.picking_workspace && !self.worktree_busy && !self.mcp_workspace_create_busy
    }

    pub(super) fn add_project_shortcut(
        &mut self,
        _: &AddWorkbenchProject,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.workbench_shortcut_ready(window, cx) && self.can_add_project_shortcut() {
            self.pick_workspace(cx);
        }
    }

    pub(super) fn can_create_workspace_shortcut(&self) -> bool {
        !self.picking_workspace
            && !self.worktree_busy
            && !self.mcp_workspace_create_busy
            && self
                .project_tree_groups
                .iter()
                .any(|group| !group.worktrees.is_empty())
    }

    pub(super) fn create_workspace_shortcut(
        &mut self,
        _: &CreateWorkbenchWorkspace,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.workbench_shortcut_ready(window, cx) {
            return;
        }
        if !self.can_create_workspace_shortcut() {
            let message =
                if self.picking_workspace || self.worktree_busy || self.mcp_workspace_create_busy {
                    "Finish the current workspace operation first"
                } else {
                    "Add a Git Project First"
                };
            self.model
                .set_info_status(tr(self.settings_menu_locale, message));
            cx.notify();
            return;
        }
        // Match the existing sidebar entry: prefer the active Git project,
        // otherwise show its existing project selection / worktree dialog.
        let project = self
            .project_tree_groups
            .iter()
            .find(|group| group.is_active && !group.worktrees.is_empty())
            .map(|group| group.root.clone());
        self.open_new_sidebar_workspace(project, window, cx);
    }

    pub(super) fn can_open_workspace_external_editor(&self) -> bool {
        !self.external_workspace_launch_busy
            && !self.settings_shared_busy
            && self.settings_shared_error.is_none()
            && self
                .settings_extra_values
                .get("editor.externalEditor")
                .and_then(serde_json::Value::as_str)
                .is_some_and(|editor| matches!(editor, "zed" | "vscode"))
    }

    pub(super) fn open_workspace_external_editor_shortcut(
        &mut self,
        _: &OpenWorkspaceExternalEditor,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.workbench_shortcut_ready(window, cx) || !self.can_open_workspace_external_editor()
        {
            return;
        }
        self.launch_current_workspace_externally(false, cx);
    }

    /// Only invoked automatically after a confirmed interactive workspace
    /// creation and successful selection of that exact new checkout.
    pub(super) fn auto_open_created_workspace(&mut self, created: &Path, cx: &mut Context<Self>) {
        if !self.native_settings.external_editor_local.auto_open_new_workspaces {
            return;
        }
        if self.model.root() != created {
            // Preserve the original selection/dirty-buffer refusal rather
            // than launching a different checkout or retrying creation.
            let status = self.model.status().to_owned();
            self.model.set_status(format!("Workspace created, but not selected: {status}. Reopen it from Projects."));
            cx.notify();
            return;
        }
        self.launch_current_workspace_externally(true, cx);
    }

    fn launch_current_workspace_externally(&mut self, created: bool, cx: &mut Context<Self>) {
        if !self.can_open_workspace_external_editor()
            || (created && self.native_settings_store.is_none())
        {
            if created {
                self.model.set_status("Workspace created; automatic external open unavailable. Open it manually from Alera.");
                cx.notify();
            }
            return;
        }
        let Some(preferred) = self
            .settings_extra_values
            .get("editor.externalEditor")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
        else {
            return;
        };
        let root = self.model.root().to_path_buf();
        let generation = self.workspace_generation;
        let prefs = self.native_settings.external_editor_local.clone();
        let store = self.native_settings_store.clone();
        self.external_workspace_launch_busy = true;
        // Discovery can touch installation directories and PATH; do not
        // block rendering. Actual spawn is fenced by the captured workspace
        // and the verified preference immediately after discovery.
        cx.spawn(async move |view, cx| {
            let launch_root = root.clone();
            let selected = preferred.clone();
            let local=prefs.clone();
            let result = cx
                .background_spawn(async move {
                    if store.is_some_and(|store|!store.read().is_ok_and(|saved|saved.external_editor_local==local)){
                        return Err("Local external editor setting changed; reopen Settings and try again".into());
                    }
                    alera_gpui_desktop::git_external_open::prepare_local_workspace_external_editor_launch(
                        &launch_root,
                        &selected,
                        &local,
                    )
                })
                .await;
            view.update(cx, |view, cx| {
                view.external_workspace_launch_busy = false;
                if view.workspace_generation != generation || view.model.root() != root {
                    cx.notify();
                    return;
                }
                if !view.can_open_workspace_external_editor()
                    || (created && !view.native_settings.external_editor_local.auto_open_new_workspaces)
                    || view.native_settings.external_editor_local!=prefs
                    || view
                        .settings_extra_values
                        .get("editor.externalEditor")
                        .and_then(serde_json::Value::as_str)
                        != Some(preferred.as_str())
                {
                    view.model.set_info_status(if created {
                        "Workspace created; external editor preference changed. Open it manually.".to_owned()
                    } else {
                        tr(view.settings_menu_locale, "External editor context changed; try again").to_string()
                    });
                    cx.notify();
                    return;
                }
                match result.and_then(|launch| {
                    launch.launch()?;
                    Ok(launch.editor)
                }) {
                    Ok(editor) => view.model.set_success_status(format!(
                        "{}: {}",
                        if created { "Workspace created and opened in external editor".to_owned() }
                        else { tr(view.settings_menu_locale, "Opened workspace in external editor").to_string() },
                        if editor == "zed" { "Zed" } else { "VS Code" }
                    )),
                    Err(error) => view.model.set_error_status(format!(
                        "{}: {error}",
                        if created { "Workspace created, but external editor could not be opened".to_owned() }
                        else { tr(view.settings_menu_locale, "Cannot open workspace in external editor").to_string() },
                    )),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    pub(super) fn open_settings_shortcut(
        &mut self,
        _: &OpenWorkbenchSettings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.workbench_shortcut_ready(window, cx) {
            return;
        }
        if let Err(code) = self.show_native_settings_section("application", cx) {
            self.model
                .set_status(format!("Native settings unavailable: {code}"));
            cx.notify();
        }
    }

    pub(super) fn set_projects_sidebar_collapsed(
        &mut self,
        collapsed: bool,
        cx: &mut Context<Self>,
    ) {
        if self.projects_sidebar_collapsed != collapsed {
            self.projects_sidebar_collapsed = collapsed;
            self.save_sidebar_layout(cx);
            cx.notify();
        }
    }

    pub(super) fn toggle_projects_sidebar_shortcut(
        &mut self,
        _: &ToggleProjectsSidebar,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.workbench_shortcut_ready(window, cx) {
            self.set_projects_sidebar_collapsed(!self.projects_sidebar_collapsed, cx);
        }
    }

    pub(super) fn navigate_workspace_shortcut(
        &mut self,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.workbench_shortcut_ready(window, cx) {
            self.navigate_sidebar_history(forward, cx);
        }
    }

    pub(super) fn select_mixed_tab_shortcut(
        &mut self,
        shortcut: TabShortcut,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let step = match shortcut {
            TabShortcut::Next => Some(true),
            TabShortcut::Previous => Some(false),
            _ => None,
        };
        if step.is_some() && self.bot_tab_shortcut(step, window, cx) {
            return;
        }
        // The tabs stay in sight above a chat, so their keys keep working.
        let docked = self.management_panel.as_ref().is_some_and(|panel| panel.read(cx).is_docked());
        if docked || !self.shortcut_ready_beside_bots(window, cx) {
            return;
        }
        if let Some(target) = self.mixed_panes.shortcut_target(shortcut).cloned() {
            self.focus_mixed_tab(&target, window, cx);
        }
    }

    pub(super) fn close_mixed_tab_shortcut(
        &mut self,
        _: &CloseMixedTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.bot_tab_shortcut(None, window, cx) {
            return;
        }
        if !self.workbench_shortcut_ready(window, cx) || self.global_agent_maximized {
            return;
        }
        let pane = self.mixed_panes.focused_pane();
        if pane == PaneSlot::Primary {
            // Follow the primary viewport's render priority. A transient
            // preview must never close the hidden Editor or Host tab.
            if self.center_git_conflict_visible() {
                self.close_center_git_conflict(cx);
                return;
            }
            let mixed_git_view = matches!(
                self.mixed_panes.active_in(pane),
                Some(
                    WorkbenchTabIdentity::GitHistory
                        | WorkbenchTabIdentity::GitFileCompare(_)
                        | WorkbenchTabIdentity::GitWorkingDiff(_)
                        | WorkbenchTabIdentity::GitBranchCompare(_)
                        | WorkbenchTabIdentity::GitConflictCompare(_)
                | WorkbenchTabIdentity::MarkdownPreview(_)
                )
            );
            if !mixed_git_view {
                if self.git_original_active {
                    if let Some(instance) = self.git_original_tabs.active().map(|tab| tab.instance)
                    {
                        self.close_git_original_tab(instance, cx);
                        return;
                    }
                }
                if self.explorer_preview_active || self.mixed_tabs.entries().is_empty() {
                    if let Some(index) = self.model.active_tab() {
                        self.close_legacy_preview_tab(index, cx);
                        return;
                    }
                }
            }
        }
        if let Some(target) = self.mixed_panes.active_in(pane).cloned() {
            self.request_close_mixed_tab(&target, window, cx);
        }
    }

    pub(super) fn close_legacy_preview_tab(&mut self, index: usize, cx: &mut Context<Self>) {
        if index >= self.model.tabs().len() {
            return;
        }
        self.model.close_tab(index);
        if self.model.tabs().is_empty() {
            self.explorer_preview_active = false;
        }
        self.persist_preview_selection_change(true, cx);
        cx.notify();
    }

    pub(super) fn new_terminal_shortcut(
        &mut self,
        _: &NewWorkbenchTerminal,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.workbench_shortcut_ready(window, cx) {
            return;
        }
        let pane = self.mixed_panes.focused_pane();
        if let Some(target) =
            PaneAttachGuard::capture(self.workspace_generation, pane, &self.mixed_panes)
        {
            self.create_host_terminal_in_pane(target, cx);
        }
    }

    pub(super) fn toggle_dashboard_shortcut(
        &mut self,
        _: &ToggleAgentDashboard,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.workbench_shortcut_ready(window, cx) {
            return;
        }
        if self.global_agent_maximized && !self.global_agent_history_open {
            self.return_from_agent_dashboard(cx);
        } else {
            self.open_global_agent_dashboard(cx);
        }
    }

    pub(super) fn return_from_agent_dashboard(&mut self, cx: &mut Context<Self>) {
        self.clear_dashboard_popup_state();
        self.global_agent_maximized = false;
        self.global_agent_history_open = false;
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classic_workbench_key_bindings_construct() {
        assert_eq!(classic_workbench_key_bindings().len(), 47);
    }
}
