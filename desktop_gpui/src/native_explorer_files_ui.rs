//! Explorer file operations: clipboard, drag, import, create, rename and delete.
//! Anything that copies or moves data runs off the UI thread, and editor tabs
//! follow the files they show, as they do in Classic.

use super::*;
use alera_gpui_desktop::git_actions::move_to_os_trash;

impl Workbench {
    fn selected_explorer_paths(&self) -> Vec<PathBuf> {
        match self.explorer_multi_selection.top_level_paths() {
            paths if !paths.is_empty() => paths,
            _ => self.explorer_selection.iter().cloned().collect(),
        }
    }

    fn explorer_error(&mut self, template: &str, error: impl std::fmt::Display, cx: &mut Context<Self>) {
        let text = tr(self.settings_menu_locale, template).replace("{error}", &error.to_string());
        self.model.set_error_status(text);
        cx.notify();
    }

    /// One batch at a time: two overlapping moves could race for one name.
    fn begin_explorer_batch(&mut self, cx: &mut Context<Self>) -> Option<(u64, u64)> {
        if self.refuse_without_project(cx) {
            return None;
        }
        if self.explorer_drop_busy {
            self.model.set_info_status(tr(self.settings_menu_locale, "Another file operation is still running"));
            cx.notify();
            return None;
        }
        self.explorer_drop_busy = true;
        self.explorer_drop_request = self.explorer_drop_request.wrapping_add(1);
        cx.notify();
        Some((self.workspace_generation, self.explorer_drop_request))
    }

    fn finish_explorer_batch(&mut self, ticket: (u64, u64)) -> bool {
        let current = ticket == (self.workspace_generation, self.explorer_drop_request);
        if current {
            self.explorer_drop_busy = false;
        }
        current
    }

    /// Reread everything that lists files after they changed on disk.
    fn refresh_after_explorer_change(&mut self, cx: &mut Context<Self>) {
        self.model.refresh_directory();
        if let Some(tree) = &mut self.tree {
            if let Err(error) = tree.refresh() {
                self.explorer_error("Tree refresh failed: {error}", error, cx);
            }
        }
        self.file_index = None;
        self.quick_open_index.invalidate();
        self.file_index_loading = false;
        self.file_index_request = self.file_index_request.wrapping_add(1);
        if !self.explorer_filter_input.read(cx).query().trim().is_empty() {
            self.ensure_file_index(cx);
        }
        self.clear_content_search_matches();
        self.content_searched_query.clear();
        self.refresh_git(cx);
        cx.notify();
    }

    fn select_explorer_results(&mut self, paths: &[PathBuf]) {
        self.explorer_multi_selection.clear();
        self.explorer_selection = paths.last().cloned();
        if let Some(path) = paths.last() {
            self.explorer_multi_selection.context_target(path);
        }
    }

    /// Unsaved edits stay in their tab; the next save writes the new path.
    fn follow_moved_files(&mut self, moved: &[(PathBuf, PathBuf)], cx: &mut Context<Self>) {
        if moved.is_empty() {
            return;
        }
        for editor in self.all_editor_owners() {
            editor.update(cx, |editor, cx| editor.retarget_moved_files(moved, cx));
        }
        for (old, new) in moved {
            self.model.forget_path_and_children(old);
            if let Some(tree) = &mut self.tree {
                tree.relocate_expansion(old, new);
            }
        }
        self.persist_session();
    }

    pub(super) fn set_explorer_clipboard(&mut self, mode: ExplorerClipboardMode, cx: &mut Context<Self>) {
        let paths = self.selected_explorer_paths();
        if paths.is_empty() {
            self.model.set_info_status(tr(self.settings_menu_locale, "Select a file or folder to Copy or Cut"));
            cx.notify();
            return;
        }
        self.put_files_on_clipboard(&paths, mode, cx);
    }

    /// Alera keeps its own guarded list and also offers the files to the system.
    pub(super) fn put_files_on_clipboard(
        &mut self, paths: &[PathBuf], mode: ExplorerClipboardMode, cx: &mut Context<Self>,
    ) {
        let result = ExplorerFiles::new(self.model.root())
            .and_then(|files| ExplorerClipboardBatch::capture(&files, paths, mode));
        match result {
            Ok(clipboard) => {
                #[cfg(windows)]
                if let Err(error) =
                    alera_gpui_desktop::native_file_clipboard::write_native_files(&clipboard.source_paths(), mode)
                {
                    self.explorer_error("The system clipboard refused these files: {error}", error, cx);
                }
                self.explorer_clipboard = Some(clipboard);
            }
            Err(error) => self.explorer_error("Explorer Copy/Cut refused: {error}", error, cx),
        }
        cx.notify();
    }

