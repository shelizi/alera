//! Classic-style Go to Line bar. Navigation acts only on the current tab.
use alera_gpui_desktop::native_i18n::tr;
use super::*;
use gpui_kit::component::input::{Input, InputState};

actions!(
    alera_gpui_editor_goto,
    [ShowGoToLine, SubmitGoToLine, HideGoToLine]
);

pub(super) fn bind_go_to_line_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("ctrl-g", ShowGoToLine, Some("AleraGpuiEditorSurface")),
        KeyBinding::new("cmd-g", ShowGoToLine, Some("AleraGpuiEditorSurface")),
        KeyBinding::new("enter", SubmitGoToLine, Some("AleraGpuiEditorGoToLine")),
        KeyBinding::new("escape", HideGoToLine, Some("AleraGpuiEditorGoToLine")),
    ]);
}

fn parse_line(value: &str, line_count: usize) -> Option<usize> {
    let line = value.trim().parse::<usize>().ok()?;
    (line >= 1 && line <= line_count).then_some(line)
}

struct GoToLineSession {
    owner: u64,
    input: Entity<InputState>,
    line_count: usize,
    invalid: bool,
    select_on_mount: bool,
}

#[derive(Default)]
pub(super) struct GoToLineUi {
    session: Option<GoToLineSession>,
    previous: String,
}

impl NativeEditor {
    pub(super) fn go_to_line_visible(&self) -> bool {
        self.go_to_line
            .session
            .as_ref()
            .is_some_and(|session| Some(session.owner) == self.active_tab_instance())
    }

    pub(super) fn discard_stale_go_to_line(&mut self) {
        if !self.go_to_line_visible() {
            self.go_to_line.session = None;
        }
    }

    fn go_to_line_editor_ready(&self, cx: &App) -> bool {
        !self.tabs.is_empty() && !self.kit_has_pending_input(cx) && self.doc().marked().is_none()
    }

