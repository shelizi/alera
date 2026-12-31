use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum GitChangeMenuAction {
    History,
    CompareLatestRevision,
    CompareWithBranch,
    AddToGitIgnore,
    Original,
    OpenWorkingFile,
    OpenWorkingFileBeside,
    OpenExternal,
    CopyFiles,
    CutFiles,
    PasteFiles,
    OpenDefault,
    RevealFile,
    Stage,
    Unstage,
    Discard,
    CopyPath,
}

impl Workbench {
    /// Collapse never leaves a selected-but-invisible file available for
    /// accidental batch Stage/Unstage/Discard.
    pub(super) fn clear_git_change_selection(&mut self) {
        self.git_selected_changes.clear();
        self.git_selected_folders.clear();
        self.git_selection_anchor = None;
    }

    pub(super) fn toggle_git_sidebar_section(&mut self, section: SectionKey, cx: &mut Context<Self>) {
        if !self.git_sidebar_options.collapsed_sections.insert(section) {
            self.git_sidebar_options.collapsed_sections.remove(&section);
        }
        self.clear_git_change_selection();
        cx.notify();
    }

    pub(super) fn toggle_git_sidebar_folder(&mut self, folder: FolderKey, cx: &mut Context<Self>) {
        if !self
            .git_sidebar_options
            .collapsed_folders
            .insert(folder.clone())
        {
            self.git_sidebar_options.collapsed_folders.remove(&folder);
        }
        self.clear_git_change_selection();
        cx.notify();
    }

    pub(super) fn git_sidebar_all_groups_collapsed(&self) -> bool {
        let (sections, folders) = self.git_collapsible_groups();
        let options = &self.git_sidebar_options;
        !sections.is_empty()
            && sections
                .iter()
                .all(|key| options.collapsed_sections.contains(key))
            && (options.view == GitSidebarViewMode::Flat
                || folders
                    .iter()
                    .all(|key| options.collapsed_folders.contains(key)))
    }

    pub(super) fn toggle_git_sidebar_collapse_all(&mut self, cx: &mut Context<Self>) {
        if self.git_sidebar_all_groups_collapsed() {
            self.git_sidebar_options.collapsed_sections.clear();
            self.git_sidebar_options.collapsed_folders.clear();
        } else {
            let (sections, folders) = self.git_collapsible_groups();
            self.git_sidebar_options.collapsed_sections.extend(sections);
            self.git_sidebar_options.collapsed_folders.extend(folders);
        }
        cx.notify();
    }

    pub(super) fn toggle_git_sidebar_view(&mut self, cx: &mut Context<Self>) {
        self.git_sidebar_options.view = match self.git_sidebar_options.view {
            GitSidebarViewMode::Flat => GitSidebarViewMode::Tree,
            GitSidebarViewMode::Tree => GitSidebarViewMode::Flat,
        };
        self.clear_git_change_selection();
        self.git_sidebar_scroll
            .scroll_to_item_strict(0, gpui::ScrollStrategy::Top);
        self.save_sidebar_layout(cx);
        cx.notify();
    }

    pub(super) fn toggle_git_sidebar_group(&mut self, cx: &mut Context<Self>) {
        self.git_sidebar_options.grouping = match self.git_sidebar_options.grouping {
            GitSidebarGroupMode::ByArea => GitSidebarGroupMode::Unified,
            GitSidebarGroupMode::Unified => GitSidebarGroupMode::ByArea,
        };
        self.clear_git_change_selection();
        self.git_sidebar_scroll
            .scroll_to_item_strict(0, gpui::ScrollStrategy::Top);
        self.save_sidebar_layout(cx);
        cx.notify();
    }

    fn git_sidebar_item_selected(&self, item: &GitSidebarSelectionItem) -> bool {
        match item {
            GitSidebarSelectionItem::File(row) => self.git_selected_changes.contains(row),
            GitSidebarSelectionItem::Folder(key) => self.git_selected_folders.contains(key),
        }
    }

