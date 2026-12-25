//! In-document Find/Replace. Keep the ordinary Find bar compact, and
//! compile advanced patterns only when the active text/query/options change.
use alera_gpui_desktop::native_i18n::tr;
use super::*;
use crate::quick_open_ui::QuickOpenInput;
use alera_gpui_desktop::{editor_search::EditorFindPattern, project_search::ContentSearchOptions};
use gpui_kit::component::{button::Button, Sizable as _};

actions!(
    alera_gpui_editor_find,
    [
        ShowFind,
        ShowReplace,
        FindNext,
        FindPrevious,
        HideFind,
        FocusFindInput
    ]
);

pub(super) fn bind_find_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("ctrl-f", ShowFind, Some("AleraGpuiEditorSurface")),
        KeyBinding::new("cmd-f", ShowFind, Some("AleraGpuiEditorSurface")),
        KeyBinding::new("ctrl-h", ShowReplace, Some("AleraGpuiEditorSurface")),
        KeyBinding::new("cmd-alt-f", ShowReplace, Some("AleraGpuiEditorSurface")),
        KeyBinding::new("f3", FindNext, Some("AleraGpuiEditorSurface")),
        KeyBinding::new("shift-f3", FindPrevious, Some("AleraGpuiEditorSurface")),
        // Kit's Input keymap is more specific than the outer editor surface.
        KeyBinding::new("ctrl-f", ShowFind, Some("AleraKitEditor > Input")),
        KeyBinding::new("cmd-f", ShowFind, Some("AleraKitEditor > Input")),
        KeyBinding::new("ctrl-h", ShowReplace, Some("AleraKitEditor > Input")),
        KeyBinding::new("cmd-alt-f", ShowReplace, Some("AleraKitEditor > Input")),
        KeyBinding::new("f3", FindNext, Some("AleraKitEditor > Input")),
        KeyBinding::new("shift-f3", FindPrevious, Some("AleraKitEditor > Input")),
        KeyBinding::new("ctrl-f", ShowFind, Some("AleraGpuiEditorFind > Input")),
        KeyBinding::new("cmd-f", ShowFind, Some("AleraGpuiEditorFind > Input")),
        KeyBinding::new("ctrl-h", ShowReplace, Some("AleraGpuiEditorFind > Input")),
        KeyBinding::new(
            "cmd-alt-f",
            ShowReplace,
            Some("AleraGpuiEditorFind > Input"),
        ),
        KeyBinding::new("f3", FindNext, Some("AleraGpuiEditorFind > Input")),
        KeyBinding::new(
            "shift-f3",
            FindPrevious,
            Some("AleraGpuiEditorFind > Input"),
        ),
        KeyBinding::new("enter", FindNext, Some("AleraGpuiEditorFind > Input")),
        KeyBinding::new(
            "shift-enter",
            FindPrevious,
            Some("AleraGpuiEditorFind > Input"),
        ),
        KeyBinding::new("escape", HideFind, Some("AleraGpuiEditorFind > Input")),
        KeyBinding::new("enter", FindNext, Some("AleraGpuiEditorFind")),
        KeyBinding::new("shift-enter", FindPrevious, Some("AleraGpuiEditorFind")),
        KeyBinding::new("escape", HideFind, Some("AleraGpuiEditorFind")),
        KeyBinding::new("tab", FocusFindInput, Some("AleraGpuiEditorFind")),
        KeyBinding::new("shift-tab", FocusFindInput, Some("AleraGpuiEditorFind")),
    ]);
}

struct FindSnapshot {
    instance: u64,
    query: String,
    options: ContentSearchOptions,
    text: String,
    pattern: Result<Arc<EditorFindPattern>, String>,
    matches: Vec<Range<usize>>,
}

pub(super) struct EditorFindUi {
    query: Entity<QuickOpenInput>,
    replacement: Entity<QuickOpenInput>,
    pub(super) visible: bool,
    replace_visible: bool,
    options: ContentSearchOptions,
    snapshot: Option<FindSnapshot>,
}

impl EditorFindUi {
    pub(super) fn new(cx: &mut Context<NativeEditor>) -> Self {
        let query = cx.new(|cx| QuickOpenInput::with_placeholder("Find in File", cx));
        let replacement = cx.new(|cx| QuickOpenInput::with_placeholder("Replace with", cx));
        for input in [&query, &replacement] {
            cx.observe(input, |_, _, cx| cx.notify()).detach();
        }
        Self {
            query,
            replacement,
            visible: false,
            replace_visible: false,
            options: ContentSearchOptions::classic(),
            snapshot: None,
        }
    }

