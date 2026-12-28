//! Hidden-window test: what is on screen in the group chat never goes away
//! only to come back, and nothing is drawn again while nothing changed.
use super::{chat_smoke::*, rooms_scroll_smoke::page, rooms_tools_smoke::*, *};
use alera_gpui_desktop::management_rooms::RoomMessage;

fn says(text: &str, tool: &str) -> Value {
    json!({"workers":[],"live":[{"botId":BOT,"name":"Scout","text":text,"tool":tool}]})
}

fn answered(text: &str) -> alera_gpui_desktop::management_rooms::RoomPage {
    let mut page = page(1..5, "accepted");
    let message = json!({"sequence":5,"id":"m5","projectId":"p","author":"bot","authorId":BOT,
        "authorName":"Scout","text":text,"createdAt":"2026-12-25T10:00:00Z"});
    page.messages.push(RoomMessage::read(&message).unwrap());
    page
}

fn steady_step(
    step: usize,
    page_entity: &Entity<NativeManagementPanel>,
    window: &mut Window,
    cx: &mut gpui::App,
) -> Vec<&'static str> {
    const WORDS: &str = "I look at the login.";
    let mut failures = Vec::new();
    let drawn = page_entity.read(cx).motion.lists.get();
    page_entity.update(cx, |panel, cx| {
        let said = |panel: &NativeManagementPanel| {
            let live = panel.rooms.live.iter().filter(|(said, _)| said.text == WORDS);
            let stored = panel.rooms.page.messages.iter().filter(|m| m.text == WORDS);
            live.count() + stored.count()
        };
        let mut check = |ok: bool, name| {
            if !ok {
                failures.push(name);
            }
        };
        match step {
            0 => {
                show_room(panel, says(WORDS, ""), cx);
                panel.center = true;
                take(panel, says(WORDS, ""), page(1..5, "accepted"), cx);
                check(said(panel) == 1, "the words are not shown");
            }
            1 => {
                // The Host dropped the words, and the message is not there yet.
                take(panel, says("", "Read"), page(1..5, "accepted"), cx);
                check(said(panel) == 1, "the words went away before their message came");
                take(panel, json!({"workers":[]}), page(1..5, "accepted"), cx);
                check(said(panel) == 1, "the words went away with the end of the turn");
            }
            2 => {
                take(panel, json!({"workers":[]}), answered(WORDS), cx);
                check(said(panel) == 1, "the message does not take the place of the words");
                // Read in the other order, it would be there twice.
                take(panel, says(WORDS, ""), answered(WORDS), cx);
                check(said(panel) == 1, "the words are shown twice");
                take(panel, json!({"workers":[]}), answered(WORDS), cx);
            }
            3 => {
                let open = panel.rooms.open.clone();
                panel.open_room(None, cx);
                panel.open_room(open, cx);
                check(!panel.rooms.page.messages.is_empty(), "coming back starts empty");
                check(!panel.room_place_is_open(), "coming back shows nothing at first");
            }
            4 => {
                take(panel, json!({"workers":[]}), answered(WORDS), cx);
                panel.open_room(Some("q".into()), cx);
                check(panel.rooms.page.messages.is_empty(), "a project shows another one");
                panel.open_room(Some(String::new()), cx);
                check(said(panel) == 1, "the filter forgot what was shown");
                take(panel, json!({"workers":[]}), answered(WORDS), cx);
            }
            _ => {}
        }
        if step < 5 {
            cx.notify();
        }
    });
    window.draw(cx).clear(cx);
    if step == 1 {
        capture(window, "room-steady");
    }
    if step == 5 && page_entity.read(cx).motion.lists.get() != drawn {
        failures.push("the messages were drawn again although nothing changed");
    }
    failures
}

#[test]
#[ignore = "requires Windows GPUI; run alone with kit-interaction-smoke"]
fn native_room_steady_hidden_window() {
    run_steps("room-steady", 6, view("ready"), transcript(), steady_step);
}
