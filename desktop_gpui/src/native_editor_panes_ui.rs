use super::*;

impl Workbench {
    /// Each pane owns a separate native viewport and its own EditorTabs.
    /// Dirty buffers are moved between owners, never cloned or reopened.
    pub(super) fn editor_for_pane(&self, pane: PaneSlot) -> Option<Entity<NativeEditor>> {
        match pane {
            PaneSlot::Primary => self.editor.clone(),
            PaneSlot::Secondary => self.secondary_editor.clone(),
        }
    }

    pub(super) fn editor_for_instance(
        &self,
        instance: u64,
        cx: &App,
    ) -> Option<(PaneSlot, Entity<NativeEditor>)> {
        for slot in [PaneSlot::Primary, PaneSlot::Secondary] {
            if let Some(editor) = self.editor_for_pane(slot) {
                if editor.read(cx).contains_tab_instance(instance) {
                    return Some((slot, editor));
                }
            }
        }
        None
    }

    pub(super) fn focused_editor(&self) -> Option<Entity<NativeEditor>> {
        self.editor_for_pane(self.mixed_panes.focused_pane())
            .or_else(|| self.editor.clone())
            .or_else(|| self.secondary_editor.clone())
    }

    /// The pane and opaque tab instance already editing `path`, if any.
    /// Canonical-path comparison lets preview/promotion reuse the live
    /// buffer instead of opening a second tab for the same file.
    pub(super) fn editor_instance_for_path(&self, path: &Path, cx: &Context<Self>) -> Option<(PaneSlot, u64)> {
        let canonical = dunce::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        [PaneSlot::Primary, PaneSlot::Secondary]
            .into_iter()
            .find_map(|pane| {
                let owner = self.editor_for_pane(pane)?;
                owner
                    .read(cx)
                    .file_backed_tab_instances()
                    .into_iter()
                    .find(|(_, open)| open == &canonical)
                    .map(|(instance, _)| (pane, instance))
            })
    }

    /// Focus the exact live editor tab `instance` in `pane` and make it the
    /// workbench's active mixed tab.
    pub(super) fn focus_editor_instance(
        &mut self,
        pane: PaneSlot,
        instance: u64,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(owner) = self.editor_for_pane(pane) else {
            return false;
        };
        if !owner.update(cx, |editor, cx| editor.activate_tab_instance(instance, cx)) {
            self.model
                .set_status("Finish editor composition before switching files");
            cx.notify();
            return false;
        }
        self.active_git_compare_tab = None;
        self.active_branch_range_tab = None;
        self.active_working_diff = None;
        self.markdown_previews.active = None;
        self.mixed_panes.activate(&WorkbenchTabIdentity::Editor {
            editor_epoch: self.editor_epoch,
            instance,
        });
        self.center_view = CenterView::Editor;
        self.uncover_workspace();
        true
    }

    /// Reuse a live main-window buffer before touching the preview model.
    /// A blocked activation (for example IME composition) must never fall
    /// through to a second buffer or be reported as a successful open.
    pub(super) fn focus_existing_main_editor_path(
        &mut self,
        path: &Path,
        cx: &mut Context<Self>,
    ) -> Option<bool> {
        let (pane, instance) = self.editor_instance_for_path(path, cx)?;
        if !self.focus_editor_instance(pane, instance, cx) {
            return Some(false);
        }
        self.preview_editors.remove(&instance);
        self.release_primary_center_overlays(pane);
        self.git_graph_center_open = false;
        self.explorer_preview_active = false;
        if self.model.release_path(path) {
            self.sync_mixed_tabs(cx);
            self.save_mixed_pane_layout(cx);
        }
        self.model
            .set_status("Focused existing editor buffer; no duplicate opened");
        cx.notify();
        Some(true)
    }

    /// Git and MCP open a real working file, not a read-only preview of a
    /// buffer that is already alive. Keep the old preview validation for new
    /// documents, but do not make live-buffer reuse depend on its capacity.
    /// Detached editors are routed by the caller (with a location for MCP).
    pub(super) fn open_main_working_editor_path(
        &mut self,
        candidate: &Path,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        let path = dunce::canonicalize(candidate).map_err(|_| "file_missing")?;
        if !path.starts_with(self.model.root()) || !path.is_file() {
            return Err("file_missing");
        }
        if let Some(focused) = self.focus_existing_main_editor_path(&path, cx) {
            return if focused { Ok(()) } else { Err("not_visible") };
        }
        if !self.model.open_path(&path) {
            return Err("file_missing");
        }
        self.open_editor(cx);
        let visible = self.center_view == CenterView::Editor
            && self.focused_editor().is_some_and(|owner| {
                let editor = owner.read(cx);
                !editor.tabs_empty() && editor.document().path() == Some(path.as_path())
            });
        if visible {
            Ok(())
        } else {
            Err("not_visible")
        }
    }

