//! Native acceptance of the production NativeEditor / Kit integration.
extern crate gpui_kit as gpui;
// Ctrl+I needs the whole Workbench, which this window lacks.
mod native_editor_assist {
    pub(crate) struct AssistBox;

    impl gpui::Render for AssistBox {
        fn render(&mut self, _: &mut gpui::Window, _: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
            gpui::Empty
        }
    }
}
// This window never reloads over unsaved changes, so the buttons of that
// question stay out.
mod native_delete_question {
    pub(crate) fn question_footer(
        _: alera_gpui_desktop::native_i18n::UiLocale,
        _: impl Into<gpui::SharedString>,
        _: bool,
        _: std::rc::Rc<dyn Fn(&mut gpui::Window, &mut gpui::App)>,
    ) -> gpui::Div {
        gpui::div()
    }
}
#[path = "../src/editor_ui.rs"]
mod editor_ui;
#[path = "../src/native_components.rs"]
mod native_components;
#[path = "../src/native_ui_icons.rs"]
mod native_ui_icons;
#[path = "../src/native_file_icons.rs"]
mod native_file_icons;
#[path = "../src/native_ui_theme.rs"]
mod native_ui_theme;
#[path = "../src/native_ui_language.rs"]
mod native_ui_language;
#[path = "../src/quick_open_ui.rs"]
mod quick_open_ui;
#[path = "../src/win_ime.rs"]
mod win_ime;

use alera_gpui_desktop::editor_tabs::EditorTabs;
use editor_ui::NativeEditor;
use gpui::{div, prelude::*, px, size, App, Bounds, Context, Entity, EntityInputHandler,
    Focusable, Keystroke, Render, Window, WindowBounds, WindowOptions};
// The editor menu sends these to the Workbench, which this window lacks.
gpui::actions!(kit_file_editor_smoke, [GoToDefinition, GoToImplementation, FindTextReferences]);

use std::{cell::Cell, path::PathBuf, rc::Rc, time::{Duration, Instant}};

struct Harness {
    left: Entity<NativeEditor>,
    right: Entity<NativeEditor>,
    file: PathBuf,
    crlf: bool,
    prefix: String,
    _fixture: tempfile::TempDir,
}

impl Render for Harness {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().flex()
            .child(div().flex_1().min_w_0().min_h_0().child(self.left.clone()))
            .child(div().flex_1().min_w_0().min_h_0().child(self.right.clone()))
    }
}

fn check(ok: bool, message: &str) -> Result<(), String> {
    if !ok { return Err(format!("FAIL {message}")); }
    println!("PASS {message}");
    Ok(())
}

fn key(window: &mut Window, cx: &mut App, key: &'static str) {
    window.dispatch_keystroke(Keystroke::parse(key).expect("fixture key"), cx);
}

