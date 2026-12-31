//! Native, hidden-window acceptance for the production VT row and auto-fit probe.
extern crate gpui_kit as gpui;
#[path = "../src/native_render_metrics.rs"]
mod native_render_metrics;
// The grid only raises the signal; no Workbench waits for it here.
mod workbench_idle_timers {
    #[derive(Default)]
    pub(super) struct IdleWakeSignal;

    impl IdleWakeSignal {
        pub(super) fn raise(&self) {}
    }
}
#[path = "../src/native_terminal_grid_ui.rs"]
mod native_terminal_grid_ui;

use alera_gpui_desktop::terminal::{estimate_terminal_viewport_with_cell_metrics, TerminalGridAppearance};
use alera_gpui_desktop::visual_tokens::{BORDER, PANEL, TEXT};
use alera_gpui_desktop::vt_screen::{StyledRow, VtScreen, TERMINAL_DEFAULT_BG};
use gpui::{
    div, prelude::*, px, rgb, size, Bounds, Context, Render, Window, WindowBounds, WindowOptions,
};
use std::{cell::{Cell, RefCell}, rc::Rc, time::Duration};

type Viewport = Option<(u16, u16)>;

// Exact printable answer rows captured from an actual free SWE-2.1
// Medium interactive reply. Keep the original spaces and Unicode intact.
const DEVIN_REPLY: &str = "│ ASCII123 │ OK    │ ALERA_DEVIN_ALPHA │\r\n│ 繁體中文 │ ✅    │ ALERA_DEVIN_BETA  │\r\n│ 😀 é     │ OK    │ ALERA_DEVIN_OMEGA │";

#[cfg(feature = "terminal-visual-smoke")]
fn verify_grid_pixels(window: &Window, cell: f32, line: f32, split: u8, devin_replay: bool) -> Result<(), String> {
    let image = window.render_to_image().map_err(|error| format!("DirectX readback: {error:#}"))?;
    let (width, height) = image.dimensions();
    let scale = window.scale_factor();
    let magenta = |x: u32, y: u32| {
        let p = image.get_pixel(x, y).0;
        p[0] > 135 && p[2] > 135 && p[1] < 120 && p[0].min(p[2]) > p[1].saturating_add(45)
    };
    // Count continuous vertical border runs, allowing a one-pixel
    // anti-aliasing or fractional-coordinate seam. The two borders must
    // be exactly seven VT cells apart across ALL three mixed-width rows.
    let minimum = ((if devin_replay { 3.0 } else { 4.0 }) * line * scale).floor() as u32 - 3;
    let mut candidates = Vec::new();
    for x in 0..width {
        let mut start = None;
        let mut last = 0;
        for y in 0..height {
            if magenta(x, y) {
                if start.is_none() || y > last + 2 {
                    if let Some(s) = start {
                        if last - s + 1 >= minimum { candidates.push((x, s, last)); }
                    }
                    start = Some(y);
                }
                last = y;
            }
        }
        if let Some(s) = start {
            if last - s + 1 >= minimum { candidates.push((x, s, last)); }
        }
    }
    if devin_replay {
        let mut tables: Vec<(u32, u32)> = Vec::new();
        for &(x, top, bottom) in &candidates {
            let mut measured = vec![x];
            for column in [11, 19, 39] {
                let expected_x = x as f32 + column as f32 * cell * scale;
                let Some(&(other_x, _, _)) = candidates.iter().find(|&&(other_x, other_top, other_bottom)| {
                    (other_x as f32 - expected_x).abs() <= 2.0
                        && top.abs_diff(other_top) <= 2
                        && bottom.abs_diff(other_bottom) <= 2
                }) else { break; };
                measured.push(other_x);
            }
            if measured.len() == 4 && !tables.iter().any(|&(px, py)| px.abs_diff(x) <= 2 && py.abs_diff(top) <= 2) {
                tables.push((x, top));
                println!("DEVIN_GPU_GRID borders={measured:?} y={top}..{bottom} expected_cols=[0,11,19,39]");
            }
        }
        let expected = if split == 0 { 1 } else { 2 };
        println!("DEVIN_GPU_GRID capture={width}x{height} scale={scale:.2} split={split} tables={} expected={expected}", tables.len());
        return if tables.len() == expected { Ok(()) } else {
            Err(format!("expected {expected} captured Devin reply tables, found {}", tables.len()))
        };
    }
    let expected_distance = 7.0 * cell * scale;
    let mut pairs = Vec::new();
    for &(x, top, bottom) in &candidates {
        for &(right, other_top, other_bottom) in &candidates {
            if right > x && ((right - x) as f32 - expected_distance).abs() <= 2.0
                && top.abs_diff(other_top) <= 2 && bottom.abs_diff(other_bottom) <= 2
                && !pairs.iter().any(|&(px, py): &(u32, u32)| px.abs_diff(x) <= 2 && py.abs_diff(top) <= 2) {
                pairs.push((x, top));
                println!("GPU_GRID border_x={x},{right} y={top}..{bottom} expected_distance={expected_distance:.2}");
            }
        }
    }
    let expected = if split == 0 { 1 } else { 2 };
    println!("GPU_GRID capture={width}x{height} scale={scale:.2} split={split} tables={} expected={expected}", pairs.len());
    if pairs.len() != expected {
        return Err(format!("expected {expected} pixel-aligned tables, found {}", pairs.len()));
    }
    Ok(())
}
struct Harness {
    sidebar: f32,
    split: u8, // 0 = single; 1 = horizontal; 2 = vertical.
    observed: Rc<RefCell<[Viewport; 2]>>,
    metrics: Rc<Cell<(f32, f32)>>,
    rows: Vec<StyledRow>,
}