    fn refresh(&mut self, instance: u64, text: &str, cx: &App) -> &FindSnapshot {
        let query = self.query.read(cx).query();
        if self.snapshot.as_ref().is_none_or(|snapshot| {
            snapshot.instance != instance
                || snapshot.query != query
                || snapshot.options != self.options
                || snapshot.text != text
        }) {
            let pattern = EditorFindPattern::new(query, self.options)
                .map(Arc::new)
                .map_err(|error| error.to_string());
            let matches = pattern
                .as_ref()
                .map(|pattern| pattern.matches_text(text))
                .unwrap_or_default();
            self.snapshot = Some(FindSnapshot {
                instance,
                query: query.to_owned(),
                options: self.options,
                text: text.to_owned(),
                pattern,
                matches,
            });
        }
        self.snapshot.as_ref().expect("find snapshot initialized")
    }

    fn composing(&self, window: &mut Window, cx: &mut App) -> bool {
        !self
            .query
            .update(cx, |input, cx| input.form_action_ready(window, cx))
            || (self.replace_visible
                && !self
                    .replacement
                    .update(cx, |input, cx| input.form_action_ready(window, cx)))
    }
}

impl NativeEditor {
    fn find_ready(&self, window: &mut Window, cx: &mut App) -> bool {
        self.find.visible
            && self
                .tabs
                .document()
                .is_some_and(|doc| doc.marked().is_none())
            && !self.kit_has_pending_input(cx)
            && !self.find.composing(window, cx)
    }

    pub(super) fn show_find(&mut self, _: &ShowFind, window: &mut Window, cx: &mut Context<Self>) {
        self.open_find(false, window, cx);
    }

    pub(super) fn show_replace(
        &mut self,
        _: &ShowReplace,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_find(true, window, cx);
    }

    fn open_find(&mut self, replace: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.kit_has_pending_input(cx)
            || self
                .tabs
                .document()
                .is_none_or(|doc| doc.marked().is_some())
            || (self.find.visible && !self.find_ready(window, cx))
        {
            return;
        }
        self.stop_drag();
        self.find.visible = true;
        self.find.replace_visible = replace;
        self.find
            .query
            .update(cx, |input, cx| input.focus_native_form(window, cx));
        cx.notify();
    }

    pub(super) fn hide_find(&mut self, _: &HideFind, window: &mut Window, cx: &mut Context<Self>) {
        if !self.find_ready(window, cx) {
            return;
        }
        self.reset_find();
        window.focus(&self.focus_handle(cx), cx);
        cx.notify();
    }

    pub(super) fn reset_find(&mut self) {
        self.find.visible = false;
        self.find.replace_visible = false;
        self.find.snapshot = None;
    }

