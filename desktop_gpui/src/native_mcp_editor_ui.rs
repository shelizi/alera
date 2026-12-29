//! Live GPUI Editor inspection. Native Tab IDs are scoped to the registered
//! window and the never-reused EditorTabs instance, not a file path.
use super::*;
use alera_core::mcp_editor::{
    is_native_content_id, native_content_id, native_editor_catalog_title, native_editor_read,
    native_editor_search, parse_native_content_id, NativeContentKind, MAX_NATIVE_EDITOR_TABS,
};
use serde_json::{json, Value};

/// Worktree diffs are listed as file comparisons, a kind every running host
/// knows. This bit keeps their numbers apart from those of the comparisons.
const WORKING_DIFF_INSTANCE: u64 = 1 << 40;

fn working_diff_instance(kind: NativeContentKind, instance: u64) -> Option<u64> {
    (kind == NativeContentKind::FileDiff && instance > WORKING_DIFF_INSTANCE).then(|| instance - WORKING_DIFF_INSTANCE)
}

/// Add tabs while the list still fits its transport. Newer tabs go first, so
/// a full list leaves the oldest out instead of failing as a whole.
fn append_fitting(workspace: &str, items: &mut Vec<Value>, optional: impl Iterator<Item = Value>) {
    for item in optional {
        items.push(item);
        if !alera_core::mcp_editor::validate_native_editor_catalog(&json!({"workspaceId":workspace,"items":items})) {
            items.pop();
            return;
        }
    }
}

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
                if self.is_private_editor(instance, cx) {
                    continue;
                }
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
        let comparison = |tab: &native_branch_range_ui::NativeBranchRangeTab| json!({"instance":tab.instance,"kind":"gitBranchCompare",
            "title":native_editor_catalog_title(&tab.title(self.settings_menu_locale)),"dirty":false});
        items.extend(self.git_branch_range_tabs.iter().filter(|tab| !tab.is_commit()).map(comparison));
        for tab in self.git_original_tabs.entries() {
            items.push(json!({"instance":tab.instance,"kind":"gitOriginal",
                "title":native_editor_catalog_title(&tab.title()),"dirty":false}));
        }
        for tab in self.pinned_conflict_tabs.entries() {
            if tab.mcp_snapshot(self.workspace_generation).is_none() {
                continue;
            }
            items.push(json!({"instance":tab.instance,"kind":"gitConflictCompare",
                "title":native_editor_catalog_title(&tab.title()),"dirty":false}));
        }
        if self.git_history_tab_open {
            if let Some(instance) = self.mcp_git_history_instance.current() {
                items.push(json!({"instance":instance,"kind":"gitHistory","title":"Git Graph","dirty":false}));
            }
        }
        if items.len() > MAX_NATIVE_EDITOR_TABS {
            return Err("ui_not_ready");
        }
        append_fitting(&workspace, &mut items, self.working_diffs.entries().iter().rev().map(|tab|
            json!({"instance":WORKING_DIFF_INSTANCE + tab.instance,"kind":"gitFileCompare",
                "title":native_editor_catalog_title(&tab.key.title(self.settings_menu_locale)),"dirty":false})));
        append_fitting(&workspace, &mut items,
            self.git_branch_range_tabs.iter().rev().filter(|tab| tab.is_commit()).map(comparison));
        items.sort_by_key(|item| {
            (
                item["kind"].as_str().unwrap_or("editor").to_owned(),
                item["instance"].as_u64().unwrap_or(0),
            )
        });
        let catalog = json!({"workspaceId":workspace,"items":items});
        if !alera_core::mcp_editor::validate_native_editor_catalog(&catalog) {
            return Err("ui_not_ready");
        }
        Ok(catalog)
    }

    /// Keep the runtime-only singleton ID in sync with all real open/close
    /// and restore transitions; the layout's identity remains unchanged.
    pub(super) fn set_mcp_git_history_tab_open(&mut self, open: bool) {
        self.mcp_git_history_instance.set_open(open);
        self.git_history_tab_open = open;
    }

    fn mcp_native_editor_target(
        &self,
        command: &NativeMcpUiCommand,
        cx: &App,
    ) -> Result<(NativeContentKind, u64), &'static str> {
        let id = command.arguments["tabId"].as_str().ok_or("tab_missing")?;
        let (window, kind, instance) = parse_native_content_id(id).ok_or("tab_missing")?;
        if window != self.mcp_ui_window_id
            || command.arguments["workspaceId"] != command.workspace_id
            || self.mcp_native_editor_workspace().as_deref() != Some(command.workspace_id.as_str())
        {
            return Err("workspace_missing");
        }
        if kind == NativeContentKind::Editor && self.is_private_editor(instance, cx) {
            return Err("tab_missing");
        }
        Ok((kind, instance))
    }

    /// The user dropped a file from outside the project into the window. That
    /// does not let agents read it.
    pub(super) fn is_private_editor(&self, instance: u64, cx: &App) -> bool {
        self.outside_editor_file(
            &WorkbenchTabIdentity::Editor { editor_epoch: self.editor_epoch, instance }, cx,
        ).is_some()
    }

    /// Select the exact existing comparison. No Git calculation or write is
    /// performed and the current Terminal input handoff guard still applies.
    fn focus_native_mcp_diff(
        &mut self,
        kind: NativeContentKind,
        instance: u64,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        let working = working_diff_instance(kind, instance);
        let id = match kind {
            NativeContentKind::FileDiff if working.is_some() => WorkbenchTabIdentity::GitWorkingDiff(instance - WORKING_DIFF_INSTANCE),
            NativeContentKind::FileDiff => WorkbenchTabIdentity::GitFileCompare(instance),
            NativeContentKind::BranchDiff => WorkbenchTabIdentity::GitBranchCompare(instance),
            NativeContentKind::ConflictDiff => {
                self.pinned_conflict_tabs
                    .get(instance)
                    .and_then(|tab| tab.mcp_snapshot(self.workspace_generation))
                    .ok_or("tab_missing")?;
                WorkbenchTabIdentity::GitConflictCompare(instance)
            }
            NativeContentKind::GitHistory => {
                if !self.git_history_tab_open
                    || !self.git_history_open
                    || self.mcp_git_history_instance.current() != Some(instance)
                {
                    return Err("tab_missing");
                }
                WorkbenchTabIdentity::GitHistory
            }
            NativeContentKind::Editor | NativeContentKind::GitOriginal => {
                return Err("tab_missing")
            }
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
        self.uncover_workspace();
        self.global_agent_history_open = false;
        self.agent_navigation.cancel();
        self.mixed_tab_context = None;
        if self.mixed_panes.tabs_in(PaneSlot::Primary).contains(&id) {
            self.center_git_conflict_request = self.center_git_conflict_request.wrapping_add(1);
            self.center_git_conflict = None;
        }
        self.git_graph_center_open = kind == NativeContentKind::GitHistory;
        self.active_pinned_conflict = (kind == NativeContentKind::ConflictDiff).then_some(instance);
        self.explorer_preview_active = false;
        self.git_original_active = false;
        self.mixed_tabs.select(&id);
        self.active_git_compare_tab = (kind == NativeContentKind::FileDiff && working.is_none()).then_some(instance);
        self.active_working_diff = working;
        self.markdown_previews.active = None;
        self.active_branch_range_tab = (kind == NativeContentKind::BranchDiff).then_some(instance);
        if let Some(working) = working { self.refresh_working_diff(working, cx); }
        self.clear_terminal_text_inputs(cx);
        self.save_mixed_pane_layout(cx);
        cx.notify();
        Ok(())
    }

    /// Select only an existing immutable original, preserving the normal
    /// terminal handoff guard. No Git fetch, blob load or scratch copy.
    fn focus_native_mcp_original(
        &mut self,
        instance: u64,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        if self.git_original_tabs.get(instance).is_none() {
            return Err("tab_missing");
        }
        if !(self.git_original_active
            && self
                .git_original_tabs
                .active()
                .is_some_and(|tab| tab.instance == instance))
            && !self.allow_terminal_handoff(cx)
        {
            return Err("not_visible");
        }
        self.agent_navigation.cancel();
        self.mixed_tab_context = None;
        self.center_git_conflict_request = self.center_git_conflict_request.wrapping_add(1);
        self.center_git_conflict = None;
        self.git_graph_center_open = false;
        self.active_pinned_conflict = None;
        self.active_git_compare_tab = None;
        self.active_branch_range_tab = None;
        self.active_working_diff = None;
        self.markdown_previews.active = None;
        self.focus_git_original_tab(instance, cx);
        if !self.git_original_active
            || self
                .git_original_tabs
                .active()
                .is_none_or(|tab| tab.instance != instance)
        {
            return Err("not_visible");
        }
        self.clear_terminal_text_inputs(cx);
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
                .mcp_native_editor_target(command, cx)
                .and_then(|(kind, instance)| {
                    if kind == NativeContentKind::GitOriginal {
                        return self.focus_native_mcp_original(instance, cx);
                    }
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
            self.mcp_native_editor_target(command, cx)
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
                        NativeContentKind::FileDiff if working_diff_instance(kind, instance).is_some() => {
                            let tab = self.working_diffs.get(instance - WORKING_DIFF_INSTANCE).ok_or("tab_missing")?;
                            diff_snapshot = tab.view.mcp_text().ok_or("ui_not_ready")?.to_owned();
                            (diff_snapshot.as_str(), false)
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
                        NativeContentKind::ConflictDiff => {
                            let tab = self
                                .pinned_conflict_tabs
                                .get(instance)
                                .ok_or("tab_missing")?;
                            let snapshot = tab
                                .mcp_snapshot(self.workspace_generation)
                                .ok_or("ui_not_ready")?;
                            diff_snapshot = snapshot
                                .mcp_loaded_text(alera_core::mcp_editor::MAX_EDITOR_CHARS)
                                .ok_or("ui_not_ready")?;
                            (diff_snapshot.as_str(), false)
                        }
                        NativeContentKind::GitOriginal => {
                            let tab = self.git_original_tabs.get(instance).ok_or("tab_missing")?;
                            (tab.snapshot.content.as_str(), false)
                        }
                        NativeContentKind::GitHistory => {
                            if !self.git_history_tab_open
                                || self.mcp_git_history_instance.current() != Some(instance)
                            {
                                return Err("tab_missing");
                            }
                            diff_snapshot = self.mcp_loaded_git_graph(cx).ok_or("ui_not_ready")?;
                            (diff_snapshot.as_str(), false)
                        }
                        NativeContentKind::BranchDiff => {
                            let tab = self
                                .git_branch_range_tabs
                                .iter()
                                .find(|tab| tab.instance == instance)
                                .ok_or("tab_missing")?;
                            diff_snapshot = tab
                                .mcp_loaded_diff_snapshot(self.workspace_generation)
                                .ok_or("ui_not_ready")?;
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

#[cfg(test)]
mod tests {
    use super::*;

    fn item(instance: u64, title: &str) -> Value {
        json!({"instance":instance,"kind":"gitFileCompare","title":title,"dirty":false})
    }

    #[test]
    fn worktree_diffs_share_a_kind_without_sharing_an_instance() {
        let listed = WORKING_DIFF_INSTANCE + 3;
        let id = native_content_id("native-1", NativeContentKind::FileDiff, listed).unwrap();
        assert_eq!(parse_native_content_id(&id), Some(("native-1", NativeContentKind::FileDiff, listed)));
        assert_eq!(working_diff_instance(NativeContentKind::FileDiff, listed), Some(3));
        assert_eq!(working_diff_instance(NativeContentKind::FileDiff, 3), None);
        assert_eq!(working_diff_instance(NativeContentKind::BranchDiff, listed), None);
    }

    #[test]
    fn a_full_list_leaves_optional_tabs_out_and_stays_valid() {
        let mut items = vec![item(1, "comparison")];
        append_fitting("workspace", &mut items, (1..=300).map(|instance| item(WORKING_DIFF_INSTANCE + instance, &"x".repeat(64))));
        assert!(items.len() > 32 && items.len() < 300, "{}", items.len());
        assert_eq!(items[0]["title"], "comparison");
        assert!(alera_core::mcp_editor::validate_native_editor_catalog(&json!({"workspaceId":"workspace","items":items})));
    }
}
