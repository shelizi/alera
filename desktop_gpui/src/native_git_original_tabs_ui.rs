use super::*;

impl Workbench {
    pub(super) fn open_git_original_tab(
        &mut self,
        relative: PathBuf,
        area: GitChangeArea,
        cx: &mut Context<Self>,
    ) {
        self.git_original_request = self.git_original_request.wrapping_add(1);
        let request = self.git_original_request;
        let generation = self.workspace_generation;
        let root = self.git_root().to_path_buf();
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_spawn(async move {
                    alera_gpui_desktop::git_inspect::read_git_original_snapshot(
                        &root, &relative, area,
                    )
                })
                .await;
            view.update(cx, |view, cx| {
                if view.workspace_generation != generation || view.git_original_request != request {
                    return;
                }
                match result.and_then(|mut snapshot| {
                    snapshot.relative = view.git_workspace_path(&snapshot.relative);
                    view.git_original_tabs.open(snapshot)
                }) {
                    Ok(_) => {
                        // Read-only Git versions do not enter NativeEditor at
                        // all and cannot become Save/Save As, draft or PTY tabs.
                        view.center_git_conflict_request =
                            view.center_git_conflict_request.wrapping_add(1);
                        view.center_git_conflict = None;
                        view.active_git_compare_tab = None;
                        view.active_branch_range_tab = None;
                        view.active_working_diff = None;
                        view.markdown_previews.active = None;
                        view.uncover_workspace();
                        view.git_original_active = true;
                        view.explorer_preview_active = false;
                        view.center_view = CenterView::Editor;
                        view.model.set_status(
                            "Opened immutable Git original; editing and saving are disabled",
                        );
                    }
                    Err(error) => view
                        .model
                        .set_status(format!("Cannot open Git original: {error}")),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn copy_git_original_to_scratch(&mut self, cx: &mut Context<Self>) {
        let Some(original) = self.git_original_tabs.active().cloned() else {
            self.model
                .set_status("Select a Git original read-only tab first");
            cx.notify();
            return;
        };
        if !self.git_original_active {
            self.model
                .set_status("Focus the Git original tab before copying to scratch");
            cx.notify();
            return;
        }
        let text = original.snapshot.content;
        let root = self.model.root().to_path_buf();
        let result = if let Some(owner) = self.focused_editor() {
            owner
                .update(cx, |editor, cx| {
                    editor.open_scratch_with_text(&root, &text, cx)
                })
                .map(|_| ())
        } else {
            let mut tabs = EditorTabs::new(self.draft_store());
            tabs.open_scratch(&root)
                .and_then(|_| {
                    tabs.document_mut()
                        .ok_or_else(|| std::io::Error::other("New scratch document unavailable"))?
                        .replace(None, &text)
                })
                .map(|_| {
                    self.install_editor(tabs, cx);
                })
        };
        match result {
            Ok(()) => {
                self.git_original_active = false;
                self.explorer_preview_active = false;
                self.center_view = CenterView::Editor;
                self.model.set_status(
                    "Git original copied to editable scratch; Save As to create a worktree file",
                );
            }
            Err(error) => self
                .model
                .set_status(format!("Cannot copy Git revision into scratch: {error}")),
        }
        cx.notify();
    }

    pub(super) fn focus_git_original_tab(&mut self, instance: u64, cx: &mut Context<Self>) {
        if self.git_original_tabs.activate(instance) {
            self.mixed_panes.focus_pane(PaneSlot::Primary);
            self.clear_dashboard_popup_state();
            self.global_agent_maximized = false;
            self.uncover_workspace();
            self.global_agent_history_open = false;
            self.git_original_active = true;
            self.explorer_preview_active = false;
            self.center_view = CenterView::Editor;
            cx.notify();
        }
    }

    pub(super) fn close_git_original_tab(&mut self, instance: u64, cx: &mut Context<Self>) {
        if self.git_original_tabs.close(instance) {
            if self.git_original_tabs.active().is_none() {
                self.git_original_active = false;
            }
            cx.notify();
        }
    }
}