    fn toggle_replace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.find_ready(window, cx) {
            return;
        }
        self.find.replace_visible = !self.find.replace_visible;
        if !self.find.replace_visible {
            self.find
                .query
                .update(cx, |input, cx| input.focus_native_form(window, cx));
        }
        cx.notify();
    }

    pub(super) fn focus_find_input(
        &mut self,
        _: &FocusFindInput,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.find_ready(window, cx) {
            return;
        }
        let query = self.find.query.focus_handle(cx);
        if query.is_focused(window) {
            if self.find.replace_visible {
                self.find
                    .replacement
                    .update(cx, |input, cx| input.focus_native_form(window, cx));
            } else {
                window.focus(&self.focus_handle(cx), cx);
            }
        } else {
            self.find
                .query
                .update(cx, |input, cx| input.focus_native_form(window, cx));
        }
    }

    pub(super) fn find_next(&mut self, _: &FindNext, window: &mut Window, cx: &mut Context<Self>) {
        self.navigate_match(false, window, cx);
    }

    pub(super) fn find_previous(
        &mut self,
        _: &FindPrevious,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.navigate_match(true, window, cx);
    }

    fn navigate_match(&mut self, previous: bool, window: &mut Window, cx: &mut Context<Self>) {
        // Classic only handles F3 when the search bar is active.
        if !self.find_ready(window, cx) {
            return;
        }
        let Some(instance) = self.active_tab_instance() else {
            return;
        };
        let Some(doc) = self.tabs.document() else {
            return;
        };
        let selection = doc.selection();
        let snapshot = self.find.refresh(instance, doc.content(), cx);
        let found = if previous {
            snapshot
                .matches
                .iter()
                .rev()
                .find(|range| range.end <= selection.start)
                .or_else(|| snapshot.matches.last())
        } else {
            snapshot
                .matches
                .iter()
                .find(|range| range.start >= selection.end)
                .or_else(|| snapshot.matches.first())
        }
        .cloned();
        if let Err(error) = &snapshot.pattern {
            self.status = format!("Find rejected: {error}");
            cx.notify();
            return;
        }
        let Some(range) = found else {
            self.status = "No matching text".into();
            cx.notify();
            return;
        };
        if self.doc_mut().set_selection(range).is_err() {
            return;
        }
        self.status = "Selected search match".into();
        self.sync_kit_after_document_action(window, cx);
        self.navigated(cx);
    }

    fn replace_match(&mut self, all: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.find.replace_visible || !self.find_ready(window, cx) {
            return;
        }
        let Some(instance) = self.active_tab_instance() else {
            return;
        };
        let Some(doc) = self.tabs.document() else {
            return;
        };
        let search = match self
            .find
            .refresh(instance, doc.content(), cx)
            .pattern
            .clone()
        {
            Ok(search) => search,
            Err(error) => {
                self.status = format!("Find rejected: {error}");
                cx.notify();
                return;
            }
        };
        let replacement = self.find.replacement.read(cx).query().to_owned();
        let result = replace_document(self.tabs.document_mut(), &search, &replacement, all, false);
        match result {
            Ok(0) => {
                self.status = "No selected matching text to replace".into();
                cx.notify();
            }
            Ok(count) => {
                self.status = format!("Replaced {count} match(es)");
                self.line_geometry.clear();
                self.sync_kit_after_document_action(window, cx);
                self.edit_result(Ok(()), cx);
            }
            Err(error) => self.edit_result(Err(error), cx),
        }
    }

    fn toggle_find_option(&mut self, option: u8, window: &mut Window, cx: &mut Context<Self>) {
        if !self.find_ready(window, cx) {
            return;
        }
        match option {
            0 => self.find.options.case_sensitive = !self.find.options.case_sensitive,
            1 => self.find.options.whole_word = !self.find.options.whole_word,
            2 => self.find.options.regex = !self.find.options.regex,
            _ => return,
        }
        cx.notify();
    }

    /// Clear only the search query; keep the replacement, search options,
    /// document selection and Undo history intact. Reuse the actual native
    /// input readiness check so a pending IME candidate is never erased.
    fn clear_find_query(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.find_ready(window, cx) || self.find.query.read(cx).query().is_empty() {
            return false;
        }
        self.find.query.update(cx, |input, cx| {
            input.clear(cx);
            input.focus_native_form(window, cx);
        });
        self.find.snapshot = None;
        cx.notify();
        true
    }

    pub(super) fn localize_find(&mut self, cx: &mut Context<Self>) {
        let locale = self.locale;
        for (input, hint) in [(&self.find.query, "Find in File"), (&self.find.replacement, "Replace with")] {
            input.update(cx, |input, cx| input.set_placeholder(tr(locale, hint), cx));
        }
    }

    pub(super) fn render_find_toolbar(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        if !self.find.visible {
            return div()
                .id("editor-find-collapsed")
                .h(px(0.))
                .into_any_element();
        }
        let Some(instance) = self.active_tab_instance() else {
            self.reset_find();
            return div().h(px(0.)).into_any_element();
        };
        let Some(doc) = self.tabs.document() else {
            return div().h(px(0.)).into_any_element();
        };
        let locale = self.locale;
        let selection = doc.selection();
        let snapshot = self.find.refresh(instance, doc.content(), cx);
        let current = snapshot
            .matches
            .iter()
            .position(|range| *range == selection);
        let count = snapshot.matches.len();
        let error = snapshot.pattern.as_ref().err().cloned();
        let has_query = !snapshot.query.is_empty();
        let label = if !has_query {
            String::new()
        } else if error.is_some() {
            tr(locale, "Invalid pattern")
        } else if count == 0 {
            tr(locale, "No results")
        } else {
            current.map_or_else(|| format!("0/{count}"), |index| format!("{}/{count}", index + 1))
        };
        let ready = self.find_ready(window, cx);
        let navigable = ready && error.is_none() && count > 0;
        let replaceable = navigable && current.is_some();
        let options = self.find.options;
        let replace_visible = self.find.replace_visible;
        div()
            .key_context("AleraGpuiEditorFind")
            .flex()
            .flex_col()
            .gap_1()
            .px_3()
            .py_1()
            .bg(rgb(alera_gpui_desktop::visual_tokens::TOOLBAR))
            .border_b_1()
            .border_color(rgb(alera_gpui_desktop::visual_tokens::BORDER))
            .text_sm()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_1()
                    .child(
                        icon_button(
                            "find-toggle-replace",
                            if replace_visible {
                                UiIcon::ChevronDown
                            } else {
                                UiIcon::ChevronRight
                            },
                            tr(locale, "Toggle Replace (Ctrl+H)"),
                            replace_visible,
                        )
                        .on_click(
                            cx.listener(|this, _, window, cx| this.toggle_replace(window, cx)),
                        ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .min_w(px(124.))
                            .flex_1()
                            .child(crate::native_ui_icons::icon(UiIcon::Search, 14.0, MUTED_TEXT))
                            .child(div().min_w_0().flex_1().child(self.find.query.clone()))
                            .child(
                                icon_button("find-clear", UiIcon::Close, tr(locale, "Clear Search"), false)
                                    .disabled(!has_query || !ready)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.clear_find_query(window, cx);
                                    })),
                            ),
                    )
                    .child(
                        div().flex().items_center().gap_1().flex_shrink_0()
                            .child(
                                native_components::choice_button("find-case", "Aa", options.case_sensitive, ready)
                                    .tooltip(tr(locale, "Match case"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.toggle_find_option(0, window, cx)
                                    })),
                            )
                            .child(
                                native_components::choice_button("find-word", "Ab", options.whole_word, ready)
                                    .tooltip(tr(locale, "Match whole word"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.toggle_find_option(1, window, cx)
                                    })),
                            )
                            .child(
                                native_components::choice_button("find-regex", ".*", options.regex, ready)
                                    .tooltip(tr(locale, "Use regular expression"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.toggle_find_option(2, window, cx)
                                    })),
                            ),
                    )
                    .child(
                        div().flex().items_center().gap_1().flex_shrink_0()
                            .child(div().text_xs().text_color(rgb(MUTED_TEXT)).whitespace_nowrap().child(label))
                            .child(
                                icon_button(
                                    "find-previous",
                                    UiIcon::ChevronUp,
                                    tr(locale, "Previous Match (Shift+F3)"),
                                    false,
                                )
                                .disabled(!navigable)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.navigate_match(true, window, cx)
                                })),
                            )
                            .child(
                                icon_button("find-next", UiIcon::ChevronDown, tr(locale, "Next Match (F3)"), false)
                                    .disabled(!navigable)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.navigate_match(false, window, cx)
                                    })),
                            )
                            .child(
                                icon_button("find-close", UiIcon::Close, tr(locale, "Close Search"), false)
                                    .disabled(!ready)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.hide_find(&HideFind, window, cx)
                                    })),
                            ),
                    ),
            )
            .when(replace_visible, |bar| {
                bar.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_1()
                        .child(
                            div()
                                .min_w(px(124.))
                                .flex_1()
                                .child(self.find.replacement.clone()),
                        )
                        .child(
                            div().flex().items_center().gap_1().flex_shrink_0()
                                .child(
                                    find_button("find-replace", tr(locale, "Replace Current"), replaceable)
                                        .tooltip(tr(locale, "Replace selected match"))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.replace_match(false, window, cx)
                                        })),
                                )
                                .child(
                                    find_button("find-replace-all", tr(locale, "Replace All"), navigable)
                                        .tooltip(tr(locale, "Replace all matches in this file"))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.replace_match(true, window, cx)
                                        })),
                                ),
                        ),
                )
            })
            .when_some(error, |bar, error| {
                bar.child(div().text_xs().text_color(rgb(MUTED_TEXT)).child(error))
            })
            .into_any_element()
    }

    #[cfg(feature = "kit-interaction-smoke")]
    pub fn smoke_find_state(&self, cx: &App) -> (bool, bool, usize, bool) {
        let _ = cx;
        (
            self.find.visible,
            self.find.replace_visible,
            self.find.snapshot.as_ref().map_or(0, |s| s.matches.len()),
            self.find
                .snapshot
                .as_ref()
                .is_some_and(|s| s.pattern.is_err()),
        )
    }

    #[cfg(feature = "kit-interaction-smoke")]
    pub fn smoke_find_input(&self, replacement: bool) -> Entity<QuickOpenInput> {
        if replacement {
            self.find.replacement.clone()
        } else {
            self.find.query.clone()
        }
    }

    #[cfg(feature = "kit-interaction-smoke")]
    pub fn smoke_find_toggle(&mut self, option: u8, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_find_option(option, window, cx);
    }

    #[cfg(feature = "kit-interaction-smoke")]
    pub fn smoke_clear_find(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.clear_find_query(window, cx)
    }

    #[cfg(feature = "kit-interaction-smoke")]
    pub fn smoke_replace_match(&mut self, all: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.replace_match(all, window, cx);
    }
}

