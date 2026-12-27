//! Hidden-window test: the floating panel keeps the pointer to itself.
use super::*;
use crate::native_project_sidebar_ui::SidebarPathDrag;
use gpui::{
    point, size, Bounds, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    PlatformInput, ScrollDelta, ScrollEvent, WindowBounds, WindowOptions,
};
use std::{cell::RefCell, rc::Rc};

type Log = Rc<RefCell<Vec<&'static str>>>;

struct Dragged;
impl Render for Dragged {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

struct Root {
    dock: Entity<NativeManagementPanel>,
    seen: Log,
}
impl Render for Root {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let log = |name: &'static str| {
            let seen = self.seen.clone();
            move || seen.borrow_mut().push(name)
        };
        let (click, right, wheel) = (log("click"), log("right"), log("wheel"));
        let (hover, moved, drop) = (log("hover"), log("move"), log("drop"));
        let drag = SidebarPathDrag {
            path: PathBuf::from("C:\\repo"),
            generation: 0,
            place: None,
        };
        div()
            .size_full()
            .relative()
            .child(
                div()
                    .id("file-behind")
                    .size_full()
                    .on_click(move |_, _, _| click())
                    .on_mouse_down(MouseButton::Right, move |_, _, _| right())
                    .on_scroll(move |_, _, _| wheel())
                    .on_mouse_move(move |_, _, _| moved())
                    .on_hover(move |inside, _, _| {
                        if *inside {
                            hover()
                        }
                    })
                    .on_drag(drag, |_, _, _, cx| cx.new(|_| Dragged))
                    .on_drop(move |_: &SidebarPathDrag, _, _| drop()),
            )
            .child(self.dock.clone())
    }
}

