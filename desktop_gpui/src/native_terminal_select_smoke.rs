//! Hidden-window test: text selected with the mouse stays selected, visibly,
//! while the terminal goes on printing or is scrolled. No Host, no clipboard.
use super::*;
use gpui::{
    point, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    PlatformInput, Point, ScrollDelta, ScrollEvent,
};
use std::{cell::RefCell, collections::HashMap};

const TAB: &str = "select-smoke";
const WORKSPACE: &str = "select-smoke-workspace";
const WORD: &str = "WANTED";

type Row = (native_terminal_grid_ui::RowHit, f32, f32);

thread_local! {
    static ROWS: RefCell<HashMap<usize, Row>> = RefCell::default();
}

pub(crate) fn record_row(row: usize, hit: &native_terminal_grid_ui::RowHit, width: f32, height: f32) {
    ROWS.with_borrow_mut(|rows| rows.insert(row, (hit.clone(), width, height)));
}

struct Case<'a> {
    name: &'static str,
    entity: &'a Entity<Workbench>,
    window: &'a mut Window,
    cx: &'a mut App,
    ticks: usize,
    modifiers: Modifiers,
    failures: Vec<String>,
}

impl Case<'_> {
    fn draw(&mut self) {
        self.window.refresh();
        self.window.draw(self.cx).clear(self.cx);
    }

    fn print(&mut self, text: &str) {
        self.entity.update(self.cx, |view, cx| {
            assert!(view.terminals.apply_stream_output(TAB, WORKSPACE, "tab-select-smoke", text.as_bytes()));
            cx.notify();
        });
        self.draw();
    }

    /// What an Agent does all the time: its status line counts up.
    fn status(&mut self) {
        self.ticks += 1;
        let text = format!("\r\x1b[2K* Working... ({}s)", self.ticks);
        self.print(&text);
    }

    fn new_line(&mut self) {
        self.ticks += 1;
        let text = format!("\r\x1b[2Koutput {}\r\n* Working...", self.ticks);
        self.print(&text);
    }

    fn at(&self, (row, column): (usize, u16), height: f32) -> Point<Pixels> {
        ROWS.with_borrow(|rows| {
            let (hit, width, row_height) = &rows[&row];
            let bounds = hit.smoke_bounds().expect("the row was painted");
            point(
                bounds.left() + px((f32::from(column) + 0.5) * width),
                bounds.top() + px(height * row_height),
            )
        })
    }

    fn word(&self) -> Option<(usize, u16)> {
        let view = self.entity.read(self.cx);
        view.terminals.active()?.screen.styled_rows().iter().enumerate()
            .find_map(|(row, line)| line.text.find(WORD).map(|column| (row, column as u16)))
    }

    fn send(&mut self, event: PlatformInput) {
        self.window.dispatch_event(event, self.cx);
        self.draw();
    }

    fn press(&mut self, position: Point<Pixels>, click_count: usize) {
        let (button, modifiers) = (MouseButton::Left, self.modifiers);
        self.send(PlatformInput::MouseMove(MouseMoveEvent { position, modifiers, pressed_button: None }));
        self.send(PlatformInput::MouseDown(MouseDownEvent { button, position, modifiers, click_count, first_mouse: false }));
    }

    fn drag_to(&mut self, position: Point<Pixels>) {
        let pressed_button = Some(MouseButton::Left);
        self.send(PlatformInput::MouseMove(MouseMoveEvent { position, modifiers: self.modifiers, pressed_button }));
    }

    fn release(&mut self, position: Point<Pixels>) {
        let (button, modifiers) = (MouseButton::Left, self.modifiers);
        self.send(PlatformInput::MouseUp(MouseUpEvent { button, position, modifiers, click_count: 1 }));
    }

    fn wheel(&mut self, lines: f32) {
        let position = self.at((4, 4), 0.5);
        let delta = ScrollDelta::Lines(point(0., lines));
        self.send(PlatformInput::Scroll(ScrollEvent { position, delta, ..Default::default() }));
    }

    /// Drags over the word, with `between` happening before each step.
    fn drag_word(&mut self, mut between: impl FnMut(&mut Self)) {
        let (row, column) = self.word().expect("the word is visible");
        let start = self.at((row, column), 0.5);
        self.press(start, 1);
        for step in 1..WORD.len() as u16 {
            between(self);
            let (row, column) = self.word().expect("the word is visible");
            let next = self.at((row, column + step), 0.5);
            self.drag_to(next);
        }
        let end = self.word().expect("the word is visible");
        let end = self.at((end.0, end.1 + WORD.len() as u16 - 1), 0.5);
        self.release(end);
    }

    /// Reads the picture back: is the background of these cells marked?
    #[cfg(feature = "terminal-visual-smoke")]
    fn marked(&mut self, row: usize, columns: std::ops::Range<u16>) -> Vec<bool> {
        self.draw();
        let image = self.window.render_to_image().expect("read the hidden window back");
        let scale = self.window.scale_factor();
        let pixel = |at: Point<Pixels>| *image.get_pixel((f32::from(at.x) * scale) as u32, (f32::from(at.y) * scale) as u32);
        let other = if row + 2 < 24 { row + 2 } else { row - 2 };
        let plain = pixel(self.at((other, 60), 0.06));
        columns.map(|column| pixel(self.at((row, column), 0.06)) != plain).collect()
    }
    #[cfg(not(feature = "terminal-visual-smoke"))]
    fn marked(&mut self, _: usize, columns: std::ops::Range<u16>) -> Vec<bool> {
        columns.map(|_| true).collect()
    }

    fn capture(&mut self) {
        #[cfg(feature = "terminal-visual-smoke")]
        if let Some(directory) = std::env::var_os("ALERA_TERMINAL_SELECT_CAPTURE_DIR") {
            self.draw();
            let image = self.window.render_to_image().expect("read the hidden window back");
            let path = std::path::PathBuf::from(directory).join(format!("{}.png", self.name));
            image.save(path).expect("save the hidden window");
        }
    }

    fn copied(&self) -> Option<String> {
        let view = self.entity.read(self.cx);
        let index = view.terminals.active_tab?;
        let target = view.terminals.context_target_at(index)?;
        let tab = &view.terminals.tabs[index];
        view.terminal_line_selection.as_ref()?.copyable_text(&target, &tab.screen)
    }

    fn expect(&mut self, moment: &str, good: bool) {
        println!("TERMINAL_SELECT {} {moment}: {}", self.name, if good { "ok" } else { "FAIL" });
        if !good {
            self.failures.push(format!("{} {moment}", self.name));
        }
    }

    fn expect_word(&mut self, moment: &str) {
        let copied = self.copied();
        self.expect(&format!("{moment}, copy"), copied.as_deref() == Some(WORD));
        if let Some((row, column)) = self.word() {
            let end = column + WORD.len() as u16;
            let mut marked = self.marked(row, column - 1..end + 1);
            let outside = [marked.remove(0), marked.pop().unwrap()];
            self.expect(&format!("{moment}, highlight"), marked.iter().all(|on| *on) && outside == [false; 2]);
        }
    }
}