fn replace_document(
    document: Option<&mut EditorDocument>,
    search: &EditorFindPattern,
    replacement: &str,
    all: bool,
    input_composing: bool,
) -> io::Result<usize> {
    let Some(document) = document else {
        return Ok(0);
    };
    if input_composing {
        return Err(io::Error::new(
            io::ErrorKind::WouldBlock,
            "Finish IME composition before replacing text",
        ));
    }
    if all {
        search.replace_all(document, replacement)
    } else {
        search
            .replace_current(document, replacement)
            .map(usize::from)
    }
}

fn find_button(id: &'static str, label: String, enabled: bool) -> Button {
    Button::new(id)
        .outline()
        .small()
        .label(label)
        .disabled(!enabled)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replacement_rechecks_selection_and_active_document() {
        let root = tempfile::tempdir().unwrap();
        let mut tabs = EditorTabs::new(None);
        tabs.open_scratch(root.path()).unwrap();
        let doc = tabs.document_mut().unwrap();
        doc.replace(None, "猫 cat cat").unwrap();
        doc.set_selection(0..0).unwrap();
        let search = EditorFindPattern::new("cat", ContentSearchOptions::default()).unwrap();
        assert_eq!(
            replace_document(Some(doc), &search, "犬", false, false).unwrap(),
            0
        );
        search.find_next(doc).unwrap();
        assert_eq!(
            replace_document(Some(doc), &search, "犬", false, false).unwrap(),
            1
        );
        assert_eq!(doc.content(), "猫 犬 cat");
        assert!(doc.undo());
        assert_eq!(doc.content(), "猫 cat cat");
        assert_eq!(
            replace_document(Some(doc), &search, "犬", true, false).unwrap(),
            2
        );
        assert!(doc.undo());
        assert_eq!(doc.content(), "猫 cat cat");
        tabs.close_active(true);
        tabs.close_active(true);
        assert!(tabs.is_empty());
        for all in [false, true] {
            assert_eq!(
                replace_document(tabs.document_mut(), &search, "x", all, false).unwrap(),
                0
            );
        }
    }

    #[test]
    fn replacement_preserves_document_during_input_or_document_composition() {
        let root = tempfile::tempdir().unwrap();
        let mut doc = EditorDocument::scratch(root.path()).unwrap();
        doc.replace(None, "cat cat").unwrap();
        doc.set_selection(0..3).unwrap();
        let search = EditorFindPattern::new("cat", ContentSearchOptions::default()).unwrap();
        for document_composing in [false, true] {
            if document_composing {
                doc.replace_and_mark(None, "cat", Some(3..3)).unwrap();
            }
            let content = doc.content().to_owned();
            let selection = doc.selection();
            let marked = doc.marked();
            let history = doc.history_depth();
            for all in [false, true] {
                let error =
                    replace_document(Some(&mut doc), &search, "犬", all, !document_composing)
                        .unwrap_err();
                assert_eq!(error.kind(), io::ErrorKind::WouldBlock);
                assert_eq!(doc.content(), content);
                assert_eq!(doc.selection(), selection);
                assert_eq!(doc.marked(), marked);
                assert_eq!(doc.history_depth(), history);
            }
        }
    }
}
