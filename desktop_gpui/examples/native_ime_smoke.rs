//! Compare visible Kit Input with the production Terminal IME capture,
//! without Alera Host, PTY, Ghostty or workbench state.
//! Physical input is supplied only by the matching isolated Python driver.
extern crate gpui_kit as gpui;
#[path = "../src/win_ime.rs"]
#[allow(dead_code)]
mod win_ime;
#[path = "../src/native_ui_language.rs"]
mod native_ui_language;
#[path = "../src/quick_open_ui.rs"]
#[allow(dead_code)]
mod quick_open_ui;

use gpui::{div, prelude::*, px, size, App, Bounds, Context, Entity, EntityInputHandler,
    Focusable, FocusHandle, Render, Window, WindowBounds, WindowOptions};
use gpui_kit::component::input::{Input, InputState};
use quick_open_ui::QuickOpenInput;
use std::time::Duration;

#[derive(Clone)]
enum FixtureInput {
    Kit(Entity<InputState>),
    Capture(Entity<QuickOpenInput>),
}

impl FixtureInput {
    fn focus(&self, cx: &App) -> FocusHandle {
        match self {
            Self::Kit(input) => input.read(cx).focus_handle(cx),
            Self::Capture(input) => input.read(cx).focus_handle(cx),
        }
    }

    fn snapshot(&self, window: &mut Window, cx: &mut App, committed: &mut String)
        -> (bool, &'static str, usize, bool)
    {
        let (marked, value) = match self {
            Self::Kit(input) => {
                let marked = input.update(cx, |state, cx|
                    EntityInputHandler::marked_text_range(state, window, cx).is_some());
                (marked, input.read(cx).value().to_string())
            }
            Self::Capture(input) => {
                for text in input.update(cx, |input, _| input.take_terminal_committed()) {
                    committed.push_str(&text);
                }
                let input = input.read(cx);
                (input.composing(), format!("{}{}", committed, input.query()))
            }
        };
        (marked, win_ime::terminal_ime_text_shape(&value),
         value.chars().count(), value == "\u{4f60}")
    }
}

struct Harness {
    input: FixtureInput,
    parent_focus: Option<FocusHandle>,
}

impl Render for Harness {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let input = match &self.input {
            FixtureInput::Kit(input) => Input::new(input).w_full().into_any_element(),
            FixtureInput::Capture(input) => input.clone().into_any_element(),
        };
        let input = if let Some(parent) = &self.parent_focus {
            div().id("fixture-terminal-parent").track_focus(parent)
                .key_context("AleraGpuiTerminalRaw").relative()
                .size_full().overflow_hidden()
                .on_mouse_down(gpui::MouseButton::Left, cx.listener(|this, _, window, cx| {
                    window.focus(&this.input.focus(cx), cx);
                }))
                .on_mouse_up(gpui::MouseButton::Left, cx.listener(|this, _, window, cx| {
                    window.focus(&this.input.focus(cx), cx);
                }))
                .child(div().absolute().left(px(24.)).top(px(24.))
                    .w(px(1.)).h(px(1.)).child(input))
                .child(div().size_full().bg(gpui::rgb(0x11e789)))
                .into_any_element()
        } else {
            input
        };
        div().size_full().p(px(24.)).flex().flex_col().gap(px(12.))
            .child("Isolated GPUI native IME fixture").child(input)
    }
}

fn main() {
    let mode = std::env::args().nth(3).unwrap_or_else(|| "kit".to_owned());
    if !cfg!(windows)
        || std::env::args().nth(1).as_deref() != Some("--isolated-native-ime-smoke")
        || !matches!(mode.as_str(), "kit" | "capture" | "capture-late" | "capture-nested")
        || std::env::args().nth(2) != std::env::var("ALERA_GPUI_ISOLATED_INPUT_MARKER").ok()
        || std::env::var_os("ALERA_GPUI_ISOLATED_INPUT_MARKER").is_none()
        || std::env::var_os("ALERA_GPUI_TSF_TRACE").is_none()
    {
        eprintln!("GPUI_IME_FIXTURE_REFUSED");
        std::process::exit(2);
    }
    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            let bounds = Bounds::centered(None, size(px(720.), px(400.)), cx);
            let (handle, model) = gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    show: true,
                    focus: true,
                    ..Default::default()
                },
                cx,
                |window, cx| {
                    let input = if mode == "kit" {
                        FixtureInput::Kit(cx.new(|cx| InputState::new(window, cx)
                            .placeholder("Disposable input")))
                    } else {
                        FixtureInput::Capture(cx.new(QuickOpenInput::terminal))
                    };
                    let parent_focus = if mode == "capture-nested" {
                        let parent = cx.focus_handle();
                        window.focus(&parent, cx);
                        Some(parent)
                    } else {
                        None
                    };
                    if mode != "capture-late" && mode != "capture-nested" {
                        window.focus(&input.focus(cx), cx);
                    }
                    cx.new(|_| Harness { input, parent_focus })
                },
            ).expect("create standalone native IME fixture");
            cx.spawn(async move |cx| {
                let mut ready = false;
                let mut native_ticks = 0u8;
                let mut parent_ready = false;
                let mut previous = None;
                let mut committed = String::new();
                for tick in 0..600 {
                    cx.background_executor().timer(Duration::from_millis(50)).await;
                    let state = handle.update(cx, |_, window, cx| {
                        let input = model.read(cx).input.clone();
                        if mode == "capture-nested" && !parent_ready
                            && window.is_window_active()
                            && model.read(cx).parent_focus.as_ref()
                                .is_some_and(|focus| focus.is_focused(window))
                        {
                            println!("GPUI_IME_PARENT_READY");
                            parent_ready = true;
                        }
                        if mode == "capture-late" && tick == 10 && window.is_window_active() {
                            window.focus(&input.focus(cx), cx);
                            return None;
                        }
                        let focused = window.is_window_active()
                            && input.focus(cx).is_focused(window);
                        if !focused {
                            native_ticks = 0;
                            return None;
                        }
                        if !ready {
                            // Logical focus can precede IMM reassociation by a
                            // frame. Require consecutive native-mode samples.
                            if !win_ime::focused_native_text_mode() {
                                native_ticks = 0;
                                return None;
                            }
                            native_ticks = native_ticks.saturating_add(1);
                            if native_ticks < 3 { return None; }
                            win_ime::install_isolated_message_trace();
                            win_ime::trace_focused_profile("preedit");
                            win_ime::trace_isolated_context();
                            println!("GPUI_IME_READY native=true");
                            ready = true;
                        }
                        Some(input.snapshot(window, cx, &mut committed))
                    });
                    match state {
                        Ok(Some(snapshot)) if previous != Some(snapshot) => {
                            println!("GPUI_IME_STATE marked={} class={} chars={} exact={}",
                                     snapshot.0, snapshot.1, snapshot.2, snapshot.3);
                            previous = Some(snapshot);
                        }
                        Ok(None) if ready => {
                            eprintln!("GPUI_IME_FOCUS_LOST");
                            break;
                        }
                        Ok(_) => {}
                        Err(_) => break,
                    }
                }
                let _ = cx.update(|cx| cx.quit());
            }).detach();
        });
}
