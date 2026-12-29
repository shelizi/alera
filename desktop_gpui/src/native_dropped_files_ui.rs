//! Files of the computer dropped on the tabs or the editor open as tabs.
//! Terminals and chats keep their own drops.
use super::*;
use alera_gpui_desktop::dropped_files::{
    document_root, plan_dropped_files, shown_name, DroppedFilesPlan, MAX_DROPPED_FILES,
};
use gpui::ExternalPaths;

impl Workbench {
    /// Tabs and content of `pane` that open dropped files.
    pub(super) fn takes_dropped_files<E: InteractiveElement>(element: E, pane: PaneSlot, cx: &mut Context<Self>) -> E {
        element.on_drop(cx.listener(move |view, paths: &ExternalPaths, window, cx| {
            cx.stop_propagation();
            view.open_dropped_files(paths.paths().to_vec(), pane, window, cx);
        }))
    }

    pub(super) fn strip_takes_dropped_files<E: InteractiveElement>(element: E, pane: PaneSlot, cx: &mut Context<Self>) -> E {
        Self::takes_dropped_files(element, pane, cx)
            .drag_over::<ExternalPaths>(|style, _, _, _| style.bg(rgb(ELEVATED)))
    }

    /// The content also says where the files will land.
    pub(super) fn content_takes_dropped_files(
        element: gpui::Stateful<gpui::Div>, pane: PaneSlot, locale: UiLocale, cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        Self::takes_dropped_files(element, pane, cx).child(gpui::deferred(
            div()
                .absolute().top_0().left_0().size_full()
                .flex().items_center().justify_center()
                .border_1().border_color(rgb(BORDER_ACTIVE))
                .invisible()
                .drag_over::<ExternalPaths>(|style, _, _, _| style.visible())
                .child(div().px_3().py_1().rounded_md().bg(rgb(ELEVATED)).text_sm().text_color(rgb(TEXT))
                    .child(tr(locale, "Drop to open the files"))),
        ))
    }

    pub(super) fn open_dropped_files(
        &mut self, paths: Vec<PathBuf>, pane: PaneSlot, window: &mut Window, cx: &mut Context<Self>,
    ) {
        let generation = self.workspace_generation;
        cx.spawn_in(window, async move |view, cx| {
            // A drive of the network may answer slowly.
            let plan = cx.background_spawn(async move { plan_dropped_files(&paths) }).await;
            let _ = view.update_in(cx, |view, window, cx| {
                if view.workspace_generation == generation {
                    view.open_dropped_plan(plan, pane, window, cx);
                }
            });
        }).detach();
    }

    fn open_dropped_plan(
        &mut self, plan: DroppedFilesPlan, pane: PaneSlot, window: &mut Window, cx: &mut Context<Self>,
    ) {
        if plan.files.is_empty() && plan.folders == 0 && plan.missing.is_empty() {
            return;
        }
        if !plan.files.is_empty() && !self.allow_terminal_handoff(cx) {
            return;
        }
        // The second pane may be gone since the drop.
        let pane = if self.mixed_panes.has_secondary() { pane } else { PaneSlot::Primary };
        let single = plan.files.len() == 1;
        let mut failed = Vec::new();
        for path in &plan.files {
            if !self.open_dropped_file(path, pane, single, window, cx) {
                failed.push(shown_name(path));
            }
        }
        self.report_dropped_files(&plan, &failed);
        self.persist_session();
        cx.notify();
    }

    /// `single` may ask what to do with a file no tab can show.
    fn open_dropped_file(
        &mut self, path: &Path, pane: PaneSlot, single: bool, window: &mut Window, cx: &mut Context<Self>,
    ) -> bool {
        self.mixed_panes.focus_pane(pane);
        if path.starts_with(self.model.root()) && self.open_markdown_file(path, false, window, cx) {
            return true;
        }
        if let Some(reason) = alera_gpui_desktop::model::system_application_reason(path) {
            #[cfg(windows)]
            if (single || alera_native_preview::probe(&document_root(self.model.root(), path), path).is_ok())
                && self.try_open_native_document_preview(path, window, cx)
            {
                return true;
            }
            if single {
                self.offer_default_application(path.to_path_buf(), reason, window, cx);
            }
            return single;
        }
        if let Some(focused) = self.focus_detached_editor_path(path, None, cx) {
            return focused;
        }
        if self.editor_instance_for_path(path, cx).is_none() {
            let root = document_root(self.model.root(), path);
            let opened = match self.editor_for_pane(pane) {
                Some(owner) => owner.update(cx, |editor, cx| editor.open_from_folder(&root, path, cx)).map(drop),
                None => {
                    let mut tabs = EditorTabs::new(self.draft_store());
                    tabs.open_file_at_start(&root, path).map(|_| match pane {
                        PaneSlot::Primary => self.install_editor(tabs, cx),
                        PaneSlot::Secondary => self.install_secondary_editor(tabs, cx),
                    })
                }
            };
            if opened.is_err() {
                return false;
            }
            self.model.release_path(path);
            self.center_view = CenterView::Editor;
            self.sync_mixed_tabs(cx);
        }
        let Some((pane, instance)) = self.editor_instance_for_path(path, cx) else { return false };
        if !self.focus_editor_instance(pane, instance, cx) {
            return false;
        }
        self.preview_editors.remove(&instance);
        self.release_primary_center_overlays(pane);
        self.git_graph_center_open = false;
        self.explorer_preview_active = false;
        if let Some(editor) = self.editor_for_pane(pane) {
            window.focus(&editor.read(cx).focus_handle(cx), cx);
        }
        self.sync_mixed_tabs(cx);
        self.save_mixed_pane_layout(cx);
        true
    }

    fn report_dropped_files(&mut self, plan: &DroppedFilesPlan, failed: &[String]) {
        const SHOWN: usize = 4;
        let locale = self.settings_menu_locale;
        let named = |source, names: &[String]| {
            names.iter().map(|name| tr(locale, source).replace("{name}", name)).collect::<Vec<_>>()
        };
        let mut notes = named("{name} was not found.", &plan.missing);
        notes.extend(named("{name} could not be opened.", failed));
        if plan.folders > 0 {
            notes.push(tr(locale, "Folders cannot be opened as tabs. Drop them on the Explorer to copy them into the project."));
        }
        if plan.over_limit > 0 {
            notes.push(tr(locale, "At most {count} files open at once. The rest were not opened.")
                .replace("{count}", &MAX_DROPPED_FILES.to_string()));
        }
        if notes.is_empty() {
            return;
        }
        let more = notes.len() > SHOWN;
        notes.truncate(SHOWN);
        if more {
            notes.push("...".into());
        }
        let text = notes.join("\n");
        if failed.is_empty() && plan.missing.is_empty() {
            self.model.set_info_status(text);
        } else {
            self.model.set_error_status(text);
        }
    }

    /// The file of an editor tab that lies outside this project.
    pub(super) fn outside_editor_file(&self, id: &WorkbenchTabIdentity, cx: &App) -> Option<PathBuf> {
        let WorkbenchTabIdentity::Editor { editor_epoch, instance } = id else { return None };
        if *editor_epoch != self.editor_epoch {
            return None;
        }
        let owner = self.all_editor_owners().find(|owner| owner.read(cx).contains_tab_instance(*instance))?;
        let path = owner.read(cx).file_path_for_instance(*instance)?.to_path_buf();
        (!path.starts_with(self.model.root())).then_some(path)
    }
}