    pub(super) fn move_non_editor_tab_beside(
        &mut self,
        id: &WorkbenchTabIdentity,
        cx: &mut Context<Self>,
    ) -> bool {
        if matches!(id, WorkbenchTabIdentity::Editor { .. }) {
            return false;
        }
        let source = if self.mixed_panes.tabs_in(PaneSlot::Primary).contains(id) {
            PaneSlot::Primary
        } else if self.mixed_panes.tabs_in(PaneSlot::Secondary).contains(id) {
            PaneSlot::Secondary
        } else {
            return false;
        };
        match plan_open_beside(&self.mixed_panes, Some(source)) {
            OpenBesidePlan::Focus { .. } => {
                self.mixed_panes.activate(id);
                cx.notify();
                true
            }
            OpenBesidePlan::BlockedKeepOneInPrimary => {
                self.model.set_info_status(tr(
                    self.settings_menu_locale,
                    if self.mixed_panes.has_secondary() {
                        "Keep at least one tab in the first pane"
                    } else {
                        "Open another tab before moving this file to a second pane"
                    },
                ));
                cx.notify();
                false
            }
            OpenBesidePlan::MoveAndFocus {
                destination,
                split_right,
            } => {
                if split_right && !self.can_open_in_new_secondary_pane() {
                    self.model.set_error_status(tr(
                        self.settings_menu_locale,
                        "Cannot open another pane while restoring layout",
                    ));
                    cx.notify();
                    return false;
                }
                if !self.split_input_handoff_ready(cx) {
                    self.model.set_info_status(tr(
                        self.settings_menu_locale,
                        "Finish active input before opening in another pane",
                    ));
                    cx.notify();
                    return false;
                }
                if !self.mixed_panes.move_to(id, destination) {
                    return false;
                }
                if split_right && self.mixed_panes.has_secondary() {
                    self.mixed_panes.set_direction(PaneDirection::Right);
                }
                self.mixed_panes.activate(id);
                self.save_mixed_pane_layout(cx);
                self.refresh_terminal_split_output(cx);
                cx.notify();
                true
            }
            OpenBesidePlan::OpenIn { .. } => false,
        }
    }

    fn can_open_in_new_secondary_pane(&self) -> bool {
        self.detached_host_window.is_none()
            && self.mixed_layout_restore.is_none()
            && !self.startup_preview_restore_pending
            && !self.editor_transfer_in_progress
    }