fn step(index: usize, model: &Entity<Harness>, window: &mut Window, cx: &mut App) -> Result<(), String> {
    // Hidden Windows windows do not reliably schedule redraws. Use the
    // same explicit frame as the existing Kit interaction fixtures.
    let started = Instant::now();
    window.draw(cx).clear(cx);
    let elapsed = started.elapsed();
    let left = model.read(cx).left.clone();
    let right = model.read(cx).right.clone();
    let file = model.read(cx).file.clone();
    let crlf = model.read(cx).crlf;
    let prefix = model.read(cx).prefix.clone();
    let widget = |tail: &str| format!("{prefix}{tail}");
    let raw = |tail: &str| {
        let text = widget(tail);
        if crlf { text.replace('\n', "\r\n") } else { text }
    };
    if !prefix.is_empty() {
        println!("LARGE_FRAME {index}: {:.2}ms", elapsed.as_secs_f64() * 1000.);
    }
    match index {
        0 => {
            check(left.read(cx).smoke_kit_state().is_some(), "production Kit editor mounted")?;
            check(left.read(cx).smoke_legacy_syntax_rows() == 0, "Kit bypasses legacy syntax parser")?;
            use gpui_kit::component::theme::Theme;
            let shell = Theme::global(cx).colors.background;
            let palette_count = alera_gpui_desktop::editor_syntax_theme::CLASSIC_EDITOR_SYNTAX_PALETTES.len();
            for palette in alera_gpui_desktop::editor_syntax_theme::CLASSIC_EDITOR_SYNTAX_PALETTES {
                let theme = native_ui_theme::classic_editor_highlight_theme(palette.name).map_err(|e| e.to_string())?;
                if theme.style.editor_background != Some(gpui::rgb(palette.background).into())
                    || theme.style.syntax.style("keyword").and_then(|style| style.color)
                        != Some(gpui::rgb(palette.color("keyword").unwrap_or(palette.foreground)).into())
                { return Err(format!("Classic palette mapping differs: {}", palette.name)); }
            }
            println!("PASS all {palette_count} Classic palettes map to Kit syntax colors");
            left.update(cx, |editor, cx| editor.set_syntax_theme("GitHub Dark", cx));
            check(Theme::global(cx).highlight_theme.name == "Alera Classic / GitHub Dark"
                && Theme::global(cx).colors.background == shell, "live theme changes syntax without shell background change")?;
            left.update(cx, |editor, cx| editor.set_tab_size(4, cx));
            window.focus(&left.read(cx).focus_handle(cx), cx);
        }
        1 => {
            let state = left.read(cx).smoke_kit_state().ok_or("Kit state absent")?;
            check(state.read(cx).value().as_ref() == widget("disk\n"), "initial bytes preserved")?;
            state.update(cx, |state, cx| EntityInputHandler::replace_text_in_range(state, None, "中文", window, cx));
        }
        2 => {
            check(left.read(cx).document().content() == raw("disk\n中文"), "native input synchronizes document")?;
            check(std::fs::read_to_string(&file).unwrap() == raw("disk\n"), "edit does not write disk")?;
            key(window, cx, "ctrl-z");
        }
        3 => {
            check(left.read(cx).document().content() == raw("disk\n") &&
                left.read(cx).document().history_depth() == (0, 1), "keyboard undo uses document history")?;
            key(window, cx, "ctrl-y");
        }
        4 => {
            check(left.read(cx).document().content() == raw("disk\n中文"), "keyboard redo restores content")?;
            let state = left.read(cx).smoke_kit_state().unwrap();
            state.update(cx, |state, cx| EntityInputHandler::replace_and_mark_text_in_range(state, None, "ㄋ", None, window, cx));
        }
        5 => {
            let state = left.read(cx).smoke_kit_state().unwrap();
            check(state.update(cx, |state, cx| EntityInputHandler::marked_text_range(state, window, cx).is_some()), "native widget has marked text")?;
            check(left.read(cx).document().content() == raw("disk\n中文"), "IME preedit remains provisional")?;
            check(!left.update(cx, |editor, cx| editor.save(cx)), "save blocked during IME composition")?;
            let instance = left.read(cx).active_tab_instance().unwrap();
            check(!left.read(cx).can_receive_tab(cx) && !left.read(cx).can_transfer_tab(instance, cx)
                && left.read(cx).keep_unsaved_for_switch(cx).is_err() && left.read(cx).has_unsaved_changes(cx),
                "composition blocks transfer and workspace mutations")?;
            check(left.update(cx, |editor, cx| editor.open_scratch(file.parent().unwrap(), cx)).is_err()
                && left.read(cx).active_tab_instance() == Some(instance), "composition blocks opening a different tab")?;
            check(left.update(cx, |editor, cx| editor.reload_file_instance(instance, &file, None, None, cx)).is_err(),
                "composition blocks file reload")?;
            let state = left.read(cx).smoke_kit_state().unwrap();
            state.update(cx, |state, cx| EntityInputHandler::replace_text_in_range(state, None, "你", window, cx));
        }
        6 => {
            let state = left.read(cx).smoke_kit_state().unwrap();
            check(left.read(cx).document().content() == raw("disk\n中文你"), "IME commit synchronized exactly once")?;
            let instance = left.read(cx).active_tab_instance().unwrap();
            let detached = left.update(cx, |editor, cx| editor.take_tab_for_pane(instance, cx)).ok_or("detach rejected")?;
            right.update(cx, |editor, cx| editor.install_tab_from_pane(detached, cx)).map_err(|_| "insert rejected")?;
        }
        7 => {
            check(right.read(cx).document().content() == raw("disk\n中文你") &&
                right.read(cx).document().history_depth() == (2, 0), "pane transfer retains edits and history")?;
            check(right.read(cx).smoke_kit_state().is_some(), "Kit editor remounts in receiving pane")?;
            window.focus(&right.read(cx).focus_handle(cx), cx);
        }
        8 => key(window, cx, "ctrl-z"),
        9 => {
            check(right.read(cx).document().content() == raw("disk\n中文"), "undo after pane transfer")?;
            key(window, cx, "ctrl-y");
        }
        10 => {
            check(right.read(cx).document().content() == raw("disk\n中文你"), "redo after pane transfer")?;
            key(window, cx, "ctrl-s");
        }
        11 => {
            check(std::fs::read_to_string(&file).unwrap() == raw("disk\n中文你"), "keyboard save writes original file")?;
            key(window, cx, "enter");
        }
        12 => {
            check(right.read(cx).document().content() == raw("disk\n中文你\n"), "native Enter preserves source newline format")?;
            key(window, cx, "ctrl-s");
        }
        13 => {
            check(std::fs::read(&file).unwrap() == raw("disk\n中文你\n").as_bytes(), "new line saved with exact original EOL bytes")?;
            let state = right.read(cx).smoke_kit_state().unwrap();
            let end = widget("disk\n中文你\n").len() - 1;
            state.update(cx, |state, cx| state.set_selected_range_with_direction(end - 3..end, true, cx));
        }
        14 => {
            let doc = right.read(cx).document();
            let end = raw("disk\n中文你").len();
            check(doc.selection() == (end - 3..end) && doc.selection_reversed()
                && doc.history_depth() == (3, 0), "native selection updates exact Unicode offsets without new Undo entry")?;
            check(right.read(cx).smoke_legacy_syntax_rows() == 0, "legacy syntax remains unused after editing and pane transfer")?;
            let active = right.read(cx).active_tab_instance().unwrap();
            let other = right.read(cx).tab_instances().into_iter().find(|(id, _)| *id != active).ok_or("scratch tab missing")?.0;
            window.focus(&right.read(cx).focus_handle(cx), cx);
            check(right.update(cx, |editor, cx| editor.activate_tab_instance(other, cx)), "switch to existing scratch tab")?;
        }
        15 => {
            check(right.read(cx).smoke_kit_state().is_some() && right.read(cx).document().path().is_none(),
                "scratch tab remounts Kit")?;
            // Deferred focus transfer runs after this window update.
        }
        16 => {
            check(right.read(cx).focus_handle(cx).is_focused(window), "focus follows switched editor tab")?;
            let file_id = right.read(cx).file_backed_tab_instances().into_iter()
                .find(|(_, path)| path == &file).ok_or("file tab missing")?.0;
            check(right.update(cx, |editor, cx| editor.activate_tab_instance(file_id, cx)), "return to original file tab")?;
        }
        17 => {
            check(right.read(cx).smoke_kit_state().is_some(), "returning file tab remounts native editor")?;
        }
        18 => {
            check(right.read(cx).focus_handle(cx).is_focused(window), "returning file tab restores native focus")?;
            check(right.read(cx).document().content() == raw("disk\n中文你\n")
                && right.read(cx).document().history_depth() == (3, 0), "tab switching preserves exact content and history")?;
            let mixed = file.with_file_name("mixed.txt");
            std::fs::write(&mixed, "a\r\nb\nc").unwrap();
            right.update(cx, |editor, cx| editor.open_in_place(file.parent().unwrap(), &mixed, cx))
                .map_err(|error| error.to_string())?;
        }
        19 => {
            check(right.read(cx).smoke_kit_state().is_none() && right.read(cx).document().content() == "a\r\nb\nc",
                "mixed line endings use lossless legacy fallback")?;
            let comments = file.with_file_name("comments.rs");
            std::fs::write(&comments, "  中文\r\nsecond\r\nthird").unwrap();
            right.update(cx, |editor, cx| editor.open_in_place(file.parent().unwrap(), &comments, cx))
                .map_err(|error| error.to_string())?;
        }
        20 => {
            let state = right.read(cx).smoke_kit_state().ok_or("comment Kit state absent")?;
            window.focus(&right.read(cx).focus_handle(cx), cx);
            let end = "  中文\nsecond\n".len();
            state.update(cx, |state, cx| state.set_selected_range_with_direction(0..end, true, cx));
        }
        21 => key(window, cx, "ctrl-/"),
        22 => {
            let doc = right.read(cx).document();
            check(doc.content() == "  // 中文\r\n// second\r\nthird" && doc.selection_reversed()
                && doc.history_depth() == (1, 0), "Ctrl+/ toggles selected lines in one document transaction")?;
            let state = right.read(cx).smoke_kit_state().unwrap();
            check(state.read(cx).value().as_ref() == "  // 中文\n// second\nthird", "Kit mirrors comment result")?;
            key(window, cx, "ctrl-z");
        }
        23 => {
            check(right.read(cx).document().content() == "  中文\r\nsecond\r\nthird", "Ctrl+Z restores comment edit")?;
            key(window, cx, "ctrl-y");
        }
        24 => {
            check(right.read(cx).document().content() == "  // 中文\r\n// second\r\nthird", "Ctrl+Y restores comment edit")?;
            key(window, cx, "ctrl-/");
        }
        25 => {
            check(right.read(cx).document().content() == "  中文\r\nsecond\r\nthird", "Ctrl+/ uncomments selected lines")?;
            check(std::fs::read_to_string(file.with_file_name("comments.rs")).unwrap() == "  中文\r\nsecond\r\nthird", "comment action does not write disk")?;
        }
        26 => {
            let outline = file.with_file_name("outline.rs");
            std::fs::write(&outline, "// fn fake() {}\r\nstruct Thing {}\r\nimpl Thing {\r\n    fn 工作() {}\r\n}\r\nfn main() {}").unwrap();
            right.update(cx, |editor, cx| editor.open_in_place(file.parent().unwrap(), &outline, cx))
                .map_err(|error| error.to_string())?;
        }
        27 => {
            window.focus(&right.read(cx).focus_handle(cx), cx);
            key(window, cx, "ctrl-shift-o");
        }
        28..=34 => {},
        35 => {
            let symbols = right.read(cx).smoke_outline_symbols();
            check(symbols == vec![("Thing".to_owned(), 2, 0), ("Thing".to_owned(), 3, 0),
                ("工作".to_owned(), 4, 1), ("main".to_owned(), 6, 0)],
                "native outline lists nested symbols, ignoring comments")?;
            right.update(cx, |editor, cx| editor.smoke_navigate_outline(2, window, cx));
        }
        36 => {
            let doc = right.read(cx).document();
            check(doc.cursor() == doc.content().find("工作").unwrap() && doc.history_depth() == (0, 0),
                "outline navigation lands on UTF-8 symbol without Undo entry")?;
            check(right.read(cx).focus_handle(cx).is_focused(window), "outline navigation restores editor focus")?;
            let state = right.read(cx).smoke_kit_state().unwrap();
            let end = state.read(cx).text().len();
            state.update(cx, |state, cx| state.set_selected_range_with_direction(end..end, false, cx));
            state.update(cx, |state, cx| EntityInputHandler::replace_text_in_range(state, None, "\nfn unsaved_symbol() {}", window, cx));
        }
        37..=44 => {},
        45 => {
            let symbols = right.read(cx).smoke_outline_symbols();
            check(symbols.last() == Some(&("unsaved_symbol".to_owned(), 7, 0)),
                "outline refresh sees unsaved Kit edits")?;
            check(!std::fs::read_to_string(file.with_file_name("outline.rs")).unwrap().contains("unsaved_symbol"),
                "outline refresh does not write source file")?;
            key(window, cx, "ctrl-shift-o");
        }
        46 => {
            check(right.read(cx).smoke_outline_symbols().is_empty(), "outline closes and drops cached symbols")?;
        }
        47 => {
            let jump = file.with_file_name("jump.rs");
            let text = (1..=1200).map(|line| format!("// 第{line}行 🦀\r\n")).collect::<String>();
            std::fs::write(&jump, &text).unwrap();
            right.update(cx, |editor, cx| editor.open_in_place(file.parent().unwrap(), &jump, cx))
                .map_err(|error| error.to_string())?;
        }
        48 => {
            window.focus(&right.read(cx).focus_handle(cx), cx);
            key(window, cx, "ctrl-g");
        }
        49 => {
            let input = right.read(cx).smoke_go_to_line_input().ok_or("Go to Line did not open")?;
            check(input.read(cx).focus_handle(cx).is_focused(window), "Ctrl+G opens and focuses Go to Line")?;
            input.update(cx, |input, cx| input.set_value("0", window, cx));
            key(window, cx, "enter");
        }
        50 => {
            let input = right.read(cx).smoke_go_to_line_input().ok_or("invalid line closed Go to Line")?;
            check(right.read(cx).document().line_column().0 == 0, "invalid zero leaves caret unchanged")?;
            input.update(cx, |input, cx| input.set_value("9999", window, cx));
            key(window, cx, "enter");
        }
        51 => {
            let input = right.read(cx).smoke_go_to_line_input().ok_or("out-of-range line closed Go to Line")?;
            check(right.read(cx).document().line_column().0 == 0, "out-of-range line leaves caret unchanged")?;
            input.update(cx, |input, cx| input.set_value(" 900 ", window, cx));
            key(window, cx, "enter");
        }
        52 => {
            let doc = right.read(cx).document();
            check(doc.line_column() == (899, 0) && doc.history_depth() == (0, 0), "Go to Line moves to exact CRLF line start without Undo")?;
            check(right.read(cx).smoke_go_to_line_input().is_none() && right.read(cx).focus_handle(cx).is_focused(window),
                "Go to Line closes and restores editor focus")?;
            let visible = right.read(cx).smoke_visible_rows(cx).ok_or("Go to Line viewport missing")?;
            check(visible.contains(&899), "Go to Line scrolls the requested line into view")?;
            key(window, cx, "ctrl-g");
        }
        53 => {
            let input = right.read(cx).smoke_go_to_line_input().ok_or("Go to Line did not reopen")?;
            input.update(cx, |input, cx| EntityInputHandler::replace_text_in_range(input, None, "1201", window, cx));
            check(input.read(cx).value().as_ref() == "1201", "Go to Line reopens with previous text selected")?;
            key(window, cx, "enter");
        }
        54 => {
            let doc = right.read(cx).document();
            check(doc.cursor() == doc.content().len() && doc.line_column() == (1200, 0), "Go to Line reaches trailing empty line")?;
            check(doc.history_depth() == (0, 0) && !doc.is_dirty(), "Go to Line does not edit source")?;
            key(window, cx, "ctrl-g");
        }
        55 => {
            let input = right.read(cx).smoke_go_to_line_input().ok_or("Go to Line did not reopen for escape")?;
            input.update(cx, |input, cx| input.set_value("2", window, cx));
            key(window, cx, "escape");
        }
        56 => {
            check(right.read(cx).smoke_go_to_line_input().is_none() && right.read(cx).document().line_column() == (1200, 0)
                && right.read(cx).focus_handle(cx).is_focused(window), "Escape closes Go to Line without navigation")?;
            key(window, cx, "ctrl-g");
        }
        57 => {
            check(right.read(cx).smoke_go_to_line_input().is_some(), "Go to Line active before tab switch")?;
            let old = right.read(cx).active_tab_instance().unwrap();
            let other = right.read(cx).tab_instances().into_iter().find(|(id, _)| *id != old).ok_or("other tab missing")?.0;
            check(right.update(cx, |editor, cx| editor.activate_tab_instance(other, cx)), "tab switch while Go to Line open")?;
        }
        58 => {
            check(right.read(cx).smoke_go_to_line_input().is_none(), "tab change invalidates Go to Line owner")?;
        }
        59 => {
            let find_file = file.with_file_name("find.rs");
            let source = "cat Cat scatter cat_1 cat-2\r\nid=12 id=34\r\n";
            std::fs::write(&find_file, source).unwrap();
            right.update(cx, |editor, cx| editor.open_in_place(file.parent().unwrap(), &find_file, cx))
                .map_err(|error| error.to_string())?;
        }
        60 => {
            window.focus(&right.read(cx).focus_handle(cx), cx);
            key(window, cx, "ctrl-f");
        }
        61 => {
            check(right.read(cx).smoke_find_state(cx) == (true, false, 0, false), "Ctrl+F opens compact Find only")?;
            let input = right.read(cx).smoke_find_input(false);
            check(input.read(cx).focus_handle(cx).is_focused(window), "Find input receives focus")?;
            check(input.update(cx, |input, cx| input.set_query("cat", cx)), "Find query accepted")?;
        }
        62 => {
            check(right.read(cx).smoke_find_state(cx).2 == 5, "literal Find counts all five matches")?;
            key(window, cx, "f3");
        }
        63 => {
            check(right.read(cx).document().selection() == (0..3), "F3 wraps from EOF to first match")?;
            key(window, cx, "f3");
        }
        64 => {
            check(right.read(cx).document().selection() == (4..7), "F3 selects next match")?;
            key(window, cx, "shift-f3");
        }
        65 => {
            check(right.read(cx).document().selection() == (0..3), "Shift+F3 selects previous match")?;
            key(window, cx, "shift-f3");
        }
        66 => {
            let doc = right.read(cx).document();
            let last = doc.content().rfind("cat-2").unwrap();
            check(doc.selection() == (last..last+3), "Shift+F3 wraps to last match")?;
            right.update(cx, |editor, cx| editor.smoke_find_toggle(1, window, cx));
        }
        67 => {
            check(right.read(cx).smoke_find_state(cx).2 == 3, "Whole word excludes embedded and underscore matches")?;
            right.update(cx, |editor, cx| editor.smoke_find_toggle(0, window, cx));
        }
        68 => {
            check(right.read(cx).smoke_find_state(cx).2 == 2, "Case-sensitive whole word finds exact case")?;
            right.update(cx, |editor, cx| {
                editor.smoke_find_toggle(0, window, cx);
                editor.smoke_find_toggle(1, window, cx);
            });
            key(window, cx, "ctrl-h");
        }
        69 => {
            check(right.read(cx).smoke_find_state(cx).1, "Ctrl+H expands Replace row")?;
            right.update(cx, |editor, cx| editor.smoke_find_toggle(2, window, cx));
            let query = right.read(cx).smoke_find_input(false);
            query.update(cx, |input, cx| input.set_query("(", cx));
            let replacement = right.read(cx).smoke_find_input(true);
            replacement.update(cx, |input, cx| input.set_query("value:$1", cx));
        }
        70 => {
            check(right.read(cx).smoke_find_state(cx) == (true, true, 0, true), "Invalid regex reports error without matches")?;
            right.update(cx, |editor, cx| editor.smoke_replace_match(true, window, cx));
            check(!right.read(cx).document().is_dirty(), "Invalid regex cannot replace text")?;
            let query = right.read(cx).smoke_find_input(false);
            query.update(cx, |input, cx| input.set_query(r"id=(\d+)", cx));
        }
        71 => {
            check(right.read(cx).smoke_find_state(cx) == (true, true, 2, false), "Corrected regex refreshes match count")?;
            key(window, cx, "f3");
        }
        72 => {
            let doc = right.read(cx).document();
            check(&doc.content()[doc.selection()] == "id=12", "Regex F3 selects exact capture match")?;
            right.update(cx, |editor, cx| editor.smoke_replace_match(false, window, cx));
        }
        73 => {
            let doc = right.read(cx).document();
            check(doc.content() == "cat Cat scatter cat_1 cat-2\r\nvalue:12 id=34\r\n"
                && doc.history_depth() == (1, 0), "Replace Current expands capture in one Undo entry")?;
            check(right.read(cx).smoke_find_state(cx).2 == 1, "Find cache refreshes after replacement")?;
            right.update(cx, |editor, cx| editor.smoke_replace_match(true, window, cx));
        }
        74 => {
            let doc = right.read(cx).document();
            check(doc.content() == "cat Cat scatter cat_1 cat-2\r\nvalue:12 value:34\r\n"
                && doc.history_depth() == (2, 0), "Replace All expands remaining captures and preserves CRLF")?;
            check(right.read(cx).smoke_find_state(cx).2 == 0, "Find cache clears exhausted matches")?;
            check(std::fs::read_to_string(file.with_file_name("find.rs")).unwrap()
                == "cat Cat scatter cat_1 cat-2\r\nid=12 id=34\r\n", "Find replace never writes source before Save")?;
            let query = right.read(cx).smoke_find_input(false);
            window.focus(&query.read(cx).focus_handle(cx), cx);
            key(window, cx, "escape");
        }
        75 => {
            check(right.read(cx).smoke_find_state(cx) == (false, false, 0, false)
                && right.read(cx).focus_handle(cx).is_focused(window), "Escape closes Find and restores editor focus")?;
            key(window, cx, "ctrl-z");
        }
        76 => {
            check(right.read(cx).document().content().ends_with("value:12 id=34\r\n"), "Undo restores Replace All")?;
            key(window, cx, "ctrl-z");
        }
        77 => {
            check(right.read(cx).document().content().ends_with("id=12 id=34\r\n")
                && !right.read(cx).document().is_dirty(), "Undo restores Replace Current")?;
            let selection = right.read(cx).document().selection();
            key(window, cx, "f3");
            check(right.read(cx).document().selection() == selection, "F3 is inactive with Find closed")?;
        }
        78 => {
            let action_file = file.with_file_name("text-action.rs");
            std::fs::write(&action_file, "before 中文🦀 after\r\nend\r\n").unwrap();
            right.update(cx, |editor, cx| editor.open_in_place(file.parent().unwrap(), &action_file, cx))
                .map_err(|error| error.to_string())?;
        }
        79 => {
            window.focus(&right.read(cx).focus_handle(cx), cx);
            let input = right.read(cx).smoke_kit_state().ok_or("Text Action Kit state absent")?;
            input.update(cx, |input, cx| input.set_selected_range_with_direction(7..17, true, cx));
            check(right.update(cx, |editor, cx| editor.smoke_prepare_text_action(window, cx)),
                "Text Action captures live UTF-8 selection")?;
        }
        80 => {
            check(right.read(cx).smoke_text_action_pending(), "Text Action fixture awaiting result")?;
            right.update(cx, |editor, cx| editor.smoke_finish_text_action("hello\nworld", window, cx));
        }
        81 => {
            let doc = right.read(cx).document();
            check(doc.content() == "before hello\r\nworld after\r\nend\r\n" && doc.history_depth() == (1, 0),
                "Text Action result replaces only selection with CRLF and one Undo")?;
            check(std::fs::read_to_string(file.with_file_name("text-action.rs")).unwrap() == "before 中文🦀 after\r\nend\r\n",
                "Text Action does not write source before Save")?;
            key(window, cx, "ctrl-z");
        }
        82 => {
            let doc = right.read(cx).document();
            check(doc.content() == "before 中文🦀 after\r\nend\r\n" && doc.selection_reversed(),
                "Text Action Undo restores original content and reverse selection")?;
            check(right.update(cx, |editor, cx| editor.smoke_prepare_text_action(window, cx)),
                "Second Text Action captures original selection")?;
        }
        83 => {
            let input = right.read(cx).smoke_kit_state().unwrap();
            input.update(cx, |input, cx| input.set_selected_range_with_direction(0..6, false, cx));
            right.update(cx, |editor, cx| editor.smoke_finish_text_action("WRONG", window, cx));
        }
        84 => {
            let doc = right.read(cx).document();
            check(doc.content() == "before 中文🦀 after\r\nend\r\n" && doc.history_depth() == (0, 1),
                "Text Action rejects result after changed selection")?;
            check(!right.read(cx).smoke_text_action_pending(), "Stale Text Action session cleared")?;
            check(right.update(cx, |editor, cx| editor.smoke_prepare_text_action(window, cx)),
                "Text Action captures new selection")?;
            let old = right.read(cx).active_tab_instance().unwrap();
            let other = right.read(cx).tab_instances().into_iter().find(|(id, _)| *id != old).ok_or("other tab missing")?.0;
            check(right.update(cx, |editor, cx| editor.activate_tab_instance(other, cx)),
                "Switch tab while Text Action is running")?;
            let before = right.read(cx).document().content().to_owned();
            right.update(cx, |editor, cx| editor.smoke_finish_text_action("WRONG", window, cx));
            check(right.read(cx).document().content() == before, "Text Action never changes a different tab")?;
        }
        85 => {
            check(!right.read(cx).smoke_text_action_pending(), "Tab switch cancels Text Action")?;
        }
        86 => {
            window.focus(&right.read(cx).focus_handle(cx), cx);
            key(window, cx, "ctrl-h");
        }
        87 => {
            let query = right.read(cx).smoke_find_input(false);
            let replacement = right.read(cx).smoke_find_input(true);
            query.update(cx, |input, cx| input.set_query("fixture", cx));
            replacement.update(cx, |input, cx| input.set_query("keep replacement", cx));
        }
        88 => {
            let doc = right.read(cx).document();
            let before = (doc.content().to_owned(), doc.selection(), doc.history_depth());
            check(right.update(cx, |editor, cx| editor.smoke_clear_find(window, cx)),
                "Clear button accepts a committed native search query")?;
            let doc = right.read(cx).document();
            check((doc.content().to_owned(), doc.selection(), doc.history_depth()) == before,
                "Clear search does not edit document, selection or Undo history")?;
        }
        89 => {
            let query = right.read(cx).smoke_find_input(false);
            let replacement = right.read(cx).smoke_find_input(true);
            check(query.read(cx).query().is_empty()
                && query.read(cx).focus_handle(cx).is_focused(window)
                && replacement.read(cx).query() == "keep replacement"
                && right.read(cx).smoke_find_state(cx) == (true, true, 0, false),
                "Clear search retains Replace row, resets results and returns native focus")?;
            key(window, cx, "escape");
        }
        90 => {
            check(!right.read(cx).smoke_find_state(cx).0
                && right.read(cx).focus_handle(cx).is_focused(window),
                "Escape restores editor focus after clearing search")?;
        }
        _ => return Err("unexpected fixture step".into()),
    }
    Ok(())
}

