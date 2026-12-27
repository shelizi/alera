//! Hidden-window test: the panel moves to a second window and back with its
//! message, and only one of them has a composer.
use super::{chat_smoke::*, *};
use std::cell::RefCell;

thread_local! {
    static SECOND: RefCell<Option<gpui::AnyWindowHandle>> = const { RefCell::new(None) };
}

struct Second(Entity<NativeManagementPanel>);
impl Render for Second {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.0.clone())
    }
}

fn in_second<T: 'static>(
    cx: &mut gpui::App,
    action: impl FnOnce(&mut Window, &mut gpui::App) -> T + 'static,
) -> T {
    let window = SECOND.with_borrow(|window| window.unwrap());
    window.update(cx, |_, window, cx| action(window, cx)).unwrap()
}

fn floating_step(
    step: usize,
    page: &Entity<NativeManagementPanel>,
    window: &mut Window,
    cx: &mut gpui::App,
) -> Vec<&'static str> {
    let mut failures = Vec::new();
    let mut check = |ok: bool, name| {
        if !ok {
            failures.push(name);
        }
    };
    let text = |page: &Entity<NativeManagementPanel>, cx: &gpui::App| {
        page.read(cx).local[CHAT].draft.read(cx).query().to_owned()
    };
    let key = |key: &'static str| gpui::Keystroke::parse(key).unwrap();
    match step {
        0 => page.update(cx, |panel, cx| {
            panel.center = false;
            panel.type_next();
            cx.notify();
        }),
        1 => {
            window.dispatch_keystroke(key("a"), cx);
        }
        2 => {
            check(text(page, cx) == "a", "typing in the main window does nothing");
            page.update(cx, |panel, cx| {
                panel.floating = true;
                panel.type_next();
                cx.notify();
            });
            let bounds = Bounds::centered(None, size(px(420.), px(720.)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                show: false,
                focus: false,
                ..Default::default()
            };
            let shown = page.clone();
            let opened = gpui_kit::open_window(options, cx, |_, cx| cx.new(|_| Second(shown)));
            SECOND.set(Some(opened.unwrap().0.into()));
        }
        3 => {
            in_second(cx, |window, cx| {
                window.draw(cx).clear(cx);
                capture(window, "floating-second");
            });
            check(text(page, cx) == "a", "the message was lost on the way out");
            in_second(cx, |window, cx| {
                window.draw(cx).clear(cx);
                window.dispatch_keystroke(gpui::Keystroke::parse("b").unwrap(), cx);
            });
        }
        4 => {
            check(text(page, cx) == "ab", "the message does not go on in the window");
            page.update(cx, |panel, cx| {
                panel.floating = false;
                panel.type_next();
                cx.notify();
            });
            in_second(cx, |window, _| window.remove_window());
        }
        5 => {
            window.dispatch_keystroke(key("c"), cx);
        }
        _ => check(text(page, cx) == "abc", "the message does not go on in the main window"),
    }
    // The main window never draws the panel while it floats.
    if !page.read(cx).floating {
        window.draw(cx).clear(cx);
    }
    failures
}

#[test]
#[ignore = "requires Windows GPUI; run alone with kit-interaction-smoke"]
fn native_floating_panel_hidden_window() {
    run_steps("floating", 7, view("ready"), transcript(), floating_step);
}
