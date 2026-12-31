use super::*;

impl Workbench {
    pub(super) fn editor_dirty(&self, cx: &mut Context<Self>) -> bool {
        self.all_editor_owners()
            .any(|editor| editor.read(cx).has_unsaved_changes(cx))
    }

    pub(super) fn draft_store(&self) -> Option<EditorDraftStore> {
        self.session_store
            .as_ref()
            .map(|store| EditorDraftStore::new(store.state_dir()))
    }

    /// Restore only this workspace's unsaved scratch buffers. Corrupt draft
    /// records remain untouched on error; no workspace file is ever written.
    pub(super) fn restore_scratch_tabs(&mut self, cx: &mut Context<Self>) {
        let Some(store) = self.draft_store() else {
            return;
        };
        let mut tabs = EditorTabs::new(Some(store));
        match tabs.restore_scratch_drafts(self.model.root()) {
            Ok(0) => {}
            Ok(count) => {
                self.install_editor(tabs, cx);
                self.model.set_status(format!(
                    "Recovered {count} unsaved scratch tab(s) from local state; review before saving"
                ));
            }
            Err(error) => self.model.set_status(format!(
                "Scratch recovery blocked: {error}. Local recovery files were kept."
            )),
        }
    }

    pub(super) fn refresh_shared_scratch_tabs(
        &mut self,
        window: gpui::AnyWindowHandle,
        cx: &mut Context<Self>,
    ) {
        if self.scratch_tabs_refresh_loading || self.session_store.is_none() {
            return;
        }
        if self.runtime_bridge.is_none() {
            self.runtime_bridge = RuntimeCliBridge::discover().ok();
        }
        let Some(bridge) = self.runtime_bridge.clone() else {
            return;
        };
        let state_root = self
            .session_store
            .as_ref()
            .map(|store| store.state_dir().to_path_buf());
        let Some(state_root) = state_root else {
            return;
        };
        let root = self.model.root().to_path_buf();
        let workspace_generation = self.workspace_generation;
        self.scratch_tabs_refresh_loading = true;
        self.scratch_tabs_refresh_request = self.scratch_tabs_refresh_request.wrapping_add(1);
        let request = self.scratch_tabs_refresh_request;
        cx.spawn(async move |view, cx| {
            let root_for_refresh = root.clone();
            let result = cx
                .background_spawn(async move {
                    let workspaces = bridge.list_registered_workspaces()?;
                    let workspace_id =
                        select_registered_host_workspace(&root_for_refresh, &workspaces)?;
                    let store = EditorDraftStore::with_host(
                        &state_root,
                        bridge,
                        workspace_id,
                    );
                    if !store.shared_scratch_enabled() {
                        return Ok::<_, std::io::Error>(None);
                    }
                    let refreshed = store.restore_shared_scratch(&root_for_refresh)?;
                    Ok(Some((store, refreshed)))
                })
                .await;
            let _ = window.update(cx, |_, window, cx| {
                view.update(cx, |view, cx| {
                    if view.scratch_tabs_refresh_request != request {
                        return;
                    }
                    view.scratch_tabs_refresh_loading = false;
                    if view.workspace_generation != workspace_generation {
                        return;
                    }
                    match result {
                        Ok(Some((store, refreshed))) => {
                            view.apply_shared_scratch_documents(
                                &root,
                                store,
                                refreshed,
                                window,
                                cx,
                            );
                        }
                        Ok(None) => {}
                        Err(error) => view.model.set_error_status(
                            alera_gpui_desktop::native_i18n::tr_message(
                                view.settings_menu_locale,
                                &format!(
                                    "Scratch tab refresh failed; local text is preserved: {error}"
                                ),
                            ),
                        ),
                    }
                })
            });
        })
        .detach();
    }