// Both routes receive identical jumps in the same hidden native window.
// Measure the frame after dispatch, and require the requested source row
// to actually be visible; no timing-only success is accepted.
const SCROLL_ROWS: [usize; 20] = [0, 200, 400, 650, 900, 1150, 1400, 1650, 1900, 2150,
    2400, 2650, 2900, 3150, 3400, 3650, 3900, 4150, 4500, 4800];
fn scroll_step(index: usize, model: &Entity<Harness>, window: &mut Window, cx: &mut App) -> Result<(), String> {
    let left = model.read(cx).left.clone();
    let started = Instant::now();
    window.draw(cx).clear(cx);
    let ms = started.elapsed().as_secs_f64() * 1000.;
    if index == 0 {
        println!("SCROLL_ROUTE {}", if left.read(cx).smoke_kit_state().is_some() { "kit" } else { "legacy" });
    } else {
        let requested = SCROLL_ROWS[index - 1];
        let visible = left.read(cx).smoke_visible_rows(cx).ok_or("no laid-out rows")?;
        if !visible.contains(&requested) {
            return Err(format!("scroll row {requested} not visible: {visible:?}"));
        }
        println!("SCROLL_FRAME {requested}: {ms:.2}ms visible={visible:?}");
    }
    if let Some(&row) = SCROLL_ROWS.get(index) {
        left.update(cx, |editor, cx| editor.smoke_scroll_to_row(row, cx));
    }
    Ok(())
}