    pub(super) fn paste_explorer_clipboard(&mut self, cx: &mut Context<Self>) {
        self.paste_files_at(self.explorer_selection.clone(), cx);
    }

    /// Files copied in another program win over an older Alera Copy or Cut.
    /// They are always copied: a Cut made elsewhere is that program's to finish.
    pub(super) fn paste_files_at(&mut self, row: Option<PathBuf>, cx: &mut Context<Self>) {
        let row = row.filter(|path| path != self.model.root());
        let mut outside = cx
            .read_from_clipboard()
            .into_iter()
            .flat_map(|item| item.into_entries())
            .filter_map(|entry| match entry {
                gpui::ClipboardEntry::ExternalPaths(paths) => Some(paths.paths().to_vec()),
                _ => None,
            })
            .flatten()
            .collect::<Vec<_>>();
        outside.sort();
        outside.dedup();
        let ours = self.explorer_clipboard.as_ref().is_some_and(|clip| clip.source_paths() == outside);
        if !outside.is_empty() && !ours {
            self.import_explorer_drop(outside, row, cx);
            return;
        }
        let folder = ExplorerFiles::new(self.model.root()).and_then(|files| files.external_drop_folder(row.as_deref()));
        let folder = match folder {
            Ok(folder) => folder,
            Err(error) => return self.explorer_error("Explorer Paste refused or stopped: {error}", error, cx),
        };
        let Some(clipboard) = self.explorer_clipboard.clone() else {
            self.model.set_info_status(tr(
                self.settings_menu_locale, "Explorer clipboard is empty; Copy or Cut a file first",
            ));
            cx.notify();
            return;
        };
        self.run_explorer_transfer(clipboard, folder, true, cx);
    }

