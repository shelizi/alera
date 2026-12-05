//! Native acceptance of the production NativeEditor / Kit integration.
extern crate gpui_kit as gpui;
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
#[path = "../src/quick_open_ui.rs"]
mod quick_open_ui;
#[path = "../src/win_ime.rs"]
mod win_ime;

use alera_gpui_desktop::editor_tabs::EditorTabs;
use editor_ui::NativeEditor;
use gpui::{div, prelude::*, px, size, App, Bounds, Context, Entity, EntityInputHandler,
    Focusable, Keystroke, Render, Window, WindowBounds, WindowOptions};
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
                && left.read(cx).switch_allowed(cx).is_err() && left.read(cx).has_unsaved_changes(cx),
                "composition blocks transfer and workspace mutations")?;
            check(left.update(cx, |editor, cx| editor.open_scratch(file.parent().unwrap(), cx)).is_err()
                && left.read(cx).active_tab_instance() == Some(instance), "composition blocks opening a different tab")?;
            check(left.update(cx, |editor, cx| editor.reload_file_instance(instance, &file, None, cx)).is_err(),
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
            let end = if scroll { SCROLL_ROWS.len() } else { 19 };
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