fn main() {
    if std::env::var("ALERA_EDITOR_GRAMMAR_ONLY").as_deref() == Ok("1") {
        match editor_ui::verify_kit_grammar_styles() {
            Ok(()) => return,
            Err(error) => { eprintln!("{error}"); std::process::exit(1); }
        }
    }
    let exit = Rc::new(Cell::new(1));
    let result = exit.clone();
    let fixture = tempfile::tempdir().expect("isolated editor fixture");
    let scroll = std::env::var("ALERA_EDITOR_SMOKE_SCROLL").as_deref() == Ok("1");
    let large = scroll || std::env::var("ALERA_EDITOR_SMOKE_LARGE").as_deref() == Ok("1");
    let prefix = if large { "// Alera native editor performance fixture\n".repeat(5000) } else { String::new() };
    let file = fixture.path().join(if large { "kit.rs" } else { "kit.txt" });
    let crlf = std::env::var("ALERA_EDITOR_SMOKE_CRLF").as_deref() == Ok("1");
    let text = format!("{prefix}disk\n");
    let raw = if crlf { text.replace('\n', "\r\n") } else { text };
    println!("Fixture bytes: {}", raw.len());
    std::fs::write(&file, raw).unwrap();
    gpui_kit::application().with_assets(gpui_kit::assets::AllAssets).run(move |cx| {
        gpui_kit::init(cx);
        native_ui_theme::install_alera_dark_theme(cx);
        editor_ui::bind_editor_keys(cx);
        let bounds = Bounds::centered(None, size(px(1000.), px(600.)), cx);
        let (handle, model) = gpui_kit::open_window(WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)), show: false, focus: false,
            ..Default::default()
        }, cx, |_, cx| {
            let mut left_tabs = EditorTabs::new(None);
            left_tabs.open_file(fixture.path(), &file).unwrap();
            let mut right_tabs = EditorTabs::new(None);
            right_tabs.open_scratch(fixture.path()).unwrap();
            cx.new(|cx| Harness {
                left: cx.new(|cx| NativeEditor::new(left_tabs, cx)),
                right: cx.new(|cx| NativeEditor::new(right_tabs, cx)),
                file, crlf, prefix, _fixture: fixture,
            })
        }).expect("create isolated hidden editor window");
        handle.update(cx, |_, window, _| window.resize(size(px(1000.), px(600.)))).unwrap();
        cx.spawn(async move |cx| {
            let end = if scroll { SCROLL_ROWS.len() } else { 90 };
            for index in 0..=end {
                cx.background_executor().timer(Duration::from_millis(100)).await;
                match handle.update(cx, |_, window, cx| if scroll { scroll_step(index, &model, window, cx) } else { step(index, &model, window, cx) }) {
                    Ok(Ok(())) => {},
                    other => {
                        eprintln!("KIT_FILE_EDITOR_SMOKE failure: {other:?}");
                        let _ = cx.update(|cx| cx.quit());
                        return;
                    }
                }
            }
            println!("KIT_FILE_EDITOR_SMOKE PASS");
            result.set(0);
            let _ = cx.update(|cx| cx.quit());
        }).detach();
    });
    std::process::exit(exit.get());
}