impl Render for Harness {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let font_size = 13.0;
        let appearance = TerminalGridAppearance::default();
        let cell = native_terminal_grid_ui::cell_width(window, "JetBrains Mono", font_size, appearance);
        let height = font_size * 1.3;
        self.metrics.set((cell, height));
        *self.observed.borrow_mut() = [None, None];
        let pane = |slot: usize| {
            let observed = self.observed.clone();
            div()
                .id(("terminal-smoke", slot))
                .relative()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .overflow_x_scroll()
                .overflow_y_scroll()
                .p_3()
                .font_family("JetBrains Mono")
                .text_size(px(font_size))
                .bg(rgb(TERMINAL_DEFAULT_BG))
                .child(native_terminal_grid_ui::viewport_probe(cell, height, appearance, move |size, _| {
                    observed.borrow_mut()[slot] = size;
                }))
                .children(self.rows.iter().cloned().map(|row| {
                    div().h(px(height)).flex_shrink_0().child(native_terminal_grid_ui::row(
                        row, cell, height, font_size, TERMINAL_DEFAULT_BG, false, appearance,
                    ))
                }))
        };
        div().size_full().flex().flex_col()
            .child(div().h(px(40.0)).flex_shrink_0())
            .child(div().flex_1().min_h_0().flex().flex_row()
                .child(div().w(px(self.sidebar)).flex_shrink_0())
                .child(div().flex_1().min_w_0().min_h_0().flex()
                    .when(self.split == 2, |view| view.flex_col())
                    .when(self.split != 2, |view| view.flex_row())
                    .child(pane(0))
                    .when(self.split != 0, |view| view.child(pane(1)))))
    }
}

fn fixture_rows(input: &str, ghostty: bool) -> Vec<StyledRow> {
    if ghostty {
        #[cfg(feature = "ghostty-vt-experiment")]
        {
            use alera_gpui_desktop::{ghostty_projection, ghostty_vt::GhosttyVt};
            use alera_gpui_desktop::terminal_theme::{TerminalTheme, CLASSIC_TERMINAL_THEMES};
            use alera_gpui_desktop::vt_screen::{CursorPresentation, TERMINAL_DEFAULT_FG};
            // Keep the original fixture background for the pixel acceptance.
            let theme = TerminalTheme {
                background: TERMINAL_DEFAULT_BG,
                foreground: TERMINAL_DEFAULT_FG,
                cursor: 0x93c5fd,
                ..CLASSIC_TERMINAL_THEMES[0]
            };
            let mut screen = GhosttyVt::new(40, 160).expect("Ghostty fixture");
            ghostty_projection::apply_theme(&mut screen, &theme).expect("Ghostty theme");
            screen.feed(input.as_bytes());
            let frame = screen.render_frame().expect("Ghostty render state");
            return ghostty_projection::styled_rows(&frame, &theme, CursorPresentation::block(1.0));
        }
        #[cfg(not(feature = "ghostty-vt-experiment"))]
        panic!("--ghostty requires ghostty-vt-experiment");
    }
    let mut screen = VtScreen::new(40, 160);
    screen.feed(input);
    screen.styled_rows()
}

