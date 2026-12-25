//! Classic's editor file bar: path, encoding, outline, diff, save, discard and
//! preview, plus the editor's right-click menu.
use super::*;
use alera_gpui_desktop::editor_text_encoding::TextEncoding;
use alera_gpui_desktop::markdown_preview::is_previewable;
use alera_gpui_desktop::native_i18n::{tr, UiLocale};
use gpui::{AnyWindowHandle, EventEmitter};
use gpui_kit::component::{button::{ButtonVariant, ButtonVariants as _}, menu::DropdownMenu as _, native_menu::NativeMenu, WindowExt as _};

/// Beyond these sizes wrapping, folding and guides cost more than they help.
const RICH_EDITOR_MAX_LINES: usize = 5_000;
const RICH_EDITOR_MAX_BYTES: usize = 512 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorFileAction {
    ViewDiff,
    OpenPreview,
    CompareLatestRevision,
    CompareWithBranch,
    Close,
}

/// Work that needs the Workbench. The window is the one that was clicked.
#[derive(Clone, Copy)]
pub struct EditorFileRequest {
    pub action: EditorFileAction,
    pub instance: u64,
    pub window: AnyWindowHandle,
}

impl EventEmitter<EditorFileRequest> for NativeEditor {}

actions!(alera_editor_menu, [CompareFileWithLatest, CompareFileWithBranch, OpenEditorTextActions]);

pub(super) fn rich_editing(text: &str) -> bool {
    text.len() < RICH_EDITOR_MAX_BYTES
        && text.bytes().filter(|byte| *byte == b'\n').count() + 1 < RICH_EDITOR_MAX_LINES
}

impl NativeEditor {
    pub fn set_locale(&mut self, locale: UiLocale, cx: &mut Context<Self>) {
        if self.locale != locale {
            self.locale = locale;
            self.localize_find(cx);
            cx.notify();
        }
    }

    pub(super) fn request_file_action(&self, action: EditorFileAction, window: &Window, cx: &mut Context<Self>) {
        if let Some(instance) = self.active_tab_instance() {
            cx.emit(EditorFileRequest { action, instance, window: window.window_handle() });
        }
    }

    /// Unsaved text needs the Workbench's confirmation; other tabs just close.
    pub(super) fn request_close_at(&mut self, index: usize, window: &Window, cx: &mut Context<Self>) {
        let dirty = self.tabs.tab_labels().get(index).is_some_and(|label| label.dirty);
        match self.tabs.tab_instance_at(index).filter(|_| dirty) {
            Some(instance) => cx.emit(EditorFileRequest {
                action: EditorFileAction::Close, instance, window: window.window_handle(),
            }),
            None => self.close_editor_tab(index, false, cx),
        }
    }

    pub(super) fn compare_with_latest_action(&mut self, _: &CompareFileWithLatest, window: &mut Window, cx: &mut Context<Self>) {
        self.request_file_action(EditorFileAction::CompareLatestRevision, window, cx);
    }

    pub(super) fn compare_with_branch_action(&mut self, _: &CompareFileWithBranch, window: &mut Window, cx: &mut Context<Self>) {
        self.request_file_action(EditorFileAction::CompareWithBranch, window, cx);
    }

    pub(super) fn open_text_actions_action(&mut self, _: &OpenEditorTextActions, window: &mut Window, cx: &mut Context<Self>) {
        self.open_text_actions(window, cx);
    }