fn open(entity: &Entity<Workbench>, cx: &mut App) {
    entity.update(cx, |view, cx| {
        #[cfg(feature = "ghostty-vt-experiment")]
        view.terminals.set_ghostty_visible_experiment(true);
        view.settings_extra_values.insert("terminal.clipboardOnSelect".into(), serde_json::Value::Bool(false));
        view.terminals.update_sessions(vec![TerminalSession {
            handle: TAB.into(), workspace_id: WORKSPACE.into(), tab_id: "tab-select-smoke".into(), running: true,
            agent_type: None, agent_state: None, interrupted: false, agent_state_started_at: None,
            agent_updated_at: None, agent_context: None, builtin_mcp_status: None, shell_family: None, awaits_confirmation: false, display_agent_type: None,
        }]);
        view.select_terminal(TAB.into(), cx);
        let earlier = (0..60).map(|n| format!("earlier line {n:02}\r\n")).collect::<String>();
        let text = format!("{earlier}The answer is {WORD} here.\r\nIt has a second line.\r\n\r\n* Working...");
        assert!(view.terminals.apply_stream_snapshot(TAB, WORKSPACE, "tab-select-smoke", text.len() as u64, 24, 80, text.as_bytes()));
        view.terminals.view_mode = TerminalViewMode::Screen;
        view.terminal_line_selection = None;
        view.sync_mixed_tabs(cx);
        cx.notify();
    });
}