    /// Open `candidate` in the opposite workbench pane (creating a horizontal
    /// right split when needed) without duplicating a live mutable buffer or
    /// emptying Primary. Matches Classic's open-in-other-pane semantics.
    pub(super) fn open_file_beside(
        &mut self,
        candidate: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Ok(path) = dunce::canonicalize(candidate) else {
            self.model
                .set_status("Cannot open this file; refresh the workspace index");
            cx.notify();
            return false;
        };
        if !path.starts_with(self.model.root()) || !path.is_file() {
            self.model
                .set_status("Cannot open this file; refresh the workspace index");
            cx.notify();
            return false;
        }
        if let Some(opened) = self.focus_detached_editor_path(&path, None, cx) {
            self.explorer_preview_active = false;
            return opened;
        }
        let existing = self.editor_instance_for_path(&path, cx);
        if let Some((_, instance)) = existing {
            self.preview_editors.remove(&instance);
        }
        let plan = plan_open_beside(&self.mixed_panes, existing.map(|(pane, _)| pane));
        match plan {
            OpenBesidePlan::Focus { pane } => {
                let Some((_, instance)) = existing else {
                    return false;
                };
                if !self.focus_editor_instance(pane, instance, cx) {
                    return false;
                }
                self.release_primary_center_overlays(pane);
                self.git_graph_center_open = false;
                self.explorer_preview_active = false;
                if let Some(editor) = self.editor_for_pane(pane) {
                    window.focus(&editor.read(cx).focus_handle(cx), cx);
                }
                self.sync_mixed_tabs(cx);
                cx.notify();
                true
            }
            OpenBesidePlan::BlockedKeepOneInPrimary => {
                if let Some((pane, instance)) = existing {
                    let _ = self.focus_editor_instance(pane, instance, cx);
                    self.release_primary_center_overlays(pane);
                    self.git_graph_center_open = false;
                    self.explorer_preview_active = false;
                    if let Some(editor) = self.editor_for_pane(pane) {
                        window.focus(&editor.read(cx).focus_handle(cx), cx);
                    }
                }
                self.model.set_info_status(tr(
                    self.settings_menu_locale,
                    if self.mixed_panes.has_secondary() {
                        "Keep at least one tab in the first pane"
                    } else {
                        "Open another tab before moving this file to a second pane"
                    },
                ));
                cx.notify();
                false
            }
            OpenBesidePlan::MoveAndFocus {
                destination,
                split_right,
            } => {
                let Some((_, instance)) = existing else {
                    return false;
                };
                if split_right && !self.can_open_in_new_secondary_pane() {
                    self.model.set_error_status(tr(
                        self.settings_menu_locale,
                        "Cannot open another pane while restoring layout",
                    ));
                    cx.notify();
                    return false;
                }
                if !self.split_input_handoff_ready(cx) {
                    self.model.set_info_status(tr(
                        self.settings_menu_locale,
                        "Finish active input before opening in another pane",
                    ));
                    cx.notify();
                    return false;
                }
                let id = WorkbenchTabIdentity::Editor {
                    editor_epoch: self.editor_epoch,
                    instance,
                };
                if !self.transfer_editor_to_pane(&id, destination, cx) {
                    return false;
                }
                if split_right && self.mixed_panes.has_secondary() {
                    self.mixed_panes.set_direction(PaneDirection::Right);
                }
                if !self.focus_editor_instance(destination, instance, cx) {
                    return false;
                }
                self.release_primary_center_overlays(destination);
                self.git_graph_center_open = false;
                self.explorer_preview_active = false;
                if let Some(editor) = self.editor_for_pane(destination) {
                    window.focus(&editor.read(cx).focus_handle(cx), cx);
                }
                self.save_mixed_pane_layout(cx);
                self.refresh_terminal_split_output(cx);
                cx.notify();
                true
            }
            OpenBesidePlan::OpenIn {
                destination,
                split_right,
            } => {
                if split_right && !self.can_open_in_new_secondary_pane() {
                    self.model.set_error_status(tr(
                        self.settings_menu_locale,
                        "Cannot open another pane while restoring layout",
                    ));
                    cx.notify();
                    return false;
                }
                if destination == PaneSlot::Secondary && !self.split_input_handoff_ready(cx) {
                    self.model.set_info_status(tr(
                        self.settings_menu_locale,
                        "Finish active input before opening in another pane",
                    ));
                    cx.notify();
                    return false;
                }
                let root = self.model.root().to_path_buf();
                let opened_status = if let Some(owner) = self.editor_for_pane(destination) {
                    owner
                        .update(cx, |editor, cx| editor.open_in_place(&root, &path, cx))
                        .map(|effect| effect.status().to_owned())
                } else {
                    let mut tabs = EditorTabs::new(self.draft_store());
                    match tabs.open_file_at_start(&root, &path) {
                        Ok(effect) => {
                            let status = effect.status().to_owned();
                            match destination {
                                PaneSlot::Primary => self.install_editor(tabs, cx),
                                PaneSlot::Secondary => self.install_secondary_editor(tabs, cx),
                            }
                            Ok(status)
                        }
                        Err(error) => Err(error),
                    }
                };
                match opened_status {
                    Ok(status) => {
                        self.model.set_status(status);
                        self.model.release_path(&path);
                        self.active_git_compare_tab = None;
                        self.active_branch_range_tab = None;
                        self.active_working_diff = None;
                        self.markdown_previews.active = None;
                        self.git_original_active = false;
                        self.git_graph_center_open = false;
                        self.explorer_preview_active = false;
                        self.center_view = CenterView::Editor;
                        self.release_primary_center_overlays(destination);
                        self.sync_mixed_tabs(cx);
                        if split_right && self.mixed_panes.has_secondary() {
                            self.mixed_panes.set_direction(PaneDirection::Right);
                        }
                        if let Some((pane, instance)) = self.editor_instance_for_path(&path, cx) {
                            let _ = self.focus_editor_instance(pane, instance, cx);
                            if let Some(editor) = self.editor_for_pane(pane) {
                                window.focus(&editor.read(cx).focus_handle(cx), cx);
                            }
                        }
                        self.save_mixed_pane_layout(cx);
                        cx.notify();
                        true
                    }
                    Err(error) => {
                        self.model.set_status(format!(
                            "Cannot edit {}: {error}. Recovery draft kept for investigation when one exists.",
                            path.display()
                        ));
                        cx.notify();
                        false
                    }
                }
            }
        }
    }

    fn all_editor_files_and_active(
        &self,
        cx: &Context<Self>,
    ) -> (Vec<(u64, PathBuf)>, Option<u64>) {
        let mut files = Vec::new();
        for editor in self.all_editor_owners() {
            files.extend(editor.read(cx).file_backed_tab_instances());
        }
        let active = self
            .focused_editor()
            .and_then(|editor| editor.read(cx).active_tab_instance());
        (files, active)
    }