    /// The order of Classic's editor menu, followed by the clipboard items.
    pub(super) fn editor_context_menu(&self, cx: &App) -> impl Fn(NativeMenu, &mut Window, &mut App) -> NativeMenu + 'static {
        use gpui_kit::component::input::{Copy, Cut, Paste, SelectAll};
        let locale = self.locale;
        let file = self.doc().path().is_some() && !self.single_window_tab;
        let selected = self.text_actions_available(cx);
        move |menu, _, _| {
            let menu = if file {
                menu.menu(tr(locale, "Go to Definition"), Box::new(crate::GoToDefinition))
                    .menu(tr(locale, "Go to Implementation"), Box::new(crate::GoToImplementation))
                    .menu(tr(locale, "Find References"), Box::new(crate::FindTextReferences))
                    .separator()
                    .menu(tr(locale, "Compare With Latest Git Revision"), Box::new(CompareFileWithLatest))
                    .menu(tr(locale, "Compare With Branch..."), Box::new(CompareFileWithBranch))
                    .separator()
            } else {
                menu
            };
            menu.menu_with_disabled(tr(locale, "Text Actions"), !selected, Box::new(OpenEditorTextActions))
                .separator()
                .menu(tr(locale, "Cut"), Box::new(Cut))
                .menu(tr(locale, "Copy"), Box::new(Copy))
                .menu(tr(locale, "Paste"), Box::new(Paste))
                .menu(tr(locale, "Select All"), Box::new(SelectAll))
        }
    }

    fn save_from_bar(&mut self, cx: &mut Context<Self>) {
        if self.doc().path().is_some() {
            self.save(cx);
        } else {
            self.prompt_save_as(cx);
        }
    }

    fn discard_from_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.doc().path().is_none() {
            // An untitled buffer has no disk copy to return to.
            self.request_file_action(EditorFileAction::Close, window, cx);
            return;
        }
        self.confirm_reload(
            "Discard Changes?", "Unsaved changes will be discarded before reloading from disk.",
            "Discard", None, window, cx,
        );
    }

    fn choose_encoding(&mut self, encoding: Option<TextEncoding>, window: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.is_empty() || self.doc().path().is_none() || self.doc().requested_encoding() == encoding {
            return;
        }
        if self.doc().is_dirty() {
            self.confirm_reload(
                "Reopen File With Encoding?", "Unsaved changes will be discarded before reopening the file.",
                "Reopen", Some(encoding), window, cx,
            );
        } else {
            self.reload_active(None, Some(encoding), cx);
        }
    }

    fn reload_active(&mut self, confirmed: Option<&str>, encoding: Option<Option<TextEncoding>>, cx: &mut Context<Self>) {
        let (Some(instance), Some(path)) = (self.active_tab_instance(), self.doc().path().map(Path::to_path_buf)) else {
            return;
        };
        if let Err(error) = self.reload_file_instance(instance, &path, confirmed, encoding, cx) {
            self.status = format!("{}: {error}", tr(self.locale, "File could not be reloaded"));
            cx.notify();
        }
    }

    /// `encoding` is None to keep the current one.
    fn confirm_reload(
        &mut self, title: &'static str, message: &'static str, ok: &'static str,
        encoding: Option<Option<TextEncoding>>, window: &mut Window, cx: &mut Context<Self>,
    ) {
        if self.kit_has_pending_input(cx) {
            return;
        }
        let Some(instance) = self.active_tab_instance() else { return };
        let content = self.doc().content().to_owned();
        let owner = cx.entity().downgrade();
        let locale = self.locale;
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let (owner, content) = (owner.clone(), content.clone());
            dialog
                .title(tr(locale, title))
                .width(px(420.))
                .confirm()
                .ok_text(tr(locale, ok))
                .ok_variant(ButtonVariant::Danger)
                .cancel_text(tr(locale, "Cancel"))
                .description(div().text_sm().child(tr(locale, message)))
                .on_ok(move |_, _, cx| {
                    let _ = owner.update(cx, |editor, cx| {
                        if editor.active_tab_instance() == Some(instance) {
                            editor.reload_active(Some(&content), encoding, cx);
                        }
                    });
                    true
                })
        });
    }

    fn encoding_label(&self) -> String {
        let label = self.doc().encoding().label();
        match self.doc().requested_encoding() {
            Some(_) => label.to_owned(),
            None => format!("{} ({label})", tr(self.locale, "Auto")),
        }
    }

    /// `detail` is the full status line, `attention` the part that must show.
    pub(super) fn render_file_bar(
        &mut self, detail: String, attention: Option<String>, outline_open: bool, cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.locale;
        let doc = self.doc();
        let dirty = doc.is_dirty();
        let file = doc.path().map(Path::to_path_buf);
        let shown = file.as_deref().map_or_else(
            || tr(locale, "Untitled"),
            |path| path.strip_prefix(doc.root()).unwrap_or(path).to_string_lossy().replace('\\', "/"),
        );
        let requested = doc.requested_encoding();
        let owner = cx.entity().downgrade();
        let linked = !self.single_window_tab;
        let previewable = linked && file.as_deref().is_some_and(is_previewable);
        let can_save = dirty || file.is_none();
        let text_actions = self.text_actions_available(cx);
        let drafts = self.tabs.has_draft_store();
        let tooltip = if drafts { format!("{detail}\n{RECOVERY_PLAINTEXT_NOTICE}") } else { detail };
        div()
            .id("editor-file-bar")
            .h(px(alera_gpui_desktop::visual_tokens::SECTION_HEADER_HEIGHT))
            .flex_shrink_0()
            .px_2()
            .flex()
            .items_center()
            .gap_0p5()
            .child(crate::native_ui_icons::explorer_file_icon_element(&shown, false, false, 16., MUTED_TEXT).flex_shrink_0())
            .child(
                div()
                    .id("editor-compact-status")
                    .flex_1()
                    .min_w_0()
                    .px_1p5()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .truncate()
                    .text_xs()
                    .font_family("JetBrains Mono")
                    .text_color(rgb(if dirty { EDITOR_TEXT } else { MUTED_TEXT }))
                    .tooltip(move |window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(tooltip.clone()).build(window, cx)
                    })
                    .child(match attention {
                        Some(message) => format!("{shown} · {message}"),
                        None => shown,
                    }),
            )
            .when(file.is_some(), |bar| {
                bar.child(
                    gpui_kit::component::button::Button::new("editor-file-encoding")
                        .ghost()
                        .compact()
                        .h(px(26.))
                        .tooltip(tr(locale, "File Encoding"))
                        .child(div().text_xs().font_family("JetBrains Mono").text_color(rgb(MUTED_TEXT)).child(self.encoding_label()))
                        .dropdown_menu(move |menu, _, _| {
                            let entry = |label: String, value: Option<TextEncoding>| {
                                let owner = owner.clone();
                                PopupMenuItem::new(label).checked(requested == value).on_click(move |_, window, cx| {
                                    let _ = owner.update(cx, |editor, cx| editor.choose_encoding(value, window, cx));
                                })
                            };
                            TextEncoding::ALL.into_iter().fold(
                                menu.item(entry(tr(locale, "Auto"), None)).separator(),
                                |menu, encoding| menu.item(entry(encoding.label().into(), Some(encoding))),
                            )
                        }),
                )
            })
            .child(
                icon_button("editor-show-find", UiIcon::Search, tr(locale, "Find in File"), self.find.visible)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.show_find(&ShowFind, window, cx);
                    })),
            )
            .when(text_actions, |bar| bar.child(
                icon_button("editor-text-actions-open", UiIcon::Sparkles, tr(locale, "Text Actions"), false)
                    .on_click(cx.listener(|this, _, window, cx| this.open_text_actions(window, cx))),
            ))
            .child(
                icon_button("editor-toggle-outline", UiIcon::Outline,
                    tr(locale, if outline_open { "Hide Outline" } else { "Show Outline" }), outline_open)
                    .on_click(cx.listener(|this, _, window, cx| this.toggle_outline(&ToggleOutline, window, cx))),
            )
            .when(linked && file.is_some(), |bar| bar.child(
                icon_button("editor-view-diff", UiIcon::GitCompare, tr(locale, "View Diff"), false)
                    .on_click(cx.listener(|this, _, window, cx| this.request_file_action(EditorFileAction::ViewDiff, window, cx))),
            ))
            .child(
                icon_button("editor-save-file", UiIcon::Save, tr(locale, "Save File"), false)
                    .disabled(!can_save)
                    .on_click(cx.listener(|this, _, _, cx| this.save_from_bar(cx))),
            )
            .child(
                icon_button("editor-discard-changes", UiIcon::GitDiscard, tr(locale, "Discard Changes"), false)
                    .disabled(!dirty || (file.is_none() && !linked))
                    .on_click(cx.listener(|this, _, window, cx| this.discard_from_bar(window, cx))),
            )
            .when(previewable, |bar| bar.child(
                icon_button("editor-open-preview", UiIcon::Visible, tr(locale, "Open Preview"), false)
                    .on_click(cx.listener(|this, _, window, cx| this.request_file_action(EditorFileAction::OpenPreview, window, cx))),
            ))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn large_files_skip_wrapping_and_folding() {
        assert!(rich_editing("one\ntwo\n"));
        assert!(!rich_editing(&"\n".repeat(RICH_EDITOR_MAX_LINES)));
        assert!(!rich_editing(&"a".repeat(RICH_EDITOR_MAX_BYTES)));
    }
}