type Scene = (&'static str, fn(&mut Case));

const SCENES: &[Scene] = &[
    ("drag-quiet", |case| {
        case.drag_word(|_| {});
        case.expect_word("after release");
    }),
    ("drag-during-status", |case| {
        case.drag_word(Case::status);
        case.expect_word("after release");
        for _ in 0..5 { case.status(); }
        case.expect_word("while the status goes on");
        case.capture();
    }),
    ("drag-during-output", |case| {
        case.drag_word(Case::new_line);
        case.expect_word("after release");
        for _ in 0..5 { case.new_line(); }
        case.expect_word("after more lines");
        case.capture();
    }),
    ("held-during-status", |case| {
        let (row, column) = case.word().unwrap();
        let (from, to) = (case.at((row, column), 0.5), case.at((row, column + 5), 0.5));
        case.press(from, 1);
        case.drag_to(to);
        for _ in 0..5 { case.status(); }
        case.expect_word("with the button held");
        case.release(to);
        case.expect_word("after release");
    }),
    ("double-click", |case| {
        let word = case.word().unwrap();
        let at = case.at(word, 0.5);
        case.press(at, 2);
        case.release(at);
        case.status();
        case.new_line();
        case.expect_word("after output");
    }),
    ("triple-click", |case| {
        let (row, _) = case.word().unwrap();
        let at = case.at((row, 3), 0.5);
        case.press(at, 3);
        case.release(at);
        case.status();
        let marked = case.marked(row, 0..5);
        case.expect("highlight", marked.iter().all(|on| *on));
        let line = format!("The answer is {WORD} here.");
        let copied = case.copied();
        case.expect("copy", copied.as_deref() == Some(line.as_str()));
    }),
    ("select-all", |case| {
        case.entity.update(case.cx, |view, cx| view.select_all_terminal_text(PaneSlot::Primary, cx));
        case.status();
        let copied = case.copied().unwrap_or_default();
        case.expect("copy", copied.contains("earlier line 00") && copied.contains(WORD));
        let current = {
            let view = case.entity.read(case.cx);
            let index = view.terminals.active_tab.unwrap();
            let target = view.terminals.context_target_at(index).unwrap();
            view.terminal_line_selection.as_ref().is_some_and(|selection| {
                selection.is_current_on_screen(&target, &view.terminals.tabs[index].screen)
                    && (0..5).all(|row| selection.includes_row(row))
            })
        };
        case.expect("highlight", current);
    }),
    ("wheel", |case| {
        case.drag_word(|_| {});
        let (row, _) = case.word().unwrap();
        case.wheel(3.);
        let moved = case.word().map(|(now, _)| now) == Some(row + 3).filter(|row| *row < 24);
        case.expect("the view moves", moved);
        case.expect_word("scrolled up");
        for _ in 0..3 { case.new_line(); }
        case.expect_word("scrolled up, after output");
        case.wheel(-30.);
        case.expect_word("back at the end");
    }),
    ("select-in-history", |case| {
        case.wheel(10.);
        let top = case.at((2, 0), 0.5);
        case.press(top, 1);
        case.new_line();
        let to = case.at((2, 6), 0.5);
        case.drag_to(to);
        case.status();
        case.release(to);
        let copied = case.copied();
        case.expect("copy", copied.as_deref() == Some("earlier"));
    }),
    ("edge-drag", |case| {
        let from = case.at((3, 0), 0.5);
        let edge = case.at((0, 0), 0.2);
        case.press(from, 1);
        case.drag_to(edge);
        case.status();
        for _ in 0..3 {
            case.entity.update(case.cx, |view, cx| view.tick_terminal_drag_edge(cx));
        }
        case.release(edge);
        let copied = case.copied().unwrap_or_default();
        case.expect("lines above the view", copied.lines().count() > 6);
    }),
    ("mouse-reporting", |case| {
        case.print("\x1b[?1002h\x1b[?1006h");
        // Only Ghostty reports the mouse. As in Classic, Shift selects then.
        case.modifiers.shift = cfg!(feature = "ghostty-vt-experiment");
        case.drag_word(Case::status);
        for _ in 0..3 { case.status(); }
        case.expect_word("in a program that asks for the mouse");
    }),
    ("text-changed", |case| {
        case.drag_word(|_| {});
        let (row, column) = case.word().unwrap();
        case.print("\x1b[3A\r\x1b[2KSomething else stands here now\x1b[3B");
        case.expect("the word is gone", case.word().is_none());
        let marked = case.marked(row, column..column + 6);
        case.expect("highlight is gone", marked.iter().all(|on| !*on));
    }),
];

pub(crate) fn steps() -> usize {
    1 + SCENES.len()
}

pub(crate) fn advance(
    step: usize,
    waited: usize,
    entity: &Entity<Workbench>,
    window: &mut Window,
    cx: &mut App,
) -> Result<bool, String> {
    let view = entity.read(cx);
    if view.runtime_bridge.is_some() || view.session_store.is_some() || view.native_settings_store.is_some() {
        return Err("the workbench is not isolated".into());
    }
    if waited == 0 {
        open(entity, cx);
        return Ok(false);
    }
    if waited < 5 || !window.is_window_active() || ROWS.with_borrow(HashMap::is_empty) {
        return Ok(false);
    }
    let Some((name, scene)) = step.checked_sub(1).map(|index| SCENES[index]) else { return Ok(true); };
    let mut case = Case { name, entity, window, cx, ticks: 0, modifiers: Modifiers::default(), failures: Vec::new() };
    case.draw();
    scene(&mut case);
    FAILED.set(FAILED.get() + case.failures.len());
    if step + 1 == steps() && FAILED.get() > 0 {
        return Err(format!("{} checks failed", FAILED.get()));
    }
    Ok(true)
}

thread_local! {
    static FAILED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