#[test]
#[ignore = "requires Windows GPUI; run alone with kit-interaction-smoke"]
fn native_management_dock_pointer_hidden_window() {
    const CHAT: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
    let runtime = tempfile::tempdir().unwrap();
    let bridge = RuntimeCliBridge::new(
        runtime.path().join("intentionally-missing-cli.exe"),
        runtime.path().to_owned(),
    );
    let failures = Rc::new(RefCell::new(vec!["The window was not checked".to_owned()]));
    let report = failures.clone();
    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            crate::native_ui_theme::install_alera_dark_theme(cx);
            let bounds = Bounds::centered(None, size(px(620.), px(620.)), cx);
            let seen = Log::default();
            let log = seen.clone();
            let (handle, root) = gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    show: false,
                    focus: false,
                    ..Default::default()
                },
                cx,
                move |_, cx| {
                    let view = json!({
                        "record":{"id":CHAT,"title":"Chat","provider":"codex","archived":false,"mcpEnabled":false},
                        "live":{"phase":"stopped"}
                    });
                    let relay = bridge.management_relay();
                    let dock = cx.new(|cx| {
                        let mut panel =
                            NativeManagementPanel::new_inner(relay, UiLocale::English, false, cx);
                        panel.select_with_policy(Some(CHAT.into()), true, cx);
                        panel.open = true;
                        panel.fresh = true;
                        panel.sessions = vec![view.clone()];
                        panel.set_view(view);
                        panel
                    });
                    cx.new(|_| Root { dock, seen: log })
                },
            )
            .expect("create hidden dock window");
            // A hidden window only learns its size this way.
            handle
                .update(cx, |_, window, _| window.resize(size(px(620.), px(600.))))
                .expect("resize hidden dock window");
            cx.spawn(async move |cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(200))
                    .await;
                let result = handle
                    .update(cx, |_, window, cx| {
                        let dock = root.read(cx).dock.clone();
                        let mut failures = Vec::new();
                        let viewport = window.viewport_size();
                        let height =
                            520_f32.min(f32::from(viewport.height) - STATUS_BAR_HEIGHT - 20.);
                        let top = viewport.height - px(STATUS_BAR_HEIGHT + 8. + height);
                        let outside = point(px(60.), viewport.height / 2.);
                        let inside = viewport.width - px(208.);
                        let places = [
                            ("header", point(inside, top + px(18.))),
                            ("chat", point(inside, top + px(height / 2.))),
                            ("edge", point(viewport.width - px(12.), top + px(height / 2.))),
                        ];
                        let mut send = |event: PlatformInput, window: &mut Window, cx: &mut App| {
                            window.dispatch_event(event, cx);
                            window.draw(cx).clear(cx);
                        };
                        let press = |position, button| {
                            PlatformInput::MouseDown(MouseDownEvent {
                                button,
                                position,
                                modifiers: Modifiers::default(),
                                click_count: 1,
                                first_mouse: false,
                            })
                        };
                        let release = |position, button| {
                            PlatformInput::MouseUp(MouseUpEvent {
                                button,
                                position,
                                modifiers: Modifiers::default(),
                                click_count: 1,
                            })
                        };
                        let go = |position, pressed_button| {
                            PlatformInput::MouseMove(MouseMoveEvent {
                                position,
                                pressed_button,
                                modifiers: Modifiers::default(),
                            })
                        };
                        let left = MouseButton::Left;
                        let mut use_pointer = |at, window: &mut Window, cx: &mut App| {
                            send(go(at, None), window, cx);
                            send(press(at, left), window, cx);
                            send(release(at, left), window, cx);
                            send(press(at, MouseButton::Right), window, cx);
                            send(release(at, MouseButton::Right), window, cx);
                            send(
                                PlatformInput::Scroll(ScrollEvent {
                                    position: at,
                                    delta: ScrollDelta::Pixels(point(px(0.), px(-40.))),
                                    ..Default::default()
                                }),
                                window,
                                cx,
                            );
                        };
                        window.draw(cx).clear(cx);
                        // The file itself does react.
                        use_pointer(outside, window, cx);
                        for name in ["hover", "move", "click", "right", "wheel"] {
                            if !seen.borrow().contains(&name) {
                                failures.push(format!("the file never got: {name}"));
                            }
                        }
                        for (place, at) in places {
                            seen.borrow_mut().clear();
                            use_pointer(at, window, cx);
                            if !seen.borrow().is_empty() {
                                failures.push(format!("{place} let through {:?}", seen.borrow()));
                            }
                        }

                        // A path that is dropped on the panel only goes to its composer.
                        let composer = point(inside, viewport.height - px(STATUS_BAR_HEIGHT + 70.));
                        for (target, behind) in [(composer, false), (outside, true)] {
                            window.dispatch_event(go(outside, None), cx);
                            window.dispatch_event(press(outside, left), cx);
                            for step in 1..5 {
                                let step = step as f32 / 4.;
                                let at = point(
                                    outside.x + (target.x - outside.x) * step + px(20. * (1. - step)),
                                    outside.y + (target.y - outside.y) * step,
                                );
                                window.dispatch_event(go(at, Some(left)), cx);
                                window.draw(cx).clear(cx);
                            }
                            seen.borrow_mut().clear();
                            window.dispatch_event(release(target, left), cx);
                            window.draw(cx).clear(cx);
                            if seen.borrow().contains(&"drop") != behind {
                                failures.push(format!("drop behind the panel, wanted {behind}"));
                            }
                        }
                        let draft = dock.read(cx).local[CHAT].draft.clone();
                        if !draft.read(cx).query().contains("C:\\repo") {
                            failures.push("the composer did not take the path".into());
                        }

                        // Its own buttons still work.
                        let close = point(viewport.width - px(24.), top + px(18.));
                        window.dispatch_event(go(close, None), cx);
                        window.dispatch_event(press(close, left), cx);
                        window.dispatch_event(release(close, left), cx);
                        if dock.read(cx).open {
                            failures.push("the panel cannot be closed".into());
                        }
                        failures
                    })
                    .expect("check hidden dock");
                *report.borrow_mut() = result;
                let _ = cx.update(|cx| cx.quit());
            })
            .detach();
        });
    assert_eq!(*failures.borrow(), Vec::<String>::new());
}