    fn apply_shared_scratch_documents(
        &mut self,
        root: &Path,
        store: EditorDraftStore,
        refreshed: alera_gpui_desktop::editor::SharedScratchRestore,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let confirmed_local_writes = refreshed.confirmed_local_writes;
        let documents = refreshed.documents;
        let conflicts = refreshed.conflicts;
        let current_conflicts = conflicts
            .iter()
            .map(|id| (root.to_path_buf(), id.clone()))
            .collect::<HashSet<_>>();
        let newly_conflicted = conflicts
            .iter()
            .filter(|id| {
                !self
                    .notified_shared_scratch_conflicts
                    .contains(&(root.to_path_buf(), (*id).clone()))
            })
            .cloned()
            .collect::<Vec<_>>();
        self.notified_shared_scratch_conflicts = current_conflicts;
        if !newly_conflicted.is_empty() {
            let titles = newly_conflicted
                .iter()
                .map(|id| {
                    documents
                        .iter()
                        .find(|document| document.scratch_id() == Some(id.as_str()))
                        .and_then(|document| document.scratch_title())
                        .unwrap_or("Untitled")
                })
                .collect::<Vec<_>>()
                .join(", ");
            let message = alera_gpui_desktop::native_i18n::tr_message(
                self.settings_menu_locale,
                &format!(
                    "Scratch conflict in {titles}. Your local text is in the affected tabs and their recovery drafts; the Host version is on the Host."
                ),
            );
            self.toasts.update(cx, |host, cx| {
                host.push_scratch_conflict(&message, cx);
            });
        }
        if !conflicts.is_empty() {
            cx.notify();
        }
        if self.editor.is_none() && self.secondary_editor.is_none() {
            if documents.is_empty() {
                return;
            }
            let mut tabs = EditorTabs::new(Some(store));
            match tabs.reconcile_shared_scratch_documents(
                root,
                documents,
                &confirmed_local_writes,
                &conflicts,
            ) {
                Ok(_) => self.install_editor(tabs, cx),
                Err(error) => self.model.set_error_status(
                    alera_gpui_desktop::native_i18n::tr_message(
                        self.settings_menu_locale,
                        &format!("Scratch tab refresh failed; local text is preserved: {error}"),
                    ),
                ),
            }
            return;
        }

        let secondary_ids: std::collections::HashSet<String> = self.secondary_editor.as_ref().map_or_else(
            Default::default,
            |editor| {
                editor
                    .read(cx)
                    .scratch_tab_instances()
                    .into_iter()
                    .map(|(_, id)| id)
                    .collect::<std::collections::HashSet<_>>()
            },
        );
        let mut primary_documents = Vec::new();
        let mut secondary_documents = Vec::new();
        for document in documents {
            let Some(id) = document.scratch_id().map(ToOwned::to_owned) else {
                continue;
            };
            if self.editor.is_none() || secondary_ids.contains(&id) {
                secondary_documents.push(document);
            } else {
                primary_documents.push(document);
            }
        }
        if let Some(editor) = self.editor.clone() {
            if let Err(error) = editor.update(cx, |editor, cx| {
                editor.reconcile_shared_scratch_documents(
                    root,
                    primary_documents,
                    &confirmed_local_writes,
                    &conflicts,
                    store.clone(),
                    window,
                    cx,
                )
            }) {
                self.model.set_error_status(alera_gpui_desktop::native_i18n::tr_message(
                    self.settings_menu_locale,
                    &format!("Scratch tab refresh failed; local text is preserved: {error}"),
                ));
            }
        }
        if let Some(editor) = self.secondary_editor.clone() {
            if let Err(error) = editor.update(cx, |editor, cx| {
                editor.reconcile_shared_scratch_documents(
                    root,
                    secondary_documents,
                    &confirmed_local_writes,
                    &conflicts,
                    store,
                    window,
                    cx,
                )
            }) {
                self.model.set_error_status(alera_gpui_desktop::native_i18n::tr_message(
                    self.settings_menu_locale,
                    &format!("Scratch tab refresh failed; local text is preserved: {error}"),
                ));
            }
        }
    }

    pub(super) fn open_editor(&mut self, cx: &mut Context<Self>) {
        self.active_git_compare_tab = None;
        self.active_branch_range_tab = None;
        self.active_working_diff = None;
        self.markdown_previews.active = None;
        self.git_original_active = false;
        self.git_graph_center_open = false;
        let Some(path) = self.model.selected_path().map(PathBuf::from) else {
            self.model.set_status("Choose a text file before editing");
            cx.notify();
            return;
        };
        self.explorer_preview_active = false;
        let root = self.model.root().to_path_buf();
        if self.focus_detached_editor_path(&path, None, cx).is_some() {
            self.model.release_path(&path);
            return;
        }
        // Never open the same disk file as two independent mutable buffers.
        // If a pane already owns it, focus that exact existing document.
        if self.focus_existing_main_editor_path(&path, cx).is_some() {
            return;
        }
        if self.editor.is_none() {
            let mut tabs = EditorTabs::new(self.draft_store());
            match tabs.open_file_at_start(&root, &path) {
                Ok(effect) => {
                    self.model.set_status(effect.status());
                    self.install_editor(tabs, cx);
                    self.model.release_path(&path);
                    self.center_view = CenterView::Editor;
                    self.release_primary_center_overlays(PaneSlot::Primary);
                }
                Err(error) => self.model.set_status(format!(
                    "Cannot edit {}: {error}. Recovery draft kept for investigation when one exists.",
                    path.display()
                )),
            }
            self.sync_mixed_tabs(cx);
            self.save_mixed_pane_layout(cx);
            cx.notify();
            return;
        }
        let owner = self.focused_editor().expect("primary editor installed");
        let result = owner.update(cx, |editor, cx| editor.open_in_place(&root, &path, cx));
        match result {
            Ok(effect) => {
                self.model.set_status(effect.status());
                self.model.release_path(&path);
                self.center_view = CenterView::Editor;
                self.release_primary_center_overlays(self.mixed_panes.focused_pane());
            }
            Err(error) => self.model.set_status(format!(
                "Cannot edit {}: {error}. Recovery draft kept for investigation when one exists.",
                path.display()
            )),
        }
        self.sync_mixed_tabs(cx);
        self.save_mixed_pane_layout(cx);
        cx.notify();
    }

