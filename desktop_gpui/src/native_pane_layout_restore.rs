use super::*;

impl Workbench {
    pub(super) fn valid_editor_layout_key(relative: &Path) -> bool {
        relative.components().next().is_some()
            && relative
                .components()
                .all(|component| matches!(component, Component::Normal(_)))
    }

    /// File-backed tabs use checked workspace-relative paths. Unsaved scratch
    /// tabs use a bounded opaque EditorDraftStore recovery ID; the layout
    /// contains no raw scratch text or Host/PTy identity.
    pub(super) fn editor_layout_keys(&self, cx: &Context<Self>) -> Vec<(WorkbenchTabIdentity, String)> {
        let mut keys = Vec::new();
        for editor in self.all_editor_owners() {
            for (instance, path) in editor.read(cx).file_backed_tab_instances() {
                let key = match path.strip_prefix(self.model.root()) {
                    Ok(relative) => Self::valid_editor_layout_key(relative)
                        .then(|| relative.to_string_lossy().into_owned()),
                    Err(_) => outside_layout_key(&path),
                };
                if let Some(key) = key {
                    keys.push((
                        WorkbenchTabIdentity::Editor {
                            editor_epoch: self.editor_epoch,
                            instance,
                        },
                        key,
                    ));
                }
            }
            for (instance, scratch_id) in editor.read(cx).scratch_tab_instances() {
                if let Some(key) = scratch_layout_key(&scratch_id) {
                    keys.push((
                        WorkbenchTabIdentity::Editor {
                            editor_epoch: self.editor_epoch,
                            instance,
                        },
                        key,
                    ));
                }
            }
        }
        keys
    }

    pub(super) fn load_mixed_pane_layout(&mut self, cx: &mut Context<Self>) {
        self.mixed_layout_restore = None;
        self.mixed_layout_read_only = false;
        let Some(store) = self.session_store.as_ref() else {
            return;
        };
        let result = store
            .workbench_layout_path(self.model.root())
            .and_then(|path| SavedWorkbenchLayoutV1::load_from_path(&path));
        match result {
            Ok(Some(saved)) => {
                if saved.axis == SavedWorkbenchAxis::Vertical
                    && self.mixed_panes.axis() != PaneAxis::Vertical
                {
                    self.mixed_panes.toggle_axis();
                }
                self.set_mcp_git_history_tab_open(saved.git_history_tab_open);
                self.git_graph_center_open = saved.git_history_tab_active;
                if saved.git_history_tab_open {
                    self.git_history_options.all_branches =
                        saved.git_history_tab_all_branches.unwrap_or(true);
                    self.git_history_options.favorites_only = saved.git_history_tab_favorites_only;
                    self.git_history_options.selected_ref =
                        saved.git_history_tab_selected_ref.clone();
                    self.git_history_options.merged_visibility = saved
                        .git_history_tab_merged_visibility
                        .as_deref()
                        .and_then(GitMergedBranchVisibility::from_key)
                        .unwrap_or_default();
                    self.git_history_options.merged_target_ref =
                        saved.git_history_tab_merged_target_ref.clone();
                }
                self.load_saved_working_diffs(&saved.git_diff_tabs);
                self.load_saved_commit_tabs(&saved.git_commit_tabs, cx);
                self.mixed_layout_restore = Some(saved);
            }
            Ok(None) => {}
            Err(error) => {
                // Do not overwrite a malformed or unknown-version snapshot.
                self.mixed_layout_read_only = true;
                eprintln!("Alera GPUI: mixed pane layout recovery kept: {error}");
            }
        }
    }

    fn kept_primary_preview_key(&self) -> Option<&str> {
        let preview = self.model.active_document()?;
        if preview.transient {
            return None;
        }
        preview.path.strip_prefix(self.model.root()).ok()?.to_str()
    }

