use super::*;

impl Workbench {
    /// Returns true when this was a multi-selection gesture, which must not
    /// also open or expand the clicked row. All views share visible ordering.
    pub(super) fn select_explorer_row(
        &mut self,
        path: &Path,
        visible: &[PathBuf],
        ctrl: bool,
        shift: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self
            .explorer_multi_selection
            .click(path, visible, ctrl, shift)
        {
            return false;
        }
        self.explorer_selection = Some(path.to_path_buf());
        window.focus(&self.explorer_keyboard_focus, cx);
        if ctrl || shift {
            self.explorer_context_menu = None;
            self.model.set_status(format!(
                "Selected {} Explorer item(s)",
                self.explorer_multi_selection.len()
            ));
            cx.notify();
            return true;
        }
        false
    }

    /// A user-selected primary Editor/Explorer tab replaces the transient
    /// center Git projection. The read-only Original tab and dirty documents
    /// retain ownership of their data; secondary tabs keep the primary view.
    pub(super) fn release_primary_center_overlays(&mut self, pane: PaneSlot) {
        self.uncover_workspace();
        if pane == PaneSlot::Primary {
            self.git_original_active = false;
            self.center_git_conflict_request = self.center_git_conflict_request.wrapping_add(1);
            self.center_git_conflict = None;
        }
    }

    pub(super) fn prepare_explorer_file_open(&mut self, path: &Path) {
        self.explorer_context_menu = None;
        self.explorer_selection = Some(path.to_path_buf());
    }

    pub(super) fn click_explorer_file(
        &mut self,
        path: &Path,
        permanent: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.prepare_explorer_file_open(path);
        // A Markdown file has its own preview, so it never goes to an
        // external editor on its own.
        if self.open_markdown_file(path, false, window, cx) {
            self.cancel_implicit_code_open();
            return;
        }
        if self.request_explorer_code_open(path, permanent, window, cx) {
            return;
        }
        self.click_explorer_file_internal(path, window, cx);
    }

    /// The explicit Open in Alera action and preview promotion must never
    /// honor the implicit external-editor preference.
    pub(super) fn open_explorer_file_in_alera(
        &mut self,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cancel_implicit_code_open();
        self.prepare_explorer_file_open(path);
        self.click_explorer_file_internal(path, window, cx);
    }

    pub(super) fn is_open_beside_modifier(modifiers: &gpui::Modifiers) -> bool {
        is_open_beside_chord(
            modifiers.control,
            modifiers.platform,
            modifiers.alt,
            modifiers.shift,
            cfg!(target_os = "macos"),
        )
    }

    pub(super) fn open_explorer_file_beside(
        &mut self,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cancel_implicit_code_open();
        self.prepare_explorer_file_open(path);
        if self.open_markdown_file(path, true, window, cx) {
            return;
        }
        if self.open_file_beside(path, window, cx) {
            self.persist_session();
        }
        cx.notify();
    }

    pub(super) fn click_explorer_file_internal(
        &mut self,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.open_markdown_file(path, false, window, cx) {
            return;
        }
        // Classic's ordinary file activation is editable. Keep existing dirty
        // buffers and pane ownership; never create a read-only duplicate.
        if self.focus_detached_editor_path(path, None, cx).is_some() {
            self.explorer_preview_active = false;
            return;
        }
        if let Some((pane, instance)) = self.editor_instance_for_path(path, cx) {
            if !self.focus_editor_instance(pane, instance, cx) {
                return;
            }
            self.preview_editors.remove(&instance);
            self.release_primary_center_overlays(pane);
            self.explorer_preview_active = false;
            if let Some(editor) = self.focused_editor() {
                window.focus(&editor.read(cx).focus_handle(cx), cx);
            }
            cx.notify();
            return;
        }
        if self.model.open_path(path) {
            self.explorer_preview_active = false;
            self.open_editor(cx);
            if let Some(editor) = self.focused_editor() {
                window.focus(&editor.read(cx).focus_handle(cx), cx);
            }
            self.persist_session();
        } else if let Some(reason) = self.model.external_open_reason(path) {
            #[cfg(windows)]
            if self.try_open_native_document_preview(path, window, cx) {
                return;
            }
            self.offer_default_application(path.to_path_buf(), reason, window, cx);
        }
        cx.notify();
    }

    /// The unsupported-file action captures an exact workspace file; no
    /// automatic external process launch and no unsupported editor tab.
    pub(super) fn offer_default_application(
        &mut self,
        path: PathBuf,
        reason: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let owner = cx.entity().downgrade();
        let generation = self.workspace_generation;
        let locale = self.settings_menu_locale;
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let owner = owner.clone();
            let path = path.clone();
            dialog
                .title(tr(locale, "Open with Default Application"))
                .width(px(440.))
                .description(
                    div()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .child(name.clone()),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(MUTED))
                                .child(tr_message(locale, &reason)),
                        ),
                )
                .footer(crate::native_delete_question::question_footer(
                    locale,
                    tr(locale, "Open with Default Application"),
                    false,
                    std::rc::Rc::new(move |_: &mut Window, cx: &mut gpui::App| {
                    let _ = owner.update(cx, |view, cx| {
                        if view.workspace_generation == generation {
                            view.open_default_workspace_file(&path, cx);
                        }
                    });
                    }),
                ))
                .on_ok(|_, _, _| false)
        });
    }

    pub(super) fn open_default_workspace_file(&mut self, path: &Path, cx: &mut Context<Self>) {
        let root = alera_gpui_desktop::dropped_files::document_root(self.model.root(), path);
        let Some(relative) = path.strip_prefix(&root).ok().map(Path::to_path_buf) else {
            self.model
                .set_status("Select an existing file to open externally");
            cx.notify();
            return;
        };
        let generation = self.workspace_generation;
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_spawn(async move {
                    alera_gpui_desktop::git_external_open::launch_default_application_file(
                        &root, &relative,
                    )
                })
                .await;
            view.update(cx, |view, cx| {
                if view.workspace_generation == generation {
                    view.model.set_status(match result {
                        Ok(()) => "Opened file with system default application".into(),
                        Err(error) => format!("Default application refused: {error}"),
                    });
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }
}
