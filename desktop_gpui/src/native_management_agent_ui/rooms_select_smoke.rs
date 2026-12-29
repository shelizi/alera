//! Hidden-window test: words of the group chat are marked with the mouse and
//! copied with the keyboard, wherever the chat is shown.
use super::{chat_smoke::*, rooms_tools_smoke::*, selectable_text::{DRAWN, MARKED}, *};
use alera_gpui_desktop::management_rooms::RoomPage;
use gpui::{
    point, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    PlatformInput, Point,
};
use gpui_kit::base::{input::Copy, TextSelection};
use std::cell::RefCell;

thread_local! {
    static SECOND: RefCell<Option<gpui::AnyWindowHandle>> = const { RefCell::new(None) };
}

const WORDS: [&str; 4] =
    ["mine alone here", "answer alone here", "code alone here", "report alone here"];

struct Second(Entity<NativeManagementPanel>);
impl Render for Second {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.0.clone())
    }
}

/// What the user wrote, an answer with code, and the report of a work.
fn words(more: i64) -> RoomPage {
    let entry = |n: i64, text: &str, more: Value| {
        let mut entry = json!({"sequence":n,"id":format!("w{n}"),"projectId":"p","text":text,
            "createdAt":"2026-12-25T10:00:00Z"});
        for (key, value) in more.as_object().unwrap() {
            entry[key] = value.clone();
        }
        entry
    };
    let bot = || json!({"author":"bot","authorId":BOT,"authorName":"Scout"});
    let mut messages = vec![
        entry(1, "mine alone here", json!({"author":"user","authorName":"You"})),
        entry(2, "answer `alone` here\n\n```\ncode alone here\n```\n\n[yours](alera-message:w1) is there", bot()),
        entry(3, "report alone here", json!({"author":"worker","authorName":"Codex",
            "event":"reported","assignmentId":"a3"})),
    ];
    messages.extend((4..4 + more).map(|n| entry(n, &format!("later {n}"), bot())));
    let work = json!([{"id":"a3","title":"Fix the login","state":"reported","projectId":"p",
        "workspaceId":"w","workspaceName":"main","profileName":"Codex","tabId":"t"}]);
    RoomPage::read(&json!({"hasMore":false,"assignments":work,"messages":messages})).unwrap()
}

fn silent() -> Value {
    json!({"workers":[]})
}

fn draw(window: &mut Window, cx: &mut gpui::App) {
    window.draw(cx).clear(cx);
}

fn pointer(at: Point<Pixels>, down: bool) -> [PlatformInput; 2] {
    let (button, modifiers) = (MouseButton::Left, Modifiers::default());
    let go = PlatformInput::MouseMove(MouseMoveEvent {
        position: at,
        pressed_button: (!down).then_some(button),
        modifiers,
    });
    let act = match down {
        true => PlatformInput::MouseDown(MouseDownEvent {
            button,
            position: at,
            modifiers,
            click_count: 1,
            first_mouse: false,
        }),
        false => PlatformInput::MouseUp(MouseUpEvent {
            button,
            position: at,
            modifiers,
            click_count: 1,
        }),
    };
    [go, act]
}

/// Whether the ground behind the code, the second word, is blue.
#[cfg(feature = "terminal-visual-smoke")]
fn code_is_marked(place: gpui::Bounds<Pixels>, window: &Window) -> bool {
    let image = window.render_to_image().expect("read the hidden window back");
    let scale = window.scale_factor();
    let x = f32::from(place.left() + px(62.)) * scale;
    let y = f32::from(place.top() + px(2.)) * scale;
    let [red, _, blue, _] = image.get_pixel(x as u32, y as u32).0;
    blue > red.saturating_add(60)
}