    pub(super) fn save_mixed_pane_layout(&mut self, cx: &Context<Self>) {
        // Do not overwrite saved Host/Editor pane assignments before the
        // first authenticated Host inventory restores their previews.
        if self.mixed_layout_read_only || self.mixed_layout_restore.is_some() {
            return;
        }
        let Some(store) = self.session_store.as_ref() else {
            return;
        };
        let Ok(path) = store.workbench_layout_path(self.model.root()) else {
            return;
        };
        let keys = self.editor_layout_keys(cx);
        let key_for = |identity: &WorkbenchTabIdentity| {
            keys.iter()
                .find(|(id, _)| id == identity)
                .map(|(_, key)| key.clone())
        };
        let pane_keys = |slot: PaneSlot| {
            self.mixed_panes
                .tabs_in(slot)
                .iter()
                .filter_map(&key_for)
                .collect::<Vec<_>>()
        };
        let host_for = |id: &WorkbenchTabIdentity| match id {
            WorkbenchTabIdentity::Host(target) => Some(SavedWorkbenchHostTab::new(
                target.handle.clone(),
                target.workspace_id(),
                target.tab_id(),
            )),
            _ => None,
        };
        let host_keys = |slot: PaneSlot| {
            self.strip_host_targets(slot)
                .into_iter()
                .filter_map(|target| host_for(&WorkbenchTabIdentity::Host(target)))
                .collect::<Vec<_>>()
        };
        let web_preview_for = |id: &WorkbenchTabIdentity| match id {
            WorkbenchTabIdentity::WebPreview(tab_id) => Some(tab_id.clone()),
            _ => None,
        };
        let web_preview_keys = |slot: PaneSlot| {
            self.mixed_panes
                .tabs_in(slot)
                .iter()
                .filter_map(&web_preview_for)
                .collect::<Vec<_>>()
        };
        // Independent windows are transient presentation, not a new
        // persistence format. Recover their files/drafts docked after restart.
        let mut primary_editors = pane_keys(PaneSlot::Primary);
        let mut secondary_editors = pane_keys(PaneSlot::Secondary);
        let mut pinned_editors = self
            .mixed_tabs
            .pinned()
            .iter()
            .filter_map(&key_for)
            .collect::<Vec<_>>();
        if let Some(entry) = self.detached_editor_window.as_ref() {
            if let Some(key) = key_for(&entry.placement.identity()) {
                let destination = self
                    .detached_editor_return_destination(cx)
                    .unwrap_or(PaneSlot::Primary);
                let keys = if destination == PaneSlot::Primary {
                    &mut primary_editors
                } else {
                    &mut secondary_editors
                };
                if !keys.contains(&key) {
                    keys.push(key.clone());
                }
                if entry.placement.pinned && !pinned_editors.contains(&key) {
                    pinned_editors.push(key);
                }
            }
        }
        let saved = SavedWorkbenchLayoutV1 {
            version: WORKBENCH_LAYOUT_VERSION,
            split_enabled: self.mixed_panes.has_secondary() || !secondary_editors.is_empty(),
            axis: if self.mixed_panes.axis() == PaneAxis::Horizontal {
                SavedWorkbenchAxis::Horizontal
            } else {
                SavedWorkbenchAxis::Vertical
            },
            secondary_first: self.mixed_panes.secondary_first(),
            focused_pane: if self.mixed_panes.focused_pane() == PaneSlot::Primary {
                SavedWorkbenchPane::Primary
            } else {
                SavedWorkbenchPane::Secondary
            },
            primary_editors,
            secondary_editors,
            primary_active_editor: self
                .mixed_panes
                .active_in(PaneSlot::Primary)
                .and_then(&key_for),
            secondary_active_editor: self
                .mixed_panes
                .active_in(PaneSlot::Secondary)
                .and_then(&key_for),
            pinned_editors,
            preview_editors: self
                .mixed_tabs
                .entries()
                .iter()
                .map(|tab| &tab.identity)
                .filter(|id| self.is_preview_tab(id))
                .filter_map(&key_for)
                .collect(),
            pinned_hosts: self
                .mixed_tabs
                .pinned()
                .iter()
                .filter_map(&host_for)
                .collect(),
            primary_hosts: host_keys(PaneSlot::Primary),
            secondary_hosts: host_keys(PaneSlot::Secondary),
            primary_active_host: self
                .mixed_panes
                .active_in(PaneSlot::Primary)
                .and_then(&host_for),
            secondary_active_host: self
                .mixed_panes
                .active_in(PaneSlot::Secondary)
                .and_then(&host_for),
            primary_web_previews: web_preview_keys(PaneSlot::Primary),
            secondary_web_previews: web_preview_keys(PaneSlot::Secondary),
            pinned_web_previews: self
                .mixed_tabs
                .pinned()
                .iter()
                .filter_map(&web_preview_for)
                .collect(),
            primary_active_web_preview: self
                .mixed_panes
                .active_in(PaneSlot::Primary)
                .and_then(&web_preview_for),
            secondary_active_web_preview: self
                .mixed_panes
                .active_in(PaneSlot::Secondary)
                .and_then(&web_preview_for),
            primary_kept_preview: (self.mixed_panes.has_secondary()
                && self.mixed_panes.tabs_in(PaneSlot::Primary).is_empty()
                && self.exposed_legacy_preview_ticket().is_some())
            .then(|| self.kept_primary_preview_key().map(str::to_owned))
            .flatten(),
            git_history_tab_open: self.git_history_tab_open,
            git_history_tab_secondary: self
                .mixed_panes
                .tabs_in(PaneSlot::Secondary)
                .contains(&WorkbenchTabIdentity::GitHistory),
            git_history_tab_pinned: self.mixed_tabs.is_pinned(&WorkbenchTabIdentity::GitHistory),
            git_history_tab_active: self.git_graph_center_open,
            git_history_tab_all_branches: self
                .git_history_tab_open
                .then_some(self.git_history_options.all_branches),
            git_history_tab_favorites_only: self.git_history_options.favorites_only,
            git_history_tab_selected_ref: self.git_history_options.selected_ref.clone(),
            git_history_tab_merged_visibility: (self.git_history_options.merged_visibility
                != GitMergedBranchVisibility::ShowAll)
                .then(|| self.git_history_options.merged_visibility.key().to_owned()),
            git_history_tab_merged_target_ref: self.git_history_options.merged_target_ref.clone(),
            git_diff_tabs: self.saved_working_diffs(),
            git_commit_tabs: self.saved_commit_tabs(),
        };
        if let Err(error) = saved.save_to_path(&path) {
            eprintln!("Alera GPUI: could not save mixed pane layout: {error}");
        } else {
            self.mixed_layout_restore = None;
        }
    }

