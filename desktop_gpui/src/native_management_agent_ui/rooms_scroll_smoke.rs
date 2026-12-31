//! Hidden-window test: what is being read in the group chat stays in place.
use super::{chat_smoke::*, rooms_tools_smoke::*, *};
use alera_gpui_desktop::management_rooms::RoomPage;

const OFFSET: f32 = 14.;

/// Long enough to scroll, with a worker that every fifth message is about.
pub(super) fn page(messages: std::ops::Range<i64>, state: &str) -> RoomPage {
    let messages = messages.map(|n| {
        let text = format!("Message {n}\n\n{}", "It has a few lines.\n\n".repeat(3));
        let mut entry = json!({"sequence":n,"id":format!("m{n}"),"projectId":"p","text":text,
            "createdAt":"2026-12-25T10:00:00Z"});
        let more = match n % 5 {
            0 => json!({"author":"worker","authorName":"Codex","event":"running",
                "assignmentId":format!("a{n}")}),
            1 => json!({"author":"user","authorName":"You"}),
            _ => json!({"author":"bot","authorId":BOT,"authorName":"Scout"}),
        };
        for (key, value) in more.as_object().unwrap() {
            entry[key] = value.clone();
        }
        entry
    });
    let messages = messages.collect::<Vec<_>>();
    let work = messages.iter().filter_map(|message| {
        let id = message["assignmentId"].as_str()?;
        Some(json!({"id":id,"title":"Fix the login","state":state,"projectId":"p",
            "workspaceId":"w","workspaceName":"main","profileName":"Codex","tabId":"t"}))
    });
    let work = work.collect::<Vec<_>>();
    RoomPage::read(&json!({"hasMore":false,"assignments":work,"messages":messages})).unwrap()
}

fn says(lines: usize) -> Value {
    let text = "It goes on.\n\n".repeat(lines);
    json!({"workers":[],"live":[{"botId":BOT,"name":"Scout","text":text}]})
}

fn silent() -> Value {
    json!({"workers":[]})
}

fn scroll_step(
    step: usize,
    page_entity: &Entity<NativeManagementPanel>,
    window: &mut Window,
    cx: &mut gpui::App,
) -> Vec<&'static str> {
    let mut failures = Vec::new();
    page_entity.update(cx, |panel, cx| {
        let rows = panel.rooms.rows.clone();
        let reading = |panel: &NativeManagementPanel| {
            let top = rows.logical_scroll_top();
            let message = panel.rooms.page.messages.get(top.item_ix);
            let id = message.map_or("live", |message| message.id.as_str());
            (id.to_owned(), f32::from(top.offset_in_item))
        };
        let read_at = |item_ix| {
            rows.scroll_to(gpui::ListOffset {
                item_ix,
                offset_in_item: px(OFFSET),
            })
        };
        let mut stays = |panel: &NativeManagementPanel, id: &str, name| {
            let now = reading(panel);
            if now != (id.to_owned(), OFFSET) {
                eprintln!("step {step}: at {now:?} instead of {id} {OFFSET}");
                failures.push(name);
            }
        };
        match step {
            0 => {
                show_room(panel, silent(), cx);
                // Room for the rail, without the list of sessions.
                panel.center = true;
                window.resize(gpui::size(px(1200.), px(760.)));
                panel.rooms.page = RoomPage::default();
                take(panel, silent(), page(11..41, "running"), cx);
            }
            1 => {
                if !rows.is_following_tail() {
                    failures.push("the newest message is not shown at first");
                }
                // The ninth and the tenth message are about work.
                read_at(9);
            }
            2 => {
                stays(panel, "m20", "scrolling up did not work");
                take(panel, silent(), page(11..42, "running"), cx);
            }
            3 => {
                stays(panel, "m20", "a new message moved what is read");
                if panel.room_jump(cx).is_none() || panel.rooms.seen.get() != 40 {
                    failures.push("nothing says that there is something new");
                }
                take(panel, silent(), page(11..42, "reported"), cx);
            }
            4 => {
                stays(panel, "m20", "a change of what is read moved it");
                read_at(11);
            }
            5 => {
                take(panel, silent(), page(11..42, "accepted"), cx);
            }
            6 => {
                stays(panel, "m22", "changes above and below moved what is read");
                let mut older = panel.rooms.page.clone();
                older.add_older(page(1..11, "accepted"));
                panel.show_page(older);
                cx.notify();
            }
            7 => {
                stays(panel, "m22", "older messages moved what is read");
                take(panel, says(40), page(11..42, "accepted"), cx);
            }
            8 => read_at(panel.rooms.page.messages.len()),
            9 => {
                stays(panel, "live", "a growing answer cannot be read");
                take(panel, says(60), page(11..42, "accepted"), cx);
            }
            10 => {
                stays(panel, "live", "an answer that grows moved what is read");
                let mut said = page(11..43, "accepted");
                let text = "It goes on.\n\n".repeat(60);
                let last = said.messages.last_mut().unwrap();
                last.text = text;
                take(panel, silent(), said, cx);
            }
            11 => {
                stays(panel, "m42", "the finished answer moved what is read");
                if panel.room_rail(cx).is_none() {
                    failures.push("no rail beside the messages");
                }
                panel.rooms.reader.follow(&rows);
            }
            12 => take(panel, says(9), page(11..44, "accepted"), cx),
            13 => {
                if rows.is_scrolled_to_end() == Some(false) || !rows.is_following_tail() {
                    failures.push("the end is not followed");
                }
                if panel.room_jump(cx).is_some() || panel.rooms.seen.get() != 43 {
                    failures.push("the end still leads to the end");
                }
                let old = panel.rooms.page.messages.first().unwrap().clone();
                panel.open_message(&old, cx);
            }
            14 => {
                if panel.rooms.stays.borrow().is_none() || rows.is_following_tail() {
                    failures.push("opening an old message did not leave the tail");
                }
                panel.jump_room_to_latest(cx);
                let page = panel.rooms.page.clone();
                panel.show_page(page);
                if panel.rooms.stays.borrow().is_some() || !rows.is_following_tail() {
                    failures.push("jumping to latest did not clear the old message anchor");
                }
            }
            _ => unreachable!("scroll smoke callback exceeded its configured steps"),
        }
        cx.notify();
    });
    window.draw(cx).clear(cx);
    failures
}

#[test]
#[ignore = "requires Windows GPUI; run alone with kit-interaction-smoke"]
fn native_room_scroll_hidden_window() {
    run_steps("room-scroll", 15, view("ready"), transcript(), scroll_step);
}