    pub(super) fn observe_native_editor(&mut self, editor: &Entity<NativeEditor>, cx: &mut Context<Self>) {
        let workspace_generation = self.workspace_generation;
        cx.subscribe(
            editor,
            move |workbench, _, saved: &editor_ui::EditorFileSaved, cx| {
                if workbench.workspace_generation != workspace_generation {
                    return;
                }
                workbench
                    .native_web_preview
                    .borrow()
                    .reload_for_saved_path(&saved.path);
            },
        )
        .detach();
        cx.subscribe(
            editor,
            move |workbench, _, request: &editor_ui::EditorFileRequest, cx| {
                if workbench.workspace_generation != workspace_generation {
                    return;
                }
                // The editor is still being updated; run after its lease ends.
                let request = *request;
                let owner = cx.entity().downgrade();
                cx.defer(move |cx| {
                    let _ = request.window.update(cx, |_, window, cx| {
                        let _ = owner.update(cx, |view, cx| {
                            view.run_editor_file_request(request, window, cx)
                        });
                    });
                });
            },
        )
        .detach();
        cx.observe(editor, move |workbench, _, cx| {
            if workbench.workspace_generation != workspace_generation
                || workbench.editor_transfer_in_progress
            {
                return;
            }
            if workbench
                .editor
                .as_ref()
                .is_some_and(|entity| entity.read(cx).tabs_empty())
            {
                workbench.editor = None;
            }
            if workbench
                .secondary_editor
                .as_ref()
                .is_some_and(|entity| entity.read(cx).tabs_empty())
            {
                workbench.secondary_editor = None;
            }
            workbench.sync_markdown_previews(false, cx);
            let (files, active) = workbench.all_editor_files_and_active(cx);
            let files_changed = files != workbench.editor_file_layout_snapshot;
            let changed = files_changed || active != workbench.editor_active_layout_snapshot;
            workbench.editor_file_layout_snapshot = files;
            workbench.editor_active_layout_snapshot = active;
            if changed && workbench.mixed_layout_restore.is_none() {
                if files_changed {
                    // A live editor buffer is canonical for its path; drop
                    // any read-only preview chip that would duplicate it.
                    for (_, path) in &workbench.editor_file_layout_snapshot {
                        workbench.model.release_path(path);
                    }
                }
                workbench.sync_mixed_tabs(cx);
                workbench.save_mixed_pane_layout(cx);
            }
            cx.notify();
        })
        .detach();
    }

    pub(super) fn install_editor(&mut self, tabs: EditorTabs, cx: &mut Context<Self>) {
        if self.editor.is_none()
            && self.secondary_editor.is_none()
            && self.detached_editor_window.is_none()
        {
            self.editor_epoch = self.editor_epoch.wrapping_add(1);
        }
        let syntax_theme = self
            .settings_extra_values
            .get("editor.themeName")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("Alera")
            .to_owned();
        let editor = cx.new(|cx| NativeEditor::new(tabs, cx));
        self.configure_editor_owner(&editor, cx);
        let locale = self.settings_menu_locale;
        editor.update(cx, |editor, cx| {
            editor.set_local_tab_strip_visible(false, cx);
            editor.set_tab_size(self.native_settings.editor_tab_size, cx);
            editor.set_syntax_theme(&syntax_theme, cx);
            editor.set_locale(locale, cx);
        });
        self.editor = Some(editor.clone());
        (
            self.editor_file_layout_snapshot,
            self.editor_active_layout_snapshot,
        ) = self.all_editor_files_and_active(cx);
        self.observe_native_editor(&editor, cx);
    }

    pub(super) fn install_secondary_editor(&mut self, tabs: EditorTabs, cx: &mut Context<Self>) {
        // The first Editor might be created directly in an existing Host-only
        // second pane. It still needs a fresh generation-bound document ID.
        if self.editor.is_none()
            && self.secondary_editor.is_none()
            && self.detached_editor_window.is_none()
        {
            self.editor_epoch = self.editor_epoch.wrapping_add(1);
        }
        let syntax_theme = self
            .settings_extra_values
            .get("editor.themeName")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("Alera")
            .to_owned();
        let editor = cx.new(|cx| NativeEditor::new(tabs, cx));
        self.configure_editor_owner(&editor, cx);
        let locale = self.settings_menu_locale;
        editor.update(cx, |editor, cx| {
            editor.set_local_tab_strip_visible(false, cx);
            editor.set_tab_size(self.native_settings.editor_tab_size, cx);
            editor.set_syntax_theme(&syntax_theme, cx);
            editor.set_locale(locale, cx);
        });
        self.secondary_editor = Some(editor.clone());
        (
            self.editor_file_layout_snapshot,
            self.editor_active_layout_snapshot,
        ) = self.all_editor_files_and_active(cx);
        self.observe_native_editor(&editor, cx);
    }
}