    /// File-backed Editor recovery opens files and may trigger language
    /// services. Delaying it just past first paint avoids a large synchronous
    /// I/O batch before the Native window becomes interactive.
    ///
    /// A workspace switch invalidates this task; no stale file from another
    /// Worktree may be restored into the new one.
    pub(super) fn restore_file_tabs_after_first_paint(&mut self, cx: &mut Context<Self>) {
        if self.mixed_layout_restore.is_none() {
            return;
        }
        self.startup_editor_restore_pending = true;
        let generation = self.workspace_generation;
        cx.spawn(async move |view, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(150))
                .await;
            view.update(cx, |view, cx| {
                if view.workspace_generation != generation {
                    view.startup_editor_restore_pending = false;
                    return;
                }
                if view.mixed_layout_restore.is_none() {
                    view.startup_editor_restore_pending = false;
                    return;
                }
                // Keep the pending guard set while files open. A nested strip
                // sync must not consume the saved layout before every buffer
                // exists. set_pinned ignores identities that are not in the
                // strip yet, so the layout is applied only after reconcile.
                view.restore_file_tabs_from_pane_layout(cx);
                view.startup_editor_restore_pending = false;
                view.sync_mixed_tabs(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Read the saved read-only preview after the window exists. File contents
    /// stay on a background thread. A workspace switch during the read keeps
    /// the on-disk snapshot and drops the late result.
    pub(super) fn defer_preview_session_restore(&mut self, startup_started: Instant, cx: &mut Context<Self>) {
        let Some(store) = self.session_store.clone() else {
            trace_native_startup(startup_started, "preview_session_restored");
            return;
        };
        self.startup_preview_restore_pending = true;
        let root = self.model.root().to_path_buf();
        let generation = self.workspace_generation;
        cx.spawn(async move |view, cx| {
            let restored = cx
                .background_executor()
                .spawn(async move {
                    let mut model = WorkbenchModel::session_restore_model(&root)
                        .map_err(|error| error.to_string())?;
                    store
                        .restore(&mut model)
                        .map_err(|error| error.to_string())?;
                    Ok(model)
                })
                .await;
            view.update(cx, |view, cx| {
                view.finish_deferred_preview_restore(generation, restored, startup_started, cx);
            })
            .ok();
        })
        .detach();
    }

    fn finish_deferred_preview_restore(
        &mut self,
        generation: u64,
        restored: Result<WorkbenchModel, String>,
        startup_started: Instant,
        cx: &mut Context<Self>,
    ) {
        if self.workspace_generation != generation || !self.startup_preview_restore_pending {
            self.startup_preview_restore_pending = false;
            trace_native_startup(startup_started, "preview_session_restored");
            return;
        }
        self.startup_preview_restore_pending = false;
        match restored {
            Ok(restored) => {
                if self.model.adopt_deferred_preview(restored) {
                    if let Some(store) = &self.session_store {
                        if let Err(error) = store.save(&self.model) {
                            eprintln!("Alera GPUI: cannot save preview session: {error}");
                        }
                    }
                }
            }
            Err(error) => {
                eprintln!("Alera GPUI: cannot restore preview session: {error}");
                self.model
                    .set_status(format!("Previous preview session unavailable: {error}"));
            }
        }
        if self
            .mixed_layout_restore
            .as_ref()
            .is_some_and(|saved| saved.primary_kept_preview.is_some())
        {
            self.apply_restored_mixed_panes(cx);
        }
        trace_native_startup(startup_started, "preview_session_restored");
        cx.notify();
    }

    /// Recover only files that are validated by the ordinary EditorTabs
    /// path guard. A saved relative key never authorizes reading outside
    /// this workspace and never restores a Host session.
    pub(super) fn restore_file_tabs_from_pane_layout(&mut self, cx: &mut Context<Self>) {
        let Some(saved) = self.mixed_layout_restore.clone() else {
            return;
        };
        let root = self.model.root().to_path_buf();
        let mut restored = 0_usize;
        let mut restored_files = Vec::new();
        for key in saved
            .primary_editors
            .iter()
            .chain(saved.secondary_editors.iter())
            .take(MAX_EDITOR_TABS)
        {
            // Scratch draft documents were independently recovered by
            // EditorDraftStore. Their opaque layout keys are never paths
            // and must not trigger filesystem reads or duplicate buffers.
            if key.starts_with(SCRATCH_EDITOR_KEY_PREFIX) {
                continue;
            }
            if let Some(outside) = outside_path_from_layout_key(key) {
                let folder = alera_gpui_desktop::dropped_files::document_root(&root, outside);
                restored += usize::from(self.open_restored_file(&folder, outside, cx).is_ok());
                continue;
            }
            let relative = Path::new(key);
            if !Self::valid_editor_layout_key(relative) {
                eprintln!("Alera GPUI: refused unsafe persisted editor path");
                continue;
            }
            let path = root.join(relative);
            if self.open_restored_file(&root, &path, cx).is_ok() {
                restored += 1;
                restored_files.push(path);
            }
        }
        // A file restored into a real editor buffer is owned by that tab;
        // drop any read-only preview tab that would render as a duplicate.
        for path in restored_files {
            self.model.release_path(&path);
        }
        if restored > 0 {
            let desired = if saved.focused_pane == SavedWorkbenchPane::Secondary {
                saved
                    .secondary_active_editor
                    .as_ref()
                    .or(saved.primary_active_editor.as_ref())
            } else {
                saved
                    .primary_active_editor
                    .as_ref()
                    .or(saved.secondary_active_editor.as_ref())
            };
            if let Some((WorkbenchTabIdentity::Editor { instance, .. }, _)) = self
                .editor_layout_keys(cx)
                .into_iter()
                .find(|(_, key)| desired.is_some_and(|wanted| wanted == key))
            {
                if let Some(editor) = self.editor.clone() {
                    editor.update(cx, |editor, cx| {
                        editor.activate_tab_instance(instance, cx);
                    });
                }
            }
            self.center_view = CenterView::Editor;
            self.model.set_status(format!(
                "Restored {restored} editable file tab(s) into GPUI panes"
            ));
        }
    }

    pub(super) fn apply_restored_mixed_panes(&mut self, cx: &mut Context<Self>) {
        if self.startup_editor_restore_pending {
            // Do not consume pane order before delayed file buffers exist.
            return;
        }
        let Some(saved) = self.mixed_layout_restore.take() else {
            return;
        };
        if self.startup_preview_restore_pending && saved.primary_kept_preview.is_some() {
            // A display hint cannot bring back a file. Wait for session
            // restoration to validate and recover that exact preview.
            self.mixed_layout_restore = Some(saved);
            return;
        }
        // The first render happens before the asynchronous authenticated Host
        // list. Wait for TerminalLayout to restore its preview identities;
        // otherwise this one-shot layout would discard secondary Host slots.
        if self.terminal_layout_restore.is_some()
            && (!saved.primary_hosts.is_empty() || !saved.secondary_hosts.is_empty())
        {
            self.mixed_layout_restore = Some(saved);
            return;
        }
        if self.web_preview_loading
            && (!saved.primary_web_previews.is_empty()
                || !saved.secondary_web_previews.is_empty()
                || saved.primary_active_web_preview.is_some()
                || saved.secondary_active_web_preview.is_some())
        {
            self.mixed_layout_restore = Some(saved);
            return;
        }
        if self.web_preview_error.is_some()
            && (!saved.primary_web_previews.is_empty()
                || !saved.secondary_web_previews.is_empty()
                || saved.primary_active_web_preview.is_some()
                || saved.secondary_active_web_preview.is_some())
        {
            self.mixed_layout_restore = Some(saved);
            return;
        }
        let keys = self.editor_layout_keys(cx);
        if keys.is_empty()
            && (!saved.primary_editors.is_empty() || !saved.secondary_editors.is_empty())
        {
            self.mixed_layout_restore = Some(saved);
            return;
        }
        for (id, key) in &keys {
            if saved.secondary_editors.contains(key) {
                self.transfer_editor_to_pane(id, PaneSlot::Secondary, cx);
            }
        }
        // Host hints can only reposition already-open tabs verified against
        // the current authenticated Host inventory. They cannot attach or
        // spawn terminals, nor can a recycled handle claim the old pane.
        if !self.terminals.session_list_is_stale() {
            self.mixed_panes.restore_live_host_positions(
                &saved.primary_hosts,
                &saved.secondary_hosts,
                &self.terminals.sessions,
            );
            self.mixed_panes
                .restore_host_order(PaneSlot::Primary, &saved.primary_hosts);
            self.mixed_panes
                .restore_host_order(PaneSlot::Secondary, &saved.secondary_hosts);
            self.mixed_tabs
                .restore_host_order(saved.primary_hosts.iter().chain(&saved.secondary_hosts));
        }
        for id in &saved.secondary_web_previews {
            if self.web_preview_record(id).is_some() {
                self.mixed_panes
                    .move_to(&WorkbenchTabIdentity::WebPreview(id.clone()), PaneSlot::Secondary);
            }
        }
        self.mixed_panes
            .restore_web_preview_order(PaneSlot::Primary, &saved.primary_web_previews);
        self.mixed_panes
            .restore_web_preview_order(PaneSlot::Secondary, &saved.secondary_web_previews);
        // Scratch drafts are discovered before file-backed Editors. Reorder
        // both the visible strip and the native Ctrl+Tab sequence only after
        // transferring the actual document owners to their saved panes.
        for (slot, saved_keys) in [
            (PaneSlot::Primary, &saved.primary_editors),
            (PaneSlot::Secondary, &saved.secondary_editors),
        ] {
            let desired = saved_keys
                .iter()
                .filter_map(|wanted| {
                    keys.iter()
                        .find(|(_, key)| key == wanted)
                        .map(|(id, _)| id.clone())
                })
                .collect::<Vec<_>>();
            self.mixed_panes.restore_editor_order(slot, &desired);
            let instances = desired
                .iter()
                .filter_map(|id| match id {
                    WorkbenchTabIdentity::Editor { instance, .. } => Some(*instance),
                    _ => None,
                })
                .collect::<Vec<_>>();
            if let Some(owner) = self.editor_for_pane(slot) {
                owner.update(cx, |editor, cx| {
                    editor.restore_tab_order_by_instances(&instances, cx);
                });
            }
        }
        // Restore Editor pins only for tabs that actually exist in the
        // recovered NativeEditor instances.
        for (id, key) in &keys {
            if saved.pinned_editors.contains(key) {
                self.mixed_tabs.set_pinned(id, true);
            }
            if let (true, WorkbenchTabIdentity::Editor { instance, .. }) =
                (saved.preview_editors.contains(key), id)
            {
                self.preview_editors.insert(*instance);
            }
        }
        // A Host pin is only a display preference. Validate all three
        // identities against the currently authenticated and running Host
        // inventory before pinning an already-visible preview; never use a
        // saved hint to create or attach a PTY.
        if !self.terminals.session_list_is_stale() {
            for hint in &saved.pinned_hosts {
                let verified = self.terminals.sessions.iter().any(|session| {
                    session.running
                        && session.handle == hint.handle
                        && session.workspace_id == hint.workspace_id
                        && session.tab_id == hint.tab_id
                });
                if !verified {
                    continue;
                }
                let existing = self
                    .mixed_panes
                    .tabs_in(PaneSlot::Primary)
                    .iter()
                    .chain(self.mixed_panes.tabs_in(PaneSlot::Secondary).iter())
                    .find(|id| {
                        matches!(id, WorkbenchTabIdentity::Host(target)
                            if target.handle == hint.handle
                            && target.workspace_id() == hint.workspace_id
                            && target.tab_id() == hint.tab_id)
                    })
                    .cloned();
                if let Some(id) = existing {
                    self.mixed_tabs.set_pinned(&id, true);
                }
            }
        }
        for id in &saved.pinned_web_previews {
            let identity = WorkbenchTabIdentity::WebPreview(id.clone());
            if self.web_preview_record(id).is_some() && self.mixed_tabs.contains(&identity) {
                self.mixed_tabs.set_pinned(&identity, true);
            }
        }
        // Restore a view-only Git History tab after reconciling real Host/Editor
        // owners. Its saved identity cannot start a PTY or read editor buffers.
        if saved.git_history_tab_open {
            let graph = WorkbenchTabIdentity::GitHistory;
            if saved.git_history_tab_secondary && saved.split_enabled {
                self.mixed_panes.move_to(&graph, PaneSlot::Secondary);
            }
            if saved.git_history_tab_pinned {
                self.mixed_tabs.set_pinned(&graph, true);
            }
            self.git_history_open = true;
            if self.git_history.is_none() {
                self.refresh_git_history(cx);
            }
        }
        self.place_saved_working_diffs(&saved, false, cx);
        self.place_saved_commit_tabs(&saved, false, cx);
        for wanted in [
            saved.primary_active_editor.as_ref(),
            saved.secondary_active_editor.as_ref(),
        ]
        .into_iter()
        .flatten()
        {
            if let Some((id, _)) = keys.iter().find(|(_, key)| key == wanted) {
                if let WorkbenchTabIdentity::Editor { instance, .. } = id {
                    if let Some((_, owner)) = self.editor_for_instance(*instance, cx) {
                        owner.update(cx, |editor, cx| {
                            editor.activate_tab_instance(*instance, cx);
                        });
                    }
                }
                self.mixed_panes.activate(id);
            }
        }
        if !saved.split_enabled {
            self.unsplit_mixed_panes(cx);
        } else {
            // Apply visual order after the actual sibling has been restored.
            self.mixed_panes.set_secondary_first(saved.secondary_first);
            // Restore each pane's active Host (when it is still authenticated)
            // before the saved focused pane. No Host is created or attached.
            for (slot, wanted) in [
                (PaneSlot::Primary, saved.primary_active_host.as_ref()),
                (PaneSlot::Secondary, saved.secondary_active_host.as_ref()),
            ] {
                if let Some(wanted) = wanted {
                    if let Some(identity) = self
                        .mixed_panes
                        .tabs_in(slot)
                        .iter()
                        .find(|id| {
                            matches!(id, WorkbenchTabIdentity::Host(target)
                            if target.handle == wanted.handle
                            && target.workspace_id() == wanted.workspace_id
                            && target.tab_id() == wanted.tab_id
                            && self.terminals.context_target_is_live(target))
                        })
                        .cloned()
                    {
                        self.mixed_panes.activate(&identity);
                    }
                }
            }
            for (slot, wanted) in [
                (PaneSlot::Primary, saved.primary_active_web_preview.as_ref()),
                (PaneSlot::Secondary, saved.secondary_active_web_preview.as_ref()),
            ] {
                if let Some(wanted) = wanted {
                    let identity = WorkbenchTabIdentity::WebPreview(wanted.clone());
                    if self.web_preview_record(wanted).is_some()
                        && self.mixed_panes.tabs_in(slot).contains(&identity)
                    {
                        self.mixed_panes.activate(&identity);
                        self.mixed_tabs.select(&identity);
                    }
                }
            }
            if saved.focused_pane == SavedWorkbenchPane::Primary {
                self.mixed_panes.focus_pane(PaneSlot::Primary);
            } else {
                self.mixed_panes.focus_pane(PaneSlot::Secondary);
            }
        }
        if self.mixed_panes.has_secondary()
            && self.mixed_panes.tabs_in(PaneSlot::Primary).is_empty()
            && matches!(
                self.mixed_panes.active_in(PaneSlot::Secondary),
                Some(WorkbenchTabIdentity::Host(_))
            )
            && saved.owns_restored_primary_preview(self.kept_primary_preview_key())
        {
            self.explorer_preview_active = true;
            self.center_view = CenterView::Editor;
        }
        // Restore the focused Graph only after legacy Host/Editor active-tab
        // restoration, or those later activations can steal its saved pane.
        if saved.git_history_tab_open && saved.git_history_tab_active {
            let graph = WorkbenchTabIdentity::GitHistory;
            self.mixed_panes.activate(&graph);
            self.mixed_tabs.select(&graph);
            self.git_graph_center_open = true;
        }
        self.place_saved_working_diffs(&saved, true, cx);
        self.place_saved_commit_tabs(&saved, true, cx);
        self.save_mixed_pane_layout(cx);
    }
}
