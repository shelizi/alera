//! Files and pictures attached to the terminal Composer by pasting or
//! dropping them, as in Classic.
use super::native_terminal_paste_ui::save_clipboard_image;
use super::*;
use alera_gpui_desktop::terminal_composer_attachments::ComposerAttachment;

impl Workbench {
    fn add_composer_paths(&mut self, target: &TerminalTabContextTarget, paths: &[PathBuf], cx: &mut Context<Self>) {
        let mut next = self.terminal_tool_ticket;
        let Some(draft) = self.composer_drafts.iter_mut().find(|draft| draft.target == *target && draft.pending.is_none())
        else { return };
        for path in paths {
            if !draft.attachments.iter().any(|attachment| attachment.path == *path) {
                next = next.wrapping_add(1);
                draft.attachments.push(ComposerAttachment::new(next, path.clone()));
            }
        }
        self.terminal_tool_ticket = next;
        cx.notify();
    }

    fn remove_composer_attachment(&mut self, target: &TerminalTabContextTarget, id: u64, cx: &mut Context<Self>) {
        if let Some(draft) = self.composer_drafts.iter_mut().find(|draft| draft.target == *target && draft.pending.is_none()) {
            draft.attachments.retain(|attachment| attachment.id != id);
            cx.notify();
        }
    }

    pub(super) fn drop_on_composer(
        &mut self, ticket: u64, paths: &[PathBuf], window: &mut Window, cx: &mut Context<Self>,
    ) {
        let Some(tool) = self.current_terminal_tool(ticket) else { return };
        let (target, input) = (tool.target.clone(), tool.input.clone());
        self.add_composer_paths(&target, paths, cx);
        input.update(cx, |input, cx| input.focus_native_form(window, cx));
    }

    /// Whether the clipboard held something to attach. Copied files come
    /// first, then text, which the input pastes itself, then a picture.
    pub(super) fn paste_into_composer(&mut self, ticket: u64, cx: &mut Context<Self>) -> bool {
        let Some(target) = self.current_terminal_tool(ticket).map(|tool| tool.target.clone()) else { return false };
        let Some(item) = cx.read_from_clipboard() else { return false };
        let has_text = item.text().is_some_and(|text| !text.is_empty());
        let (mut paths, mut image) = (Vec::new(), None);
        for entry in item.into_entries() {
            match entry {
                gpui::ClipboardEntry::ExternalPaths(files) => paths.extend_from_slice(files.paths()),
                gpui::ClipboardEntry::Image(found) => image = Some(found),
                _ => {}
            }
        }
        if !paths.is_empty() {
            self.add_composer_paths(&target, &paths, cx);
            return true;
        }
        let Some(image) = image.filter(|_| !has_text) else { return false };
        cx.spawn(async move |view, cx| {
            let saved = cx.background_spawn(async move { save_clipboard_image(&image) }).await;
            let _ = view.update(cx, |view, cx| {
                let open = view.composer_drafts.iter().any(|draft| draft.target == target && draft.pending.is_none());
                match saved {
                    Ok(path) if open => view.add_composer_paths(&target, &[path], cx),
                    Ok(path) => { let _ = std::fs::remove_file(path); }
                    Err(_) => {
                        view.model.set_error_status(tr(view.settings_menu_locale, "Could not paste clipboard image."));
                        cx.notify();
                    }
                }
            });
        }).detach();
        true
    }

    fn open_composer_attachment(
        &mut self, attachment: &ComposerAttachment, window: &mut Window, cx: &mut Context<Self>,
    ) {
        if !attachment.image {
            // A file of this workspace opens in the editor, any other one in
            // the program the system uses for it.
            if self.open_main_working_editor_path(&attachment.path, cx).is_err() {
                if attachment.path.exists() {
                    cx.open_with_system(&attachment.path);
                } else {
                    self.model.set_error_status(format!(
                        "{}: {}", tr(self.settings_menu_locale, "Could not open attached file"), attachment.path.display(),
                    ));
                }
            }
            cx.notify();
            return;
        }
        let (path, title) = (attachment.path.clone(), self.composer_attachment_name(attachment));
        window.open_dialog(cx, move |dialog, _, _| {
            dialog.title(title.clone()).w(px(900.0)).centered().child(
                div().w_full().h(px(600.0)).flex().items_center().justify_center().child(
                    gpui::img(path.clone()).max_w_full().max_h_full().rounded_md()
                        .object_fit(gpui::ObjectFit::Contain)
                        .with_fallback(|| crate::native_ui_icons::icon(UiIcon::FileMedia, 48.0, MUTED).into_any_element()),
                ),
            )
        });
    }

    fn composer_attachment_name(&self, attachment: &ComposerAttachment) -> String {
        attachment.name().unwrap_or_else(|| {
            tr(self.settings_menu_locale, if attachment.image { "Pasted Image" } else { "Pasted File" })
        })
    }

    pub(super) fn render_composer_attachments(
        &self, target: &TerminalTabContextTarget, cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let draft = self.composer_drafts.iter().find(|draft| draft.target == *target)?;
        if draft.attachments.is_empty() { return None; }
        let (locale, locked) = (self.settings_menu_locale, draft.pending.is_some());
        let mut attachments = draft.attachments.iter().collect::<Vec<_>>();
        attachments.sort_by_key(|attachment| !attachment.image);
        let mut row = div().id("terminal-composer-attachments").px_2().pt_2().flex().gap_1().overflow_x_scroll();
        for attachment in attachments {
            let id = attachment.id;
            let picture = if attachment.image {
                gpui::img(attachment.path.clone()).size(px(32.0)).flex_shrink_0()
                    .object_fit(gpui::ObjectFit::Cover)
                    .with_fallback(|| div().size(px(32.0)).flex().items_center().justify_center()
                        .child(crate::native_ui_icons::icon(UiIcon::FileMedia, 16.0, MUTED)).into_any_element())
                    .into_any_element()
            } else {
                div().size(px(32.0)).flex_shrink_0().flex().items_center().justify_center()
                    .child(crate::native_ui_icons::icon(UiIcon::File, 16.0, MUTED)).into_any_element()
            };
            let open_label = tr(locale, if attachment.image { "View Image" } else { "Open File" });
            let opened = attachment.clone();
            let removed = target.clone();
            row = row.child(
                div().h(px(32.0)).flex_shrink_0().flex().items_center().overflow_hidden().rounded_md().bg(rgb(TOOLBAR))
                    .child(div().id(("terminal-composer-attachment-open", id)).flex().items_center().cursor_pointer()
                        .tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(open_label.clone()).build(window, cx))
                        .on_click(cx.listener(move |view, _, window, cx| view.open_composer_attachment(&opened, window, cx)))
                        .child(picture)
                        .child(div().max_w(px(280.0)).px(px(6.0)).truncate().text_xs().text_color(rgb(MUTED))
                            .child(self.composer_attachment_name(attachment))))
                    .child(tab_close_button(("terminal-composer-attachment-remove", id),
                        tr(locale, if attachment.image { "Remove Image" } else { "Remove File" }))
                        .disabled(locked)
                        .on_click(cx.listener(move |view, _, _, cx| view.remove_composer_attachment(&removed, id, cx))))
                    .child(div().w(px(4.0))),
            );
        }
        Some(row.into_any_element())
    }
}