/// Marks each text while messages arrive, then copies it.
fn copies(
    name: &'static str,
    page: &Entity<NativeManagementPanel>,
    window: &mut Window,
    cx: &mut gpui::App,
) -> Vec<&'static str> {
    let mut failures = Vec::new();
    DRAWN.with_borrow_mut(HashMap::clear);
    window.refresh();
    draw(window, cx);
    draw(window, cx);
    for (index, wanted) in WORDS.into_iter().enumerate() {
        let Some(place) = DRAWN.with_borrow(|drawn| drawn.get(wanted).copied()) else {
            eprintln!("{name}: {wanted:?} is not on screen");
            failures.push("words are not on screen");
            continue;
        };
        let middle = place.top() + px(8.);
        let (start, end) = (point(place.left() + px(1.), middle), place.right() - px(1.));
        // Writing was going on in the composer, which keeps Ctrl+C to itself.
        page.update(cx, |panel, cx| {
            let draft = panel.room_draft().unwrap().clone();
            draft.update(cx, |input, cx| input.focus_native_form(window, cx));
        });
        for event in pointer(start, true) {
            window.dispatch_event(event, cx);
            draw(window, cx);
        }
        for part in [0.5, 1.] {
            let at = point(start.x + (end - start.x) * part, start.y);
            window.dispatch_event(pointer(at, false)[0].clone(), cx);
            draw(window, cx);
        }
        window.dispatch_event(pointer(point(end, start.y), false)[1].clone(), cx);
        draw(window, cx);
        let shown = MARKED.with_borrow(|marked| marked.get(wanted).cloned());
        if shown.as_ref().is_none_or(|shown| shown.len() + 1 < wanted.len()) {
            eprintln!("{name}: {wanted:?} looks marked at {shown:?}");
            failures.push("nothing shows what is marked");
        }
        // The Host answers the next look, and the panel is drawn again.
        page.update(cx, |panel, cx| take(panel, silent(), words(0), cx));
        draw(window, cx);
        if index == 1 {
            capture(window, &format!("room-select-{name}"));
            #[cfg(feature = "terminal-visual-smoke")]
            if !code_is_marked(place, window) {
                failures.push("the ground of code hides that it is marked");
            }
        }
        // Pressing the keys would write to the clipboard of whoever runs this.
        // The window copies what is marked as long as no field has the keys.
        let marked = TextSelection::selected_text(window, cx);
        let here = page.read(cx).chat_focus.is_focused(window);
        if marked != wanted || !here || !window.is_action_available(&Copy, cx) {
            eprintln!("{name}: {wanted:?} marked {marked:?}, keys go to the chat: {here}");
            failures.push("words cannot be marked and copied");
        }
    }
    failures
}

/// A click on the words of a link shows its message above the chat, marking
/// them does not.
fn link_opens(
    page: &Entity<NativeManagementPanel>,
    window: &mut Window,
    cx: &mut gpui::App,
) -> bool {
    const LINK: &str = "yours is there";
    let Some(place) = DRAWN.with_borrow(|drawn| drawn.get(LINK).copied()) else {
        let drawn = DRAWN.with_borrow(|drawn| drawn.keys().cloned().collect::<Vec<_>>());
        eprintln!("links: not on screen, only {drawn:?}");
        return false;
    };
    let start = point(place.left() + px(6.), place.top() + px(8.));
    let mut goes = |to: Point<Pixels>, cx: &mut gpui::App| {
        let events = pointer(start, true).into_iter().chain(pointer(to, false));
        for event in events {
            window.dispatch_event(event, cx);
            draw(window, cx);
        }
        page.update(cx, |panel, _| {
            panel.rooms.peek.take().map(|peek| peek.id().to_owned())
        })
    };
    let dragged = goes(point(start.x + px(12.), start.y), cx);
    let clicked = goes(start, cx);
    eprintln!("links: {dragged:?} {clicked:?}");
    dragged.is_none() && clicked.as_deref() == Some("w1")
}

fn select_step(
    step: usize,
    page: &Entity<NativeManagementPanel>,
    window: &mut Window,
    cx: &mut gpui::App,
) -> Vec<&'static str> {
    let mut failures = Vec::new();
    match step {
        0 => page.update(cx, |panel, cx| {
            show_room(panel, silent(), cx);
            panel.center = true;
            panel.type_next();
            take(panel, silent(), words(0), cx);
        }),
        1 => failures = copies("tab", page, window, cx),
        2 => page.update(cx, |panel, cx| {
            panel.center = false;
            panel.expanded = true;
            panel.type_next();
            cx.notify();
        }),
        3 => {
            failures = copies("dock", page, window, cx);
            if !link_opens(page, window, cx) {
                failures.push("a link does not show its message");
            }
        }
        4 => {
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
            let opened: gpui::AnyWindowHandle = opened.unwrap().0.into();
            // A hidden window only learns its size this way.
            let _ = opened.update(cx, |_, window, _| window.resize(size(px(420.), px(700.))));
            SECOND.set(Some(opened));
        }
        _ => {
            let second = SECOND.with_borrow(|window| window.unwrap());
            let page = page.clone();
            let found = second.update(cx, |_, window, cx| copies("window", &page, window, cx));
            failures = found.unwrap();
        }
    }
    if !page.read(cx).floating {
        draw(window, cx);
    }
    failures
}

#[test]
#[ignore = "requires Windows GPUI; run alone with kit-interaction-smoke"]
fn native_room_select_hidden_window() {
    run_steps("room-select", 6, view("ready"), transcript(), select_step);
}
