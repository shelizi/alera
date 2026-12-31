use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ExplorerAction {
    NewFile,
    NewFolder,
    Rename,
    Duplicate,
    Delete,
}

impl ExplorerAction {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::NewFile => "New file",
            Self::NewFolder => "New folder",
            Self::Rename => "Rename",
            Self::Duplicate => "Duplicate",
            Self::Delete => "Delete",
        }
    }
}

/// Secondary Explorer actions are discoverable from one text menu instead
/// of being permanently rendered as multiple rows of tiny icons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ExplorerMenuAction {
    File(ExplorerAction),
    Clipboard(ExplorerClipboardMode),
    Paste,
    OpenInAlera,
    OpenInOtherPane,
    OpenDefaultApplication,
    RevealInFileManager,
    ViewCurrentGitDiff,
    CopyAbsolutePath,
    CopyRelativePath,
    CollapseFolder,
    Refresh,
    GitHistory,
    CompareLatestRevision,
    CompareWithBranch,
}

impl ExplorerMenuAction {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::File(ExplorerAction::Rename) => "Rename",
            Self::File(ExplorerAction::Duplicate) => "Duplicate",
            Self::File(ExplorerAction::Delete) => "Delete",
            Self::File(ExplorerAction::NewFile) => "New file",
            Self::File(ExplorerAction::NewFolder) => "New folder",
            Self::Clipboard(ExplorerClipboardMode::Copy) => "Copy",
            Self::Clipboard(ExplorerClipboardMode::Cut) => "Cut",
            Self::Paste => "Paste",
            Self::OpenInAlera => "Open in Alera",
            Self::OpenInOtherPane => "Open in Other Pane",
            Self::OpenDefaultApplication => "Open with Default Application",
            Self::RevealInFileManager => "Show in file manager",
            Self::ViewCurrentGitDiff => "View current Git changes",
            Self::CopyAbsolutePath => "Copy path",
            Self::CopyRelativePath => "Copy relative path",
            Self::CollapseFolder => "Collapse folder",
            Self::Refresh => "Refresh",
            Self::GitHistory => "View File History",
            Self::CompareLatestRevision => "Compare With Latest Git Revision",
            Self::CompareWithBranch => "Compare With Branch...",
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct ExplorerContextMenu {
    /// None means the user right-clicked empty space, not a stale selection.
    pub(super) path: Option<PathBuf>,
}

impl Workbench {
    pub(super) fn refresh_project_tree(&mut self, cx: &mut Context<Self>) {
        let saved = self.saved_projects.clone();
        let recent = self.recent_workspaces.clone();
        let active = self.model.root().to_path_buf();
        let no_project = self.no_project_open();
        let bridge = self.runtime_bridge.clone();
        let generation = self.workspace_generation;
        self.project_tree_request = self.project_tree_request.wrapping_add(1);
        let request = self.project_tree_request;
        self.project_tree_loading = true;
        cx.spawn(async move |view, cx| {
            let (mut groups, runtime_result, order_result) = cx
                .background_spawn(async move {
                    let mut snapshot = WorktreeReadSnapshot::default();
                    let runtime_result = bridge
                        .as_ref()
                        .map(|bridge| bridge.list_runtime_catalog_with_snapshot(&mut snapshot));
                    let order_result = bridge
                        .as_ref()
                        .map(|bridge| bridge.sidebar_order_snapshot());
                    let registered = runtime_result
                        .as_ref()
                        .and_then(|result| result.as_ref().ok())
                        .map(|catalog| {
                            catalog
                                .projects
                                .iter()
                                .map(|project| project.root.clone())
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_default();
                    let mut groups = collect_project_tree_with_snapshot(
                        &saved,
                        &recent,
                        &registered,
                        &active,
                        &mut snapshot,
                    );
                    if no_project {
                        groups.retain(|group| group.root != active);
                    }
                    (groups, runtime_result, order_result)
                })
                .await;
            view.update(cx, |view, cx| {
                if view.workspace_generation != generation || view.project_tree_request != request {
                    return;
                }
                match runtime_result {
                    Some(Ok(mut catalog)) => {
                        view.keep_leaving_workspaces(&mut catalog);
                        view.runtime_catalog = Some(Arc::new(catalog));
                        view.runtime_catalog_error = None;
                    }
                    Some(Err(error)) => {
                        view.runtime_catalog = None;
                        view.runtime_catalog_error = Some(error.to_string());
                    }
                    None => {
                        view.runtime_catalog = None;
                        view.runtime_catalog_error = Some("Classic Alera CLI unavailable".into());
                    }
                }
                if let Some(Ok(prefs)) = order_result {
                    view.accept_sidebar_order_prefs(prefs);
                }
                view.keep_leaving_worktrees(&mut groups);
                order_project_groups(
                    &mut groups,
                    view.runtime_catalog.as_deref(),
                    view.sidebar_order_prefs.as_ref(),
                );
                view.project_tree_groups = groups;
                view.project_tree_loading = false;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn update_explorer_visibility(
        &mut self,
        next: ExplorerVisibilityOptions,
        cx: &mut Context<Self>,
    ) {
        let previous = self.explorer_visibility;
        if previous == next {
            return;
        }
        // Explorer preferences are shared with Classic. Never optimistically
        // mutate the tree or write Native JSON before Host CAS acknowledges.
        if previous.show_hidden != next.show_hidden && previous.show_ignored != next.show_ignored {
            self.model.set_info_status(tr(
                self.settings_menu_locale,
                "Change one Explorer visibility option at a time",
            ));
            cx.notify();
            return;
        }
        let (path, value) = if previous.show_hidden != next.show_hidden {
            ("explorer.showHiddenFiles", next.show_hidden)
        } else {
            ("explorer.showIgnoredFiles", next.show_ignored)
        };
        self.change_shared_desktop_setting(path, serde_json::json!(value), cx);
    }

    pub(super) fn run_explorer_menu_action(
        &mut self,
        action: ExplorerMenuAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(menu) = self.explorer_context_menu.take() {
            self.explorer_selection = menu.path;
        }
        match action {
            ExplorerMenuAction::File(action) => self.begin_explorer_action(action, window, cx),
            ExplorerMenuAction::Clipboard(mode) => self.set_explorer_clipboard(mode, cx),
            ExplorerMenuAction::Paste => self.paste_explorer_clipboard(cx),
            ExplorerMenuAction::OpenInAlera => {
                if let Some(path) = self.explorer_selection.clone() {
                    self.open_explorer_file_in_alera(&path, window, cx);
                }
            }
            ExplorerMenuAction::OpenInOtherPane => {
                if let Some(path) = self.explorer_selection.clone() {
                    self.open_explorer_file_beside(&path, window, cx);
                }
            }
            ExplorerMenuAction::OpenDefaultApplication => {
                if let Some(path) = self.explorer_selection.clone() {
                    self.open_default_workspace_file(&path, cx);
                }
            }
            ExplorerMenuAction::RevealInFileManager => {
                let result = self
                    .explorer_selection
                    .as_ref()
                    .ok_or_else(|| {
                        std::io::Error::new(
                            std::io::ErrorKind::InvalidInput,
                            tr(self.settings_menu_locale, "Select a file or folder first"),
                        )
                    })
                    .and_then(|path| {
                        ExplorerFiles::new(self.model.root())?.reveal_in_file_manager(path)
                    });
                match result {
                    Ok(()) => self.model.set_quiet_status(tr(
                        self.settings_menu_locale,
                        "Opened system file manager",
                    )),
                    Err(error) => self.model.set_error_status(
                        tr(
                            self.settings_menu_locale,
                            "Cannot reveal selected item: {error}",
                        )
                        .replace("{error}", &error.to_string()),
                    ),
                }
                cx.notify();
            }
            ExplorerMenuAction::ViewCurrentGitDiff => {
                if let Some(path) = self
                    .explorer_selection
                    .as_ref()
                    .filter(|path| path.is_file())
                {
                    if let Ok(relative) = path.strip_prefix(self.git_root()) {
                        let relative = relative.to_path_buf();
                        self.right_sidebar_view = RightSidebarView::Git;
                        self.save_sidebar_layout(cx);
                        self.open_working_diff(
                            alera_gpui_desktop::git_working_diff_tabs::WorkingDiffTarget::File {
                                relative,
                                area: None,
                            },
                            false,
                            false,
                            cx,
                        );
                    }
                }
            }
            ExplorerMenuAction::CopyAbsolutePath | ExplorerMenuAction::CopyRelativePath => {
                let Some(path) = self
                    .explorer_selection
                    .as_ref()
                    .filter(|path| path.starts_with(self.model.root()) && path.exists())
                else {
                    self.model.set_info_status(tr(
                        self.settings_menu_locale,
                        "Choose an existing Explorer item first",
                    ));
                    cx.notify();
                    return;
                };
                let text = if action == ExplorerMenuAction::CopyRelativePath {
                    path.strip_prefix(self.model.root())
                        .unwrap_or(path)
                        .to_string_lossy()
                        .replace('\\', "/")
                } else {
                    path.to_string_lossy().into_owned()
                };
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
                self.model.set_quiet_status(tr(
                    self.settings_menu_locale,
                    if action == ExplorerMenuAction::CopyRelativePath {
                        "Copied path relative to the project root"
                    } else {
                        "Copied full file/folder path"
                    },
                ));
                cx.notify();
            }
            ExplorerMenuAction::CollapseFolder => {
                if let Some(folder) = self
                    .explorer_selection
                    .as_ref()
                    .filter(|path| path.is_dir())
                {
                    if let Some(tree) = &mut self.tree {
                        if let Ok(relative) = folder.strip_prefix(self.model.root()) {
                            if let Err(error) = tree.collapse(relative) {
                                self.model.set_error_status(
                                    tr(
                                        self.settings_menu_locale,
                                        "Collapse folder refused: {error}",
                                    )
                                    .replace("{error}", &error.to_string()),
                                );
                            }
                        }
                    }
                }
                cx.notify();
            }
            ExplorerMenuAction::Refresh => {
                self.model.refresh_directory();
                if let Some(tree) = &mut self.tree {
                    if let Err(error) = tree.refresh() {
                        self.model.set_error_status(
                            tr(
                                self.settings_menu_locale,
                                "Explorer refresh failed: {error}",
                            )
                            .replace("{error}", &error.to_string()),
                        );
                    }
                }
                self.refresh_git(cx);
                self.file_index = None;
                self.quick_open_index.invalidate();
                if !self
                    .explorer_filter_input
                    .read(cx)
                    .query()
                    .trim()
                    .is_empty()
                {
                    self.ensure_file_index(cx);
                }
                cx.notify();
            }
            ExplorerMenuAction::GitHistory => self.open_explorer_selection_history(cx),
            ExplorerMenuAction::CompareLatestRevision | ExplorerMenuAction::CompareWithBranch => {
                let relative = self
                    .explorer_selection
                    .as_ref()
                    .filter(|path| path.is_file())
                    .and_then(|path| path.strip_prefix(self.model.root()).ok())
                    .map(Path::to_path_buf);
                if let Some(relative) = relative {
                    if action == ExplorerMenuAction::CompareLatestRevision {
                        self.open_git_file_revision_comparison(relative, None, window, cx);
                    } else {
                        self.open_git_file_branch_picker(relative, window, cx);
                    }
                }
            }
        }
    }

    pub(super) fn explorer_copy_action(
        &mut self,
        _: &ExplorerCopy,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.explorer_keyboard_focus.is_focused(window) {
            self.set_explorer_clipboard(ExplorerClipboardMode::Copy, cx);
        }
    }

    pub(super) fn explorer_cut_action(
        &mut self,
        _: &ExplorerCut,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.explorer_keyboard_focus.is_focused(window) {
            self.set_explorer_clipboard(ExplorerClipboardMode::Cut, cx);
        }
    }

    pub(super) fn explorer_paste_action(
        &mut self,
        _: &ExplorerPaste,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.explorer_keyboard_focus.is_focused(window) {
            self.paste_explorer_clipboard(cx);
        }
    }

    pub(super) fn explorer_rename_action(
        &mut self,
        _: &ExplorerRename,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.explorer_keyboard_focus.is_focused(window) {
            self.begin_explorer_action(ExplorerAction::Rename, window, cx);
        }
    }

    pub(super) fn explorer_delete_action(
        &mut self,
        _: &ExplorerDelete,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.explorer_keyboard_focus.is_focused(window) {
            // Existing explicit confirmation still protects deletion.
            self.begin_explorer_action(ExplorerAction::Delete, window, cx);
        }
    }

    pub(super) fn explorer_refresh_action(
        &mut self,
        _: &ExplorerRefresh,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.explorer_keyboard_focus.is_focused(window) {
            self.run_explorer_menu_action(ExplorerMenuAction::Refresh, window, cx);
        }
    }

    /// Exactly the rows rendered by the active Explorer view, so keyboard
    /// navigation cannot select a filtered-out or collapsed file.
    pub(super) fn visible_explorer_paths(&self, cx: &Context<Self>) -> Vec<PathBuf> {
        let query = self
            .explorer_filter_input
            .read(cx)
            .query()
            .trim()
            .to_owned();
        if !query.is_empty() {
            return self
                .file_index
                .as_ref()
                .filter(|index| index.root() == self.model.root())
                .map(|index| index.search_explorer(&query, 200))
                .unwrap_or_default()
                .into_iter()
                .map(|hit| hit.path)
                .collect();
        }
        if self.tree_mode {
            if let Some(tree) = &self.tree {
                return tree
                    .rows()
                    .iter()
                    .map(|row| self.model.root().join(&row.relative_path))
                    .collect();
            }
        }
        self.model
            .entries()
            .iter()
            .map(|entry| entry.path.clone())
            .collect()
    }

    fn navigate_explorer_keyboard(
        &mut self,
        direction: ExplorerNavigation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let visible = self.visible_explorer_paths(cx);
        if visible.is_empty() {
            // Empty filter results keep keyboard focus in the editable
            // search field so the user can immediately correct the query.
            return;
        }
        if !self.explorer_keyboard_focus.is_focused(window) {
            // A permanent Classic-style filter must be usable without a
            // mouse: Down leaves the search box for the matching rows.
            // Never steal an unfinished Windows IME composition.
            let from_filter = {
                let input = self.explorer_filter_input.read(cx);
                input.focus_handle(cx).is_focused(window) && !input.composing()
            };
            if direction != ExplorerNavigation::Next || !from_filter {
                return;
            }
            window.focus(&self.explorer_keyboard_focus, cx);
        }
        if let Some(path) = self.explorer_multi_selection.navigate(
            self.explorer_selection.as_deref(),
            &visible,
            direction,
        ) {
            if let Some(index) = self
                .explorer_multi_selection
                .visible_row_index(&path, &visible)
            {
                // Resolve against the complete virtual list, including rows
                // that have not been painted. Keep already visible rows still.
                self.active_explorer_scroll(cx)
                    .scroll_to_item(index, gpui::ScrollStrategy::Nearest);
            }
            self.explorer_selection = Some(path);
            self.explorer_context_menu = None;
            cx.notify();
        }
    }

    pub(super) fn explorer_up_action(&mut self, _: &ExplorerUp, window: &mut Window, cx: &mut Context<Self>) {
        self.navigate_explorer_keyboard(ExplorerNavigation::Previous, window, cx);
    }

    pub(super) fn explorer_down_action(
        &mut self,
        _: &ExplorerDown,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.navigate_explorer_keyboard(ExplorerNavigation::Next, window, cx);
    }

    pub(super) fn explorer_first_action(
        &mut self,
        _: &ExplorerFirst,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.navigate_explorer_keyboard(ExplorerNavigation::First, window, cx);
    }

    pub(super) fn explorer_last_action(
        &mut self,
        _: &ExplorerLast,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.navigate_explorer_keyboard(ExplorerNavigation::Last, window, cx);
    }

    pub(super) fn explorer_open_action(
        &mut self,
        _: &ExplorerOpen,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.explorer_keyboard_focus.is_focused(window) {
            return;
        }
        let Some(path) = self.explorer_selection.clone() else {
            return;
        };
        if !self.visible_explorer_paths(cx).contains(&path) {
            self.model
                .set_status("Selected Explorer row is no longer visible");
            cx.notify();
            return;
        }
        let target =
            ExplorerFiles::new(self.model.root()).and_then(|files| files.reveal_target(&path));
        match target {
            Ok(path) if path.is_file() => self.click_explorer_file(&path, true, window, cx),
            Ok(path) if path.is_dir() => {
                self.open_explorer_folder(&path, cx);
                cx.notify();
            }
            Ok(_) => {
                self.model
                    .set_status("Selected Explorer item is unsupported");
                cx.notify();
            }
            Err(error) => {
                self.model
                    .set_status(format!("Cannot open Explorer item: {error}"));
                cx.notify();
            }
        }
    }

    pub(super) fn explorer_preview_action(
        &mut self,
        _: &ExplorerPreview,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.explorer_keyboard_focus.is_focused(window) {
            return;
        }
        let Some(path) = self.explorer_selection.clone() else {
            return;
        };
        if !self.visible_explorer_paths(cx).contains(&path) {
            self.model
                .set_status("Selected Explorer row is no longer visible");
            cx.notify();
            return;
        }
        match ExplorerFiles::new(self.model.root()).and_then(|files| files.reveal_target(&path)) {
            Ok(path) if path.is_file() => self.click_explorer_file(&path, false, window, cx),
            Ok(_) => {}
            Err(error) => {
                self.model
                    .set_status(format!("Cannot preview Explorer item: {error}"));
                cx.notify();
            }
        }
    }

    pub(super) fn explorer_new_file_action(
        &mut self,
        _: &ExplorerNewFile,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.explorer_keyboard_focus.is_focused(window) {
            self.begin_explorer_action(ExplorerAction::NewFile, window, cx);
        }
    }

    pub(super) fn explorer_new_folder_action(
        &mut self,
        _: &ExplorerNewFolder,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.explorer_keyboard_focus.is_focused(window) {
            self.begin_explorer_action(ExplorerAction::NewFolder, window, cx);
        }
    }

    pub(super) fn explorer_select_all_action(
        &mut self,
        _: &ExplorerSelectAll,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.explorer_keyboard_focus.is_focused(window) {
            return;
        }
        let visible = self.visible_explorer_paths(cx);
        let count = self.explorer_multi_selection.select_visible_all(&visible);
        self.explorer_selection = self
            .explorer_multi_selection
            .top_level_paths()
            .last()
            .cloned();
        self.model.set_status(format!(
            "Selected {count} of {} visible Explorer item(s)",
            visible.len()
        ));
        cx.notify();
    }

    pub(super) fn toggle_file_search_action(
        &mut self,
        _: &ToggleFileSearch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_file_search(window, cx);
    }

    pub(super) fn toggle_file_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.quick_open.is_some() {
            self.close_quick_open_dialog(window, cx);
            return;
        }
        if self.settings_section.is_some() {
            return;
        }
        if self.explorer_action.is_some() {
            self.cancel_explorer_action(cx);
            window.close_dialog(cx);
        }
        self.cancel_implicit_code_open();
        let input = cx.new(QuickOpenInput::new);
        self.quick_open_selected_index = 0;
        self.quick_open_selection_query.clear();
        self.quick_open_results_scroll
            .scroll_to_item_strict(0, gpui::ScrollStrategy::Top);
        cx.observe_in(&input, window, |view, observed, window, cx| {
            if !view
                .quick_open
                .as_ref()
                .is_some_and(|current| current.entity_id() == observed.entity_id())
            {
                return;
            }
            let query = observed.read(cx).query().to_owned();
            if view.quick_open_selection_query != query {
                view.cancel_implicit_code_open();
                view.quick_open_query_changed(query, window, cx);
            }
            cx.notify();
        })
        .detach();
        window.focus(&input.read(cx).focus_handle(cx), cx);
        self.quick_open = Some(input);
        self.quick_open_path.clear();
        // Ignored files change without a Git event, so look again each time.
        self.quick_open_index.mark_dirty();
        self.ensure_quick_open_index(cx);
        self.open_kit_quick_open_dialog(window, cx);
        cx.notify();
    }

    /// Shared, bounded asynchronous index for Ctrl+P and Classic Explorer's
    /// persistent fuzzy filter. The render pass never scans the filesystem.
    pub(super) fn ensure_file_index(&mut self, cx: &mut Context<Self>) {
        if (self.file_index_dirty
            || self
                .file_index
                .as_ref()
                .is_none_or(|index| index.root() != self.model.root()))
            && !self.file_index_loading
        {
            let root = self.model.root().to_path_buf();
            let generation = self.workspace_generation;
            let options = self.explorer_visibility;
            self.file_index_request = self.file_index_request.wrapping_add(1);
            let request = self.file_index_request;
            self.file_index_loading = true;
            self.file_index_dirty = false;
            cx.spawn(async move |view, cx| {
                let result = cx
                    .background_spawn(async move {
                        WorkspaceFileIndex::scan_with_options(&root, options)
                    })
                    .await;
                view.update(cx, |view, cx| {
                    if view.workspace_generation != generation
                        || view.file_index_request != request
                        || view.explorer_visibility != options
                    {
                        return;
                    }
                    view.file_index_loading = false;
                    match result {
                        Ok(index) => {
                            let selection = view.quick_open_selection(cx);
                            view.file_index = Some(Arc::new(index));
                            view.restore_quick_open_selection(selection);
                        }
                        Err(error) => view
                            .model
                            .set_status(format!("Quick Open scan failed: {error}")),
                    }
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
    }
}