    pub(super) fn save_editor(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = self.focused_editor() else {
            return;
        };
        if editor.read(cx).tabs_empty() {
            self.model.set_status("Open or create a file before saving");
            cx.notify();
            return;
        }
        let path = editor.read(cx).document().path().map(PathBuf::from);
        if path.is_none() {
            // Align with Flutter: saving Untitled opens Save As instead of
            // refusing with "Scratch document requires Save As".
            editor.update(cx, |editor, cx| editor.prompt_save_as(cx));
            self.model
                .set_status("Choose a workspace path to save the untitled file");
            cx.notify();
            return;
        }
        let saved = editor.update(cx, |editor, cx| editor.save(cx));
        if saved {
            if self.model.selected_path() == path.as_deref() {
                self.model.reload_active();
            }
        }
        let status = editor.read(cx).status_text().to_owned();
        self.model.set_status(status);
        cx.notify();
    }

    pub(super) fn save_all_editors(&mut self, cx: &mut Context<Self>) {
        let mut report = SaveAllReport::default();
        let mut first_untitled = None;
        // Each split pane owns distinct live editor documents. Never switch
        // tabs merely to save file-backed buffers in an inactive pane.
        for editor in self.all_editor_owners() {
            let pane_report = editor.update(cx, |editor, cx| editor.save_all(cx));
            if pane_report.needs_save_as > 0 && first_untitled.is_none() {
                first_untitled = Some(editor);
            }
            report.merge(pane_report);
        }
        if report.saved > 0 {
            self.model.reload_active();
        }
        let status = if first_untitled.is_some() {
            format!(
                "{}; opening Save As for first untitled file",
                report.status()
            )
        } else {
            report.status()
        };
        self.model.set_status(status);
        if let Some(editor) = first_untitled {
            editor.update(cx, |editor, cx| {
                editor.prompt_first_dirty_untitled_save_as(cx);
            });
            self.center_view = CenterView::Editor;
        }
        cx.notify();
    }

    pub(super) fn new_editor_in_pane(&mut self, pane: PaneSlot, cx: &mut Context<Self>) {
        if self.refuse_without_project(cx) {
            return;
        }
        if pane == PaneSlot::Secondary && !self.mixed_panes.has_secondary() {
            self.model
                .set_status("Split a tab before creating a file in the second pane");
            cx.notify();
            return;
        }
        self.active_git_compare_tab = None;
        self.active_branch_range_tab = None;
        self.active_working_diff = None;
        self.markdown_previews.active = None;
        self.explorer_preview_active = false;
        let root = self.model.root().to_path_buf();
        let mut opened = false;
        if self.editor_for_pane(pane).is_none() {
            let mut tabs = EditorTabs::new(self.draft_store());
            match tabs.open_scratch(&root) {
                Ok(effect) => {
                    self.model.set_status(effect.status());
                    match pane {
                        PaneSlot::Primary => self.install_editor(tabs, cx),
                        PaneSlot::Secondary => self.install_secondary_editor(tabs, cx),
                    }
                    self.center_view = CenterView::Editor;
                    opened = true;
                }
                Err(error) => self
                    .model
                    .set_status(format!("Cannot create an editor: {error}")),
            }
        } else if let Some(owner) = self.editor_for_pane(pane) {
            let result = owner.update(cx, |editor, cx| editor.open_scratch(&root, cx));
            match result {
                Ok(effect) => {
                    self.model.set_status(effect.status());
                    self.center_view = CenterView::Editor;
                    opened = true;
                }
                Err(error) => self
                    .model
                    .set_status(format!("Cannot create an editor: {error}")),
            }
        }
        if opened {
            self.release_primary_center_overlays(pane);
        }
        self.mixed_panes.focus_pane(pane);
        self.sync_mixed_tabs(cx);
        self.save_mixed_pane_layout(cx);
        cx.notify();
    }

    pub(super) fn new_editor(&mut self, cx: &mut Context<Self>) {
        self.new_editor_in_pane(self.mixed_panes.focused_pane(), cx);
    }

    pub(super) fn persist_preview_selection_change(&mut self, closed: bool, cx: &mut Context<Self>) {
        self.persist_session();
        if !self.mixed_panes.has_secondary() {
            return;
        }
        if closed
            && self.model.tabs().is_empty()
            && self.mixed_panes.tabs_in(PaneSlot::Primary).is_empty()
            && self.split_input_handoff_ready(cx)
        {
            // With its last visible document closed, Primary no longer has
            // any content. Bring the existing sibling home without closing it.
            self.unsplit_mixed_panes(cx);
            self.refresh_terminal_split_output(cx);
        } else {
            self.save_mixed_pane_layout(cx);
        }
    }

    pub(super) fn persist_session(&mut self) {
        if self.startup_preview_restore_pending {
            return;
        }
        if let Some(store) = &self.session_store {
            if let Err(error) = store.save(&self.model) {
                eprintln!("Alera GPUI: unable to persist preview session: {error}");
                self.model
                    .set_status(format!("Preview state not saved: {error}"));
            } else if let Ok(recent) = store.recent_workspaces() {
                self.recent_workspaces = recent;
            }
        }
    }
}