    pub(super) fn select_git_sidebar_item(
        &mut self,
        row: GitSidebarSelectionItem,
        visible: &[GitSidebarSelectionItem],
        toggle: bool,
        shift: bool,
    ) {
        if !visible.contains(&row) {
            return;
        }
        if shift {
            if let Some(anchor) = self.git_selection_anchor.as_ref() {
                if let (Some(from), Some(to)) = (
                    visible.iter().position(|entry| entry == anchor),
                    visible.iter().position(|entry| entry == &row),
                ) {
                    if !toggle {
                        self.git_selected_changes.clear();
                        self.git_selected_folders.clear();
                    }
                    for entry in &visible[from.min(to)..=from.max(to)] {
                        if self.git_selected_changes.len() + self.git_selected_folders.len()
                            >= MAX_CHANGES
                        {
                            break;
                        }
                        match entry {
                            GitSidebarSelectionItem::File(file) => {
                                self.git_selected_changes.insert(file.clone());
                            }
                            GitSidebarSelectionItem::Folder(folder) => {
                                self.git_selected_folders.insert(folder.clone());
                            }
                        }
                    }
                    return;
                }
            }
        }
        if !toggle {
            self.git_selected_changes.clear();
            self.git_selected_folders.clear();
        }
        let was_selected = self.git_sidebar_item_selected(&row);
        if toggle && was_selected {
            match &row {
                GitSidebarSelectionItem::File(file) => {
                    self.git_selected_changes.remove(file);
                }
                GitSidebarSelectionItem::Folder(folder) => {
                    self.git_selected_folders.remove(folder);
                }
            }
        } else if self.git_selected_changes.len() + self.git_selected_folders.len() < MAX_CHANGES {
            match &row {
                GitSidebarSelectionItem::File(file) => {
                    self.git_selected_changes.insert(file.clone());
                }
                GitSidebarSelectionItem::Folder(folder) => {
                    self.git_selected_folders.insert(folder.clone());
                }
            }
        }
        self.git_selection_anchor = Some(row);
    }

    pub(super) fn focus_git_context_row(
        &mut self,
        item: GitSidebarSelectionItem,
        visible: &[GitSidebarSelectionItem],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !visible.contains(&item) {
            return;
        }
        // Match Classic: right-clicking a selected row preserves the batch.
        // Right-clicking an unselected row selects that item only.
        if self.git_sidebar_item_selected(&item) {
            self.git_selection_anchor = Some(item);
        } else {
            self.select_git_sidebar_item(item, visible, false, false);
        }
        window.focus(&self.git_keyboard_focus, cx);
        cx.notify();
    }

    /// Git status rows reference worktree files, not immutable staged blobs.
    /// Recompute visibility and revalidate paths before sharing Explorer's
    /// non-overwriting, workspace-bound Copy/Cut clipboard.
    pub(super) fn set_git_file_clipboard(
        &mut self,
        clicked: Option<GitSidebarSelectionItem>,
        mode: ExplorerClipboardMode,
        cx: &mut Context<Self>,
    ) {
        let mut options = self.git_sidebar_options.clone();
        options.filter = self.git_filter_input.read(cx).query().to_owned();
        let visible = self
            .git_snapshot
            .as_ref()
            .map(|snapshot| {
                layout_git_sidebar(&snapshot.visible_rows(""), &options).visible_items()
            })
            .unwrap_or_default();
        let row = clicked.filter(|item| visible.contains(item)).or_else(|| {
            preferred_visible_selection(
                self.git_selection_anchor.as_ref(),
                &self.git_selected_changes,
                &self.git_selected_folders,
                &visible,
            )
            .cloned()
        });
        let Some(row) = row else {
            self.model
                .set_status("Select a visible Git file or folder first");
            cx.notify();
            return;
        };
        let paths = selected_worktree_paths(
            self.git_root(),
            &row,
            &self.git_selected_changes,
            &self.git_selected_folders,
            &visible,
        );
        self.put_files_on_clipboard(&paths, mode, cx);
    }