    pub(super) fn show_go_to_line(
        &mut self,
        _: &ShowGoToLine,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.go_to_line_editor_ready(cx) {
            return;
        }
        self.discard_stale_go_to_line();
        if let Some(session) = self.go_to_line.session.as_mut() {
            session.select_on_mount = true;
            window.focus(&session.input.read(cx).focus_handle(cx), cx);
            cx.notify();
            return;
        }
        let Some(owner) = self.active_tab_instance() else {
            return;
        };
        let line_count = self
            .doc()
            .content()
            .bytes()
            .filter(|byte| *byte == b'\n')
            .count()
            + 1;
        let previous = self.go_to_line.previous.clone();
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(format!("{} (1-{line_count})", tr(self.locale, "Go to Line")))
                .default_value(previous)
        });
        window.focus(&input.read(cx).focus_handle(cx), cx);
        self.stop_drag();
        self.go_to_line.session = Some(GoToLineSession {
            owner,
            input,
            line_count,
            invalid: false,
            select_on_mount: true,
        });
        cx.notify();
    }

    pub(super) fn hide_go_to_line(
        &mut self,
        _: &HideGoToLine,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.go_to_line_visible() {
            self.discard_stale_go_to_line();
            return;
        }
        let input = self.go_to_line.session.as_ref().unwrap().input.clone();
        if input.update(cx, |input, cx| {
            EntityInputHandler::marked_text_range(input, window, cx).is_some()
        }) {
            return;
        }
        self.go_to_line.previous = input.read(cx).value().to_string();
        self.go_to_line.session = None;
        window.focus(&self.focus_handle(cx), cx);
        cx.notify();
    }

    pub(super) fn submit_go_to_line(
        &mut self,
        _: &SubmitGoToLine,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.go_to_line_visible() || !self.go_to_line_editor_ready(cx) {
            return;
        }
        let input = self.go_to_line.session.as_ref().unwrap().input.clone();
        if input.update(cx, |input, cx| {
            EntityInputHandler::marked_text_range(input, window, cx).is_some()
        }) {
            return;
        }
        let value = input.read(cx).value().to_string();
        let line_count = self
            .doc()
            .content()
            .bytes()
            .filter(|byte| *byte == b'\n')
            .count()
            + 1;
        let Some(line) = parse_line(&value, line_count) else {
            self.go_to_line.session.as_mut().unwrap().invalid = true;
            cx.notify();
            return;
        };
        if self.doc_mut().navigate_to_content_hit(line, 1).is_err() {
            return;
        }
        self.stop_drag();
        self.line_geometry.clear();
        self.sync_kit_after_document_action(window, cx);
        self.status = format!("Go to Line: {line}");
        self.hide_go_to_line(&HideGoToLine, window, cx);
        self.navigated(cx);
    }

    pub(super) fn render_go_to_line(
        &mut self,
        line_count: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        self.discard_stale_go_to_line();
        let Some(session) = self.go_to_line.session.as_mut() else {
            return div().h(px(0.)).into_any_element();
        };
        if session.line_count != line_count {
            session.line_count = line_count;
            session.input.update(cx, |input, cx| {
                input.set_placeholder(format!("{} (1-{line_count})", tr(self.locale, "Go to Line")), window, cx)
            });
        }
        let locale = self.locale;
        let input = session.input.clone();
        if std::mem::take(&mut session.select_on_mount) {
            // Change only this input's selection. Never dispatch a keyboard
            // event while the parent Editor entity is being updated.
            input.update(cx, |input, cx| {
                let end = input.value().len();
                input.set_selected_range_with_direction(0..end, false, cx);
            });
        }
        let invalid =
            session.invalid && parse_line(input.read(cx).value().as_ref(), line_count).is_none();
        div()
            .id("editor-go-to-line")
            .key_context("AleraGpuiEditorGoToLine")
            .flex()
            .flex_col()
            .gap_1()
            .px_3()
            .py_1()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w_0().child(Input::new(&input).w_full()))
                    .child(
                        native_components::compact_action("editor-go-to-line-submit", tr(locale, "Go"), true)
                            .tab_stop(false)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.submit_go_to_line(&SubmitGoToLine, window, cx)
                            })),
                    )
                    .child(
                        icon_button(
                            "editor-go-to-line-close",
                            UiIcon::Close,
                            tr(locale, "Close Go to Line"),
                            false,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.hide_go_to_line(&HideGoToLine, window, cx)
                        })),
                    ),
            )
            .when(invalid, |bar| {
                bar.child(
                    div()
                        .text_xs()
                        .text_color(rgb(MUTED_TEXT))
                        .child(tr(locale, "Enter a line from 1 to {count}").replace("{count}", &line_count.to_string())),
                )
            })
            .into_any_element()
    }

    #[cfg(feature = "kit-interaction-smoke")]
    pub fn smoke_go_to_line_input(&self) -> Option<Entity<InputState>> {
        self.go_to_line
            .session
            .as_ref()
            .map(|session| session.input.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn go_to_line_bounds_match_classic() {
        for value in [
            "",
            " ",
            "0",
            "-1",
            "11",
            "1.0",
            "1:2",
            "abc",
            "9999999999999999999999999999999",
        ] {
            assert_eq!(parse_line(value, 10), None, "{value}");
        }
        for (value, expected) in [("1", 1), ("  5  ", 5), ("10", 10), ("+2", 2)] {
            assert_eq!(parse_line(value, 10), Some(expected));
        }
        assert_eq!(parse_line("1", 1), Some(1));
    }

    #[test]
    fn go_to_line_moves_to_crlf_unicode_and_trailing_empty_line_without_editing() {
        let root = tempfile::tempdir().unwrap();
        let mut doc = EditorDocument::scratch(root.path()).unwrap();
        let text = "first\r\n中文🦀\r\n";
        doc.replace(None, text).unwrap();
        let history = doc.history_depth();
        doc.navigate_to_content_hit(2, 1).unwrap();
        assert_eq!(doc.cursor(), "first\r\n".len());
        doc.navigate_to_content_hit(3, 1).unwrap();
        assert_eq!(doc.cursor(), text.len());
        assert_eq!(doc.history_depth(), history);
        assert_eq!(doc.content(), text);
    }
}