fn main() {
    let ghostty = std::env::args().any(|arg| arg == "--ghostty");
    println!("Terminal fixture backend: {}", if ghostty { "Ghostty" } else { "Alacritty" });
    let devin_replay = std::env::args().any(|arg| arg == "--devin-replay");
    let result = Rc::new(Cell::new(1));
    let exit = result.clone();
    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            let bounds = Bounds::centered(None, size(px(900.0), px(600.0)), cx);
            let (handle, model) = gpui_kit::open_window(
                WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), show: false, focus: false, ..Default::default() },
                cx,
                |_, cx| {
                    let input = if devin_replay {
                        format!("\x1b[38;2;255;0;255m{DEVIN_REPLY}\x1b[0m")
                    } else {
                        "\x1b[38;2;255;0;255m┌──────┐\r\n│ABC   │\r\n│中文AB│\r\n│😀e\u{301}XYZ│\r\n└──────┘\x1b[0m".to_owned()
                    };
                    let rows = fixture_rows(&input, ghostty);
                    if devin_replay {
                        for row in rows.iter().take(3) {
                            let borders: Vec<_> = row.cells.iter().filter(|cell| &row.text[cell.range.clone()] == "│").map(|cell| cell.column).collect();
                            assert_eq!(borders, vec![0, 11, 19, 39]);
                        }
                    }
                    cx.new(|_| Harness {
                        sidebar: 100.0, split: 0,
                        observed: Rc::new(RefCell::new([None, None])),
                        metrics: Rc::new(Cell::new((0.0, 0.0))),
                        rows,
                    })
                },
            ).expect("hidden native terminal window");
            cx.spawn(async move |cx| {
                let mut passed = true;
                for (w, h, sidebar, split) in [
                    (900.0, 600.0, 100.0, 0u8),
                    (900.0, 600.0, 280.0, 0),
                    (1100.0, 700.0, 200.0, 1),
                    (800.0, 520.0, 150.0, 2),
                ] {
                    let update = handle.update(cx, |_, window, cx| {
                        window.resize(size(px(w), px(h)));
                        model.update(cx, |this, cx| {
                            this.sidebar = sidebar;
                            this.split = split;
                            cx.notify();
                        });
                    });
                    if update.is_err() { passed = false; break; }
                    cx.background_executor().timer(Duration::from_millis(220)).await;
                    let checked = handle.update(cx, |_, window, cx| {
                        window.draw(cx).clear(cx);
                        let viewport = window.viewport_size();
                        let this = model.read(cx);
                        let (cell, line) = this.metrics.get();
                        let (width, height) = (
                            (f32::from(viewport.width) - sidebar) / if split == 1 { 2.0 } else { 1.0 },
                            (f32::from(viewport.height) - 40.0) / if split == 2 { 2.0 } else { 1.0 },
                        );
                        let expected = estimate_terminal_viewport_with_cell_metrics(width, height, cell, line);
                        let actual = *this.observed.borrow();
                        println!("split={split} viewport={viewport:?} pane={width}x{height} expected={expected:?} actual={actual:?}");
                        #[cfg(feature = "terminal-visual-smoke")]
                        if let Err(error) = verify_grid_pixels(window, cell, line, split, devin_replay) {
                            eprintln!("FAIL GPU pixel acceptance: {error}");
                            return false;
                        }
                        actual[0] == expected && actual[1] == if split == 0 { None } else { expected }
                    });
                    if !matches!(checked, Ok(true)) { passed = false; break; }
                }
                if passed { println!("PASS native terminal fixed-grid paint and actual viewport auto-fit"); exit.set(0); }
                cx.update(|cx| cx.quit());
            }).detach();
        });
    std::process::exit(result.get());
}