    fn paste_git_at_selection(&mut self, cx: &mut Context<Self>) {
        let mut options = self.git_sidebar_options.clone();
        options.filter = self.git_filter_input.read(cx).query().to_owned();
        let visible = self
            .git_snapshot
            .as_ref()
            .map(|snapshot| {
                layout_git_sidebar(&snapshot.visible_rows(""), &options).visible_items()
            })
            .unwrap_or_default();
        let hovered = preferred_visible_selection(
            self.git_selection_anchor.as_ref(),
            &self.git_selected_changes,
            &self.git_selected_folders,
            &visible,
        )
        .map(|row| match row {
            GitSidebarSelectionItem::Folder((_, path)) => self.git_root().join(path),
            GitSidebarSelectionItem::File(file) => self
                .git_root()
                .join(&file.relative)
                .parent()
                .unwrap_or(self.git_root())
                .to_path_buf(),
        });
        self.paste_files_at(hovered, cx);
    }

    pub(super) fn run_git_change_menu_action(
        &mut self,
        row: alera_gpui_desktop::git_inspect::GitChangeRow,
        action: GitChangeMenuAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Recompute the current visible set at click time. A menu opened
        // before collapsing a folder or changing the filter cannot operate
        // on a now-hidden or stale row, even when it remains in selection.
        let mut options = self.git_sidebar_options.clone();
        options.filter = self.git_filter_input.read(cx).query().to_owned();
        let visible = self
            .git_snapshot
            .as_ref()
            .map(|snapshot| {
                layout_git_sidebar(&snapshot.visible_rows(""), &options).visible_files()
            })
            .unwrap_or_default();
        let valid = visible.contains(&row);
        if !valid {
            self.git_action_status = "Git change list changed; refresh before continuing".into();
            cx.notify();
            return;
        }
        match action {
            GitChangeMenuAction::History => {
                self.open_git_change_file_history(&self.git_workspace_path(&row.relative), cx);
            }
            GitChangeMenuAction::CompareLatestRevision => {
                self.open_git_file_revision_comparison(
                    self.git_workspace_path(&row.relative),
                    None,
                    window,
                    cx,
                );
            }
            GitChangeMenuAction::CompareWithBranch => {
                self.open_git_file_branch_picker(
                    self.git_workspace_path(&row.relative),
                    window,
                    cx,
                );
            }
            GitChangeMenuAction::AddToGitIgnore => {
                self.add_git_path_to_gitignore(row.relative, false, cx)
            }
            GitChangeMenuAction::OpenDefault => {
                let path = self.git_root().join(&row.relative);
                self.open_default_workspace_file(&path, cx);
            }
            GitChangeMenuAction::Original
                if matches!(row.area, GitChangeArea::Staged | GitChangeArea::Changes) =>
            {
                self.open_git_original_tab(row.relative, row.area, cx);
            }
            GitChangeMenuAction::OpenWorkingFile => {
                let path = self.git_root().join(&row.relative);
                let result = if let Some(focused) = self.focus_detached_editor_path(&path, None, cx)
                {
                    if focused {
                        Ok(())
                    } else {
                        Err("not_visible")
                    }
                } else {
                    self.open_main_working_editor_path(&path, cx)
                };
                if result.is_ok() {
                    self.model
                        .set_status(format!("Opened worktree file {}", row.relative.display()));
                } else if result == Err("file_missing") {
                    self.model.set_status("Worktree file is missing or cannot be opened; no Git original was modified");
                }
                cx.notify();
            }
            GitChangeMenuAction::OpenWorkingFileBeside => {
                let path = self.git_root().join(&row.relative);
                if self.open_file_beside(&path, window, cx) {
                    self.persist_session();
                }
                cx.notify();
            }
            GitChangeMenuAction::OpenExternal => {
                let root = self.model.root().to_path_buf();
                let relative = self.git_workspace_path(&row.relative);
                let generation = self.workspace_generation;
                // Classic's external-editor selection wins when the Host
                // supports it. Older Hosts retain the existing environment
                // override / OS-default path instead of inventing a choice.
                let selected_editor = self
                    .settings_extra_values
                    .get("editor.externalEditor")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned);
                if let Some(editor) = selected_editor.as_ref() {
                    self.open_local_external_files(vec![relative], editor.clone(), false, cx);
                    return;
                }
                cx.spawn(async move |view, cx| {
                    let result = cx
                        .background_spawn(async move {
                            match selected_editor.as_deref() {
                                Some(editor) => alera_gpui_desktop::git_external_open::launch_mcp_external_editor(
                                    &root, &relative, editor, None, None,
                                ),
                                None => alera_gpui_desktop::git_external_open::launch_external_file(
                                    &root, &relative,
                                ),
                            }
                        })
                        .await;
                    view.update(cx, |view, cx| {
                        if view.workspace_generation != generation {
                            return;
                        }
                        view.model.set_status(match result {
                            Ok(()) => {
                                "Opened worktree file with configured external editor or default application"
                                    .into()
                            }
                            Err(error) => format!("External application refused: {error}"),
                        });
                        cx.notify();
                    })
                    .ok();
                })
                .detach();
            }
            GitChangeMenuAction::CopyPath => {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                    self.git_workspace_path(&row.relative)
                        .to_string_lossy()
                        .into_owned(),
                ));
            }
            GitChangeMenuAction::CopyFiles => {
                self.set_git_file_clipboard(
                    Some(GitSidebarSelectionItem::File(row)),
                    ExplorerClipboardMode::Copy,
                    cx,
                );
            }
            GitChangeMenuAction::CutFiles => {
                self.set_git_file_clipboard(
                    Some(GitSidebarSelectionItem::File(row)),
                    ExplorerClipboardMode::Cut,
                    cx,
                );
            }
            GitChangeMenuAction::PasteFiles => {
                let path = self.git_root().join(&row.relative);
                // Deleted Git entries have no working file; their parent may
                // still be a valid destination for a paste.
                let folder = path.parent().unwrap_or(self.git_root()).to_path_buf();
                self.paste_files_at(Some(folder), cx);
            }
            GitChangeMenuAction::RevealFile => {
                let generation = self.workspace_generation;
                self.reveal_git_item_in_explorer(
                    self.git_workspace_path(&row.relative),
                    false,
                    generation,
                    window,
                    cx,
                );
            }
            GitChangeMenuAction::Stage
            | GitChangeMenuAction::Unstage
            | GitChangeMenuAction::Discard => {
                self.run_git_row_action(&row, action, window, cx);
            }
            _ => {
                self.git_action_status = "Action is not supported for this Git status".into();
                cx.notify();
            }
        }
    }

    pub(super) fn git_copy_files_action(
        &mut self,
        _: &GitCopyFiles,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.right_sidebar_view == RightSidebarView::Git
            && self.git_keyboard_focus.is_focused(window)
        {
            self.set_git_file_clipboard(None, ExplorerClipboardMode::Copy, cx);
        }
    }

    pub(super) fn git_cut_files_action(
        &mut self,
        _: &GitCutFiles,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.right_sidebar_view == RightSidebarView::Git
            && self.git_keyboard_focus.is_focused(window)
        {
            self.set_git_file_clipboard(None, ExplorerClipboardMode::Cut, cx);
        }
    }

    pub(super) fn git_paste_files_action(
        &mut self,
        _: &GitPasteFiles,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.right_sidebar_view == RightSidebarView::Git
            && self.git_keyboard_focus.is_focused(window)
        {
            self.paste_git_at_selection(cx);
        }
    }
}