    /// Paste and an in-app drop are the same guarded copy or move.
    fn run_explorer_transfer(
        &mut self, mut batch: ExplorerClipboardBatch, folder: PathBuf, from_clipboard: bool, cx: &mut Context<Self>,
    ) {
        let Some(ticket) = self.begin_explorer_batch(cx) else { return };
        let root = self.model.root().to_path_buf();
        cx.spawn(async move |view, cx| {
            let (mut batch, result) = cx
                .background_spawn(async move {
                    let result = ExplorerFiles::new(&root).and_then(|files| batch.paste_into(&files, &folder));
                    (batch, result)
                })
                .await;
            view.update(cx, |view, cx| {
                if !view.finish_explorer_batch(ticket) {
                    return;
                }
                let moved = batch.take_moved();
                view.follow_moved_files(&moved, cx);
                if from_clipboard {
                    view.explorer_clipboard = (!batch.consumed()).then_some(batch);
                }
                if let Ok(paths) = &result {
                    view.select_explorer_results(paths);
                }
                view.refresh_after_explorer_change(cx);
                if let Err(error) = result {
                    view.explorer_error(
                        if from_clipboard {
                            "Explorer Paste refused or stopped: {error}"
                        } else {
                            "Could not move the items: {error}"
                        },
                        error,
                        cx,
                    );
                }
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn drop_explorer_batch(&mut self, drag: &ExplorerDragBatch, folder: &Path, cx: &mut Context<Self>) {
        let batch = ExplorerFiles::new(self.model.root())
            .and_then(|files| drag.cut_batch(&files, self.workspace_generation));
        match batch {
            Ok(batch) => self.run_explorer_transfer(batch, folder.to_path_buf(), false, cx),
            Err(error) => self.explorer_error("Could not move the items: {error}", error, cx),
        }
    }

    pub(super) fn import_explorer_drop(
        &mut self, sources: Vec<PathBuf>, hovered_row: Option<PathBuf>, cx: &mut Context<Self>,
    ) {
        if sources.is_empty() {
            return;
        }
        let Some(ticket) = self.begin_explorer_batch(cx) else { return };
        let root = self.model.root().to_path_buf();
        cx.spawn(async move |view, cx| {
            let (imported, error) = cx
                .background_spawn(async move {
                    let mut imported = Vec::new();
                    let result = (|| {
                        let files = ExplorerFiles::new(&root)?;
                        // The target is the row under the pointer, not the selection.
                        let folder = files.external_drop_folder(hovered_row.as_deref())?;
                        for path in &sources {
                            imported.push(files.import_external(path, &folder)?);
                        }
                        Ok::<_, std::io::Error>(())
                    })();
                    (imported, result.err())
                })
                .await;
            view.update(cx, |view, cx| {
                if !view.finish_explorer_batch(ticket) {
                    return;
                }
                if !imported.is_empty() {
                    view.select_explorer_results(&imported);
                }
                view.refresh_after_explorer_change(cx);
                if let Some(error) = error {
                    view.explorer_error("Could not import the files: {error}", error, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Toolbar and empty-space actions create at the workspace root; a row
    /// menu and the shortcuts create next to the selected item.
    pub(super) fn begin_explorer_action_at_root(
        &mut self, action: ExplorerAction, window: &mut Window, cx: &mut Context<Self>,
    ) {
        self.explorer_selection = None;
        self.explorer_multi_selection.clear();
        self.begin_explorer_action(action, window, cx);
    }

    pub(super) fn begin_explorer_action(
        &mut self, action: ExplorerAction, window: &mut Window, cx: &mut Context<Self>,
    ) {
        if self.refuse_without_project(cx) {
            return;
        }
        let locale = self.settings_menu_locale;
        let needs_item = matches!(action, ExplorerAction::Rename | ExplorerAction::Duplicate | ExplorerAction::Delete);
        if needs_item && self.explorer_selection.is_none() {
            self.model.set_info_status(tr(locale, "Select a file or folder in Explorer first"));
            cx.notify();
            return;
        }
        match action {
            ExplorerAction::Duplicate => return self.duplicate_explorer_item(cx),
            ExplorerAction::Delete => return self.confirm_explorer_delete(window, cx),
            _ => {}
        }
        self.explorer_action = Some(action);
        self.quick_open = None;
        // A dialog opened by a shortcut must not stay as an empty layer below.
        if window.has_active_dialog(cx) {
            window.close_all_dialogs(cx);
        }
        let input = cx.new(|cx| QuickOpenInput::with_placeholder(tr(locale, "Name"), cx));
        if action == ExplorerAction::Rename {
            let name = self.explorer_selection.as_ref()
                .and_then(|path| path.file_name())
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            input.update(cx, |input, cx| input.set_query(&name, cx));
        }
        self.explorer_action_input = Some(input);
        self.open_kit_explorer_action_dialog(window, cx);
        cx.notify();
    }

    pub(super) fn cancel_explorer_action(&mut self, cx: &mut Context<Self>) {
        self.explorer_action = None;
        self.explorer_action_input = None;
        cx.notify();
    }

    fn duplicate_explorer_item(&mut self, cx: &mut Context<Self>) {
        let Some(source) = self.explorer_selection.clone() else { return };
        let Some(ticket) = self.begin_explorer_batch(cx) else { return };
        let root = self.model.root().to_path_buf();
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_spawn(async move { ExplorerFiles::new(&root)?.duplicate(&source) })
                .await;
            view.update(cx, |view, cx| {
                if !view.finish_explorer_batch(ticket) {
                    return;
                }
                if let Ok(path) = &result {
                    view.select_explorer_results(std::slice::from_ref(path));
                }
                view.refresh_after_explorer_change(cx);
                if let Err(error) = result {
                    view.explorer_error("Could not duplicate the item: {error}", error, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// New File, New Folder and Rename, submitted from the name dialog.
    pub(super) fn apply_explorer_action(&mut self, cx: &mut Context<Self>) {
        if self.refuse_without_project(cx) {
            return;
        }
        let Some(action) = self.explorer_action else { return };
        let name = self.explorer_action_input.as_ref()
            .map(|input| input.read(cx).query().trim().to_owned())
            .unwrap_or_default();
        if name.is_empty() {
            return;
        }
        let root = self.model.root().to_path_buf();
        let selected = self.explorer_selection.clone();
        if action == ExplorerAction::Rename
            && selected.as_ref().and_then(|path| path.file_name()).is_some_and(|old| old.to_string_lossy() == name)
        {
            self.cancel_explorer_action(cx);
            return;
        }
        let parent = match &selected {
            Some(path) if path.is_dir() => path.clone(),
            Some(path) => path.parent().map(Path::to_path_buf).unwrap_or_else(|| root.clone()),
            None => root.clone(),
        };
        let result = ExplorerFiles::new(&root).and_then(|files| match (action, &selected) {
            (ExplorerAction::NewFile, _) => files.create_file(&parent, &name),
            (ExplorerAction::NewFolder, _) => files.create_folder(&parent, &name),
            (ExplorerAction::Rename, Some(source)) => files.rename(source, &name),
            _ => Err(std::io::Error::other("Unsupported Explorer action")),
        });
        match result {
            Ok(target) => {
                self.cancel_explorer_action(cx);
                if let (ExplorerAction::Rename, Some(source)) = (action, selected) {
                    self.follow_moved_files(&[(source, target.clone())], cx);
                } else if let (Some(tree), Ok(folder)) = (&mut self.tree, parent.strip_prefix(&root)) {
                    // Show the new item even when its folder was closed.
                    if !folder.as_os_str().is_empty() {
                        let _ = tree.reveal_directory(folder);
                    }
                }
                self.select_explorer_results(std::slice::from_ref(&target));
                self.refresh_after_explorer_change(cx);
            }
            Err(error) => self.explorer_error(
                match action {
                    ExplorerAction::Rename => "Could not rename the item: {error}",
                    _ => "Could not create the item: {error}",
                },
                error,
                cx,
            ),
        }
        cx.notify();
    }

    fn confirm_explorer_delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if window.has_active_dialog(cx) {
            return;
        }
        let locale = self.settings_menu_locale;
        let generation = self.workspace_generation;
        let batch = ExplorerFiles::new(self.model.root())
            .and_then(|files| ExplorerDeleteBatch::capture(&files, &self.selected_explorer_paths(), generation));
        let batch = match batch {
            Ok(batch) => batch,
            Err(error) => return self.explorer_error("Could not delete the items: {error}", error, cx),
        };
        let (title, message) = match batch.paths() {
            [only] => (
                tr(locale, "Delete {name}")
                    .replace("{name}", &only.file_name().unwrap_or_default().to_string_lossy()),
                tr(locale, "Move this item to the trash?"),
            ),
            many => (
                tr(locale, "Delete {count} items").replace("{count}", &many.len().to_string()),
                tr(locale, "Move these items to the trash?"),
            ),
        };
        let owner = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let (owner, batch) = (owner.clone(), batch.clone());
            dialog
                .title(title.clone())
                .width(px(420.))
                .description(div().text_sm().child(message.clone()))
                .footer(crate::native_delete_question::question_footer(
                    locale,
                    tr(locale, "Delete"),
                    true,
                    std::rc::Rc::new(move |_: &mut Window, cx: &mut gpui::App| {
                    let _ = owner.update(cx, |view, cx| view.trash_explorer_items(batch.clone(), cx));
                    }),
                ))
                .on_ok(|_, _, _| false)
        });
    }

    fn trash_explorer_items(&mut self, batch: ExplorerDeleteBatch, cx: &mut Context<Self>) {
        let Some(ticket) = self.begin_explorer_batch(cx) else { return };
        cx.spawn(async move |view, cx| {
            let (batch, result) = cx
                .background_spawn(async move {
                    let result = batch.move_to_trash(ticket.0, move_to_os_trash);
                    (batch, result)
                })
                .await;
            view.update(cx, |view, cx| {
                if !view.finish_explorer_batch(ticket) {
                    return;
                }
                for gone in batch.paths().iter().filter(|path| !path.exists()) {
                    view.model.forget_path_and_children(gone);
                    view.close_clean_editors_below(gone, cx);
                }
                view.select_explorer_results(&[]);
                view.persist_session();
                view.refresh_after_explorer_change(cx);
                if let Err(error) = result {
                    view.explorer_error("Could not delete the items: {error}", error, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// A tab with unsaved edits outlives its file, so nothing typed is lost.
    fn close_clean_editors_below(&mut self, gone: &Path, cx: &mut Context<Self>) {
        for editor in self.all_editor_owners() {
            editor.update(cx, |editor, cx| {
                for (instance, path) in editor.file_backed_tab_instances() {
                    if path.starts_with(gone) && editor.dirty_content_for_instance(instance).is_none() {
                        editor.close_tab_instance(instance, cx);
                    }
                }
            });
        }
    }
}
