//! Live GPUI Editor inspection. Native Tab IDs are scoped to the registered
//! window and the never-reused EditorTabs instance, not a file path.
use super::*;
use alera_core::mcp_editor::{
    is_native_content_id, native_content_id, native_editor_catalog_title, native_editor_read,
    native_editor_search, parse_native_content_id, NativeContentKind, MAX_NATIVE_EDITOR_TABS,
};
use serde_json::{json, Value};

impl Workbench {
    fn mcp_native_editor_workspace(&self) -> Option<String> {
        select_registered_host_workspace(self.model.root(), &self.mcp_host_workspaces).ok()
    }

    fn mcp_native_editor_catalog(&self, cx: &App) -> Result<Value, &'static str> {
        let workspace = self
            .mcp_native_editor_workspace()
            .ok_or("workspace_missing")?;
        let mut items = Vec::new();
        let mut ids = std::collections::HashSet::new();
        for owner in self.all_editor_owners() {
            for (instance, label) in owner.read(cx).tab_instances() {
                if !ids.insert(instance) || items.len() >= MAX_NATIVE_EDITOR_TABS {
                    return Err("ui_not_ready");
                }
                items.push(json!({"instance":instance,"title":native_editor_catalog_title(&label.title),"dirty":label.dirty}));
            }
        }
        for tab in self.git_compare_tabs.entries() {
            items.push(json!({"instance":tab.instance,"kind":"gitFileCompare",
                "title":native_editor_catalog_title(&tab.title()),"dirty":false}));
        }
        for tab in &self.git_branch_range_tabs {
            items.push(json!({"instance":tab.instance,"kind":"gitBranchCompare",
                "title":native_editor_catalog_title(&tab.title()),"dirty":false}));
        }
        if items.len() > MAX_NATIVE_EDITOR_TABS {
            return Err("ui_not_ready");
        }
        items.sort_by_key(|item| {
            (
                item["kind"].as_str().unwrap_or("editor").to_owned(),
                item["instance"].as_u64().unwrap_or(0),
            )
        });
        Ok(json!({"workspaceId":workspace,"items":items}))
    }

    fn mcp_native_editor_target(
        &self,
        command: &NativeMcpUiCommand,
    ) -> Result<(NativeContentKind, u64), &'static str> {
        let id = command.arguments["tabId"].as_str().ok_or("tab_missing")?;
        let (window, kind, instance) = parse_native_content_id(id).ok_or("tab_missing")?;
        if window != self.mcp_ui_window_id
            || command.arguments["workspaceId"] != command.workspace_id
            || self.mcp_native_editor_workspace().as_deref() != Some(command.workspace_id.as_str())
        {
            return Err("workspace_missing");
        }
        Ok((kind, instance))
    }

    /// Select the exact existing comparison. No Git calculation or write is
    /// performed and the current Terminal input handoff guard still applies.
    fn focus_native_mcp_diff(
        &mut self,
        kind: NativeContentKind,
        instance: u64,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        let id = match kind {
            NativeContentKind::FileDiff => WorkbenchTabIdentity::GitFileCompare(instance),
            NativeContentKind::BranchDiff => WorkbenchTabIdentity::GitBranchCompare(instance),
            NativeContentKind::Editor => return Err("tab_missing"),
        };
        if !self.mixed_tab_is_current(&id, cx) {
            return Err("tab_missing");
        }
        if self.mixed_panes.active_in(self.mixed_panes.focused_pane()) != Some(&id)
            && !self.allow_terminal_handoff(cx)
        {
            return Err("not_visible");
        }
        self.sync_mixed_tabs(cx);
        self.mixed_panes.activate(&id);
        if self.mixed_panes.active_in(self.mixed_panes.focused_pane()) != Some(&id) {
            return Err("not_visible");
        }
        self.clear_dashboard_popup_state();
        self.global_agent_maximized = false;
        self.global_agent_history_open = false;
        self.agent_navigation.cancel();
        self.mixed_tab_context = None;
        if self.mixed_panes.tabs_in(PaneSlot::Primary).contains(&id) {
            self.center_git_diff_source = None;
            self.center_git_diff_hunk = None;
            self.center_git_conflict_request = self.center_git_conflict_request.wrapping_add(1);
            self.center_git_conflict = None;
        }
        self.git_graph_center_open = false;
        self.active_pinned_conflict = None;
        self.explorer_preview_active = false;
        self.git_original_active = false;
        self.mixed_tabs.select(&id);
        self.active_git_compare_tab = (kind == NativeContentKind::FileDiff).then_some(instance);
        self.active_branch_range_tab = (kind == NativeContentKind::BranchDiff).then_some(instance);
        self.clear_terminal_text_inputs(cx);
        self.save_mixed_pane_layout(cx);
        cx.notify();
        Ok(())
    }

    pub(super) fn handle_native_mcp_editor_command(
        &mut self,
        command: &NativeMcpUiCommand,
        cx: &mut Context<Self>,
    ) -> bool {
        let action = command.action.as_str();
        let native_tab = command.arguments["tabId"]
            .as_str()
            .is_some_and(is_native_content_id);
        if action != "list_native_editor_tabs"
            && !(native_tab
                && matches!(
                    action,
                    "read_editor_tab" | "search_editor_tab" | "select_tab"
                ))
        {
            return false;
        }
        if action == "select_tab" {
            let result = self
                .mcp_native_editor_target(command)
                .and_then(|(kind, instance)| {
                    if kind != NativeContentKind::Editor {
                        return self.focus_native_mcp_diff(kind, instance, cx);
                    }
                    if let Some((pane, _)) = self.editor_for_instance(instance, cx) {
                        if self.focus_editor_instance(pane, instance, cx) {
                            Ok(())
                        } else {
                            Err("not_visible")
                        }
                    } else if self.focus_detached_editor_instance_for_mcp(instance, cx) {
                        Ok(())
                    } else {
                        Err("tab_missing")
                    }
                });
            if let Some(bridge) = self.mcp_ui_bridge.as_mut() {
                let _ = match result {
                    Ok(()) => bridge.complete(
                        &command.request_id,
                        true,
                        command.arguments["tabId"].as_str(),
                        None,
                    ),
                    Err(error) => bridge.complete(&command.request_id, false, None, Some(error)),
                };
            }
            return true;
        }
        let result = if action == "list_native_editor_tabs" {
            self.mcp_native_editor_catalog(cx)
                .map(|value| (None, value))
        } else {
            self.mcp_native_editor_target(command)
                .and_then(|(kind, instance)| {
                    let editor_owner;
                    let diff_snapshot;
                    let (text, dirty) = match kind {
                        NativeContentKind::Editor => {
                            editor_owner = self
                                .all_editor_owners()
                                .find(|owner| owner.read(cx).contains_tab_instance(instance))
                                .ok_or("tab_missing")?;
                            let editor = editor_owner.read(cx);
                            // Never return stale text while Kit input is pending.
                            (
                                editor
                                    .navigation_content_for_instance(instance, cx)
                                    .ok_or("ui_not_ready")?,
                                editor.dirty_content_for_instance(instance).is_some(),
                            )
                        }
                        NativeContentKind::FileDiff => {
                            let tab = self.git_compare_tabs.get(instance).ok_or("tab_missing")?;
                            if tab.comparison.patch.len() > alera_core::mcp_editor::MAX_EDITOR_CHARS
                            {
                                return Err("ui_not_ready");
                            }
                            diff_snapshot = format!(
                                "File: {}\n{}",
                                tab.comparison.relative.display(),
                                tab.comparison.patch
                            );
                            (diff_snapshot.as_str(), false)
                        }
                        NativeContentKind::BranchDiff => {
                            let tab = self
                                .git_branch_range_tabs
                                .iter()
                                .find(|tab| tab.instance == instance)
                                .ok_or("tab_missing")?;
                            diff_snapshot = tab.mcp_loaded_diff_snapshot().ok_or("ui_not_ready")?;
                            (diff_snapshot.as_str(), false)
                        }
                    };
                    let content = match action {
                        "read_editor_tab" => native_editor_read(
                            text,
                            dirty,
                            command.arguments["offset"].as_u64().ok_or("ui_not_ready")?,
                            command.arguments["maxChars"]
                                .as_u64()
                                .ok_or("ui_not_ready")?,
                        ),
                        "search_editor_tab" => native_editor_search(
                            text,
                            dirty,
                            command.arguments["query"].as_str().ok_or("ui_not_ready")?,
                        ),
                        _ => None,
                    }
                    .ok_or("ui_not_ready")?;
                    let id = native_content_id(&self.mcp_ui_window_id, kind, instance)
                        .ok_or("tab_missing")?;
                    Ok((Some(id), content))
                })
        };
        if let Some(bridge) = self.mcp_ui_bridge.as_mut() {
            let _ = match result {
                Ok((id, result)) => {
                    bridge.complete_editor(&command.request_id, id.as_deref(), &result)
                }
                Err(error) => bridge.complete(&command.request_id, false, None, Some(error)),
            };
        }
        true
    }
}
