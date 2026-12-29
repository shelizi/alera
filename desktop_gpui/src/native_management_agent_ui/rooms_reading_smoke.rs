//! Hidden-window test: the group chat goes on where it was left, and what
//! came in the meantime is new until someone has seen it.
use super::{chat_smoke::*, rooms_board::RoomPanel, rooms_scroll_smoke::page, rooms_tools_smoke::*, *};

fn read(sequence: i64, unread: u64) -> Value {
    json!({"workers":[],"readSequence":sequence,"unread":unread,"features":["board"]})
}

/// Every fifth message after the first is one of the user.
fn reading_step(
    step: usize,
    page_entity: &Entity<NativeManagementPanel>,
    window: &mut Window,
    cx: &mut gpui::App,
) -> Vec<&'static str> {
    let mut failures = Vec::new();
    page_entity.update(cx, |panel, cx| {
        let top = |panel: &NativeManagementPanel| {
            let top = panel.rooms.rows.logical_scroll_top();
            let message = panel.rooms.page.messages.get(top.item_ix);
            (
                message.map_or(0, |message| message.sequence),
                f32::from(top.offset_in_item),
            )
        };
        let mut wrong = Vec::new();
        // How far below a message the view ends.
        let below = |panel: &NativeManagementPanel, sequence| {
            let rows = &panel.rooms.rows;
            let mut messages = panel.rooms.page.messages.iter();
            let row = messages.position(|message| message.sequence == sequence);
            let row = row.and_then(|row| rows.bounds_for_item(row));
            row.map_or(f32::NAN, |row| {
                f32::from(rows.viewport_bounds().bottom() - row.bottom()).round()
            })
        };
        let mut last_seen = |panel: &NativeManagementPanel, sequence, name| {
            let now = below(panel, sequence);
            if now != rooms_reading::NEWS_IN_VIEW {
                eprintln!("step {step}: {now} px below message {sequence}");
                wrong.push(name);
            }
        };
        let everything = Some(String::new());
        match step {
            0 => {
                show_room(panel, read(0, 0), cx);
                panel.center = true;
                window.resize(gpui::size(px(1200.), px(760.)));
                panel.open_room(None, cx);
                // As if it was never opened before.
                panel.rooms.source = Default::default();
                panel.open_room(everything, cx);
                if !panel.room_place_is_open() {
                    failures.push("something is shown before its place is known");
                }
                take(panel, read(30, 8), page(1..41, "accepted"), cx);
            }
            1 => {
                last_seen(panel, 31, "does not open at the last message that was seen");
                if panel.rooms.reading.unread_from.as_deref() != Some("m32") {
                    failures.push("no line above the first new message");
                }
                if panel.room_jump(cx).is_none() {
                    failures.push("nothing leads to the end");
                }
                take(panel, read(30, 8), page(1..41, "accepted"), cx);
                if !(30..=32).contains(&panel.rooms.reading.seen("")) {
                    failures.push("more or less than what was on screen counts as read");
                }
                panel.rooms.reader.follow(&panel.rooms.rows);
            }
            2 => {
                take(panel, read(30, 8), page(1..41, "accepted"), cx);
                if panel.rooms.reading.seen("") != 40 {
                    failures.push("the end does not count as read");
                }
                panel.open_room(None, cx);
                panel.open_room(everything, cx);
                take(panel, read(40, 1), page(11..43, "accepted"), cx);
            }
            3 => {
                last_seen(panel, 40, "new messages move what was seen last");
                take(panel, read(42, 0), page(11..43, "accepted"), cx);
                let messages = &mut panel.rooms.page.messages.iter();
                let item_ix = messages.position(|message| message.sequence == 20).unwrap();
                panel.rooms.rows.scroll_to(gpui::ListOffset {
                    item_ix,
                    offset_in_item: px(14.),
                });
            }
            4 => {
                if top(panel) != (20, 14.) {
                    failures.push("scrolling up did not work");
                }
                panel.open_room(None, cx);
                panel.open_room(everything, cx);
                take(panel, read(42, 15), page(11..61, "accepted"), cx);
            }
            5 => {
                if top(panel) != (20, 14.) {
                    failures.push("does not come back to where it was read");
                }
                if panel.room_jump(cx).is_none() || panel.rooms.reading.seen("") > 42 {
                    failures.push("what is below counts as read");
                }
                panel.rooms.reader.follow(&panel.rooms.rows);
            }
            6 => {
                // The dock closes and opens again.
                panel.open = false;
                panel.watch_room();
                panel.open = true;
                panel.watch_room();
                take(panel, read(60, 24), page(11..91, "accepted"), cx);
            }
            7 => {
                last_seen(panel, 60, "an opened dock does not go on where it was closed");
                panel.rooms.reader.follow(&panel.rooms.rows);
            }
            8 => {
                panel.rooms.panel = RoomPanel::Board;
                panel.watch_room();
                take(panel, read(90, 24), page(11..121, "accepted"), cx);
                if panel.rooms.reading.seen("") > 90 {
                    failures.push("covered messages count as read");
                }
                panel.rooms.panel = RoomPanel::Messages;
            }
            _ => last_seen(panel, 90, "the board moved the messages"),
        }
        failures.extend(wrong);
        cx.notify();
    });
    // The place is found within a few frames.
    for _ in 0..6 {
        window.draw(cx).clear(cx);
    }
    if step == 0 {
        capture(window, "room-unread");
    }
    failures
}

#[test]
#[ignore = "requires Windows GPUI; run alone with kit-interaction-smoke"]
fn native_room_reading_hidden_window() {
    run_steps("room-reading", 10, view("ready"), transcript(), reading_step);
}
