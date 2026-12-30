//! Hidden-window tests: nothing moves what someone reads, and a chat goes on
//! at the message that was seen last, with what is new below it.
use super::{
    chat_smoke::*, rooms_reading::NEWS_IN_VIEW, rooms_scroll_smoke::page, rooms_tools_smoke::*, *,
};

fn lines(count: usize) -> String {
    "It has a few lines.\n\n".repeat(count)
}

fn talk(count: u64) -> Vec<ManagementMessage> {
    let kind = |n| if n % 2 == 1 { "You" } else { "Agent" };
    (1..=count).map(|n| message(n, kind(n), &lines(3))).collect()
}

/// What the Host answered to one look, up to its end.
fn arrive(
    panel: &mut NativeManagementPanel,
    messages: Vec<ManagementMessage>,
    cx: &mut Context<NativeManagementPanel>,
) {
    panel.watch_chat(cx);
    panel.messages = std::sync::Arc::new(messages);
    panel.sync_markdown(cx);
    // No reveal letter by letter.
    panel.local.get_mut(CHAT).unwrap().chat.reveal.reset();
    panel.settle_chat();
    panel.find_chat_place(cx);
    cx.notify();
}

fn wheel(list: &gpui::ListState, by: f32, window: &mut Window, cx: &mut gpui::App) {
    let event = gpui::ScrollEvent {
        position: list.viewport_bounds().center(),
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(by))),
        ..Default::default()
    };
    window.dispatch_event(gpui::PlatformInput::Scroll(event), cx);
}

/// The top and the bottom of a row, seen from the end of the view.
fn row(panel: &NativeManagementPanel, cursor: u64) -> Option<(f32, f32)> {
    let local = &panel.local[CHAT];
    let key = format!(":{cursor}");
    let row = local.history_rows.iter().position(|row| row.key.ends_with(&key))?;
    let row = local.history_list.bounds_for_item(row)?;
    let end = local.history_list.viewport_bounds().bottom();
    Some((f32::from(end - row.top()).round(), f32::from(end - row.bottom()).round()))
}

fn chat_step(
    step: usize,
    entity: &Entity<NativeManagementPanel>,
    window: &mut Window,
    cx: &mut gpui::App,
) -> Vec<&'static str> {
    thread_local!(static BEFORE: std::cell::Cell<Option<(f32, f32)>> = const { std::cell::Cell::new(None) });
    let mut failures = Vec::new();
    let mut check = |ok: bool, name| {
        if !ok {
            failures.push(name);
        }
    };
    let list = entity.read(cx).local.get(CHAT).map(|local| local.history_list.clone());
    if let Some(list) = list {
        if step == 5 {
            wheel(&list, -5000., window, cx);
        }
    }
    entity.update(cx, |panel, cx| {
        let last_seen = |panel: &NativeManagementPanel, cursor| {
            let local = &panel.local[CHAT];
            if local.history_list.is_following_tail() {
                // GPUI uses item_count as its end anchor, so bounds for rows
                // before that anchor are unavailable while the tail is followed.
                let newest = local
                    .history_rows
                    .iter()
                    .position(|row| row.key.ends_with(&format!(":{cursor}")));
                let footer = local.history_rows.len().checked_sub(1);
                return newest.zip(footer).is_some_and(|(newest, footer)| {
                    newest + 1 == footer
                        && local.history_list.logical_scroll_top().item_ix
                            == local.history_list.item_count()
                });
            }
            let bottom = row(panel, cursor).map(|row| row.1);
            // The end of the list has a little space of its own.
            let there = bottom.is_some_and(|px| (NEWS_IN_VIEW..NEWS_IN_VIEW + 20.).contains(&px));
            if !there {
                eprintln!("step {step}: {bottom:?} px below message {cursor}");
            }
            there
        };
        let unread = |panel: &NativeManagementPanel, cursor: u64| {
            let from = panel.local[CHAT].chat.seen.unread_from.as_deref();
            from == Some(&format!("{GENERATION}:{cursor}"))
        };
        let ended = |panel: &NativeManagementPanel, cx: &mut Context<NativeManagementPanel>| {
            let list = &panel.local[CHAT].history_list;
            list.is_following_tail() && panel.jump_button(CHAT, cx).is_none()
        };
        match step {
            0 => {
                check(ended(panel, cx), "a chat does not start at its end");
                // Another tab is shown.
                panel.set_page_open(false, cx);
            }
            1 => {
                panel.set_page_open(true, cx);
                arrive(panel, talk(36), cx);
            }
            2 => {
                check(last_seen(panel, 30), "coming back does not go on at the last seen");
                check(unread(panel, 31), "no line above what is new");
                check(panel.chat_news(CHAT), "nothing tells about what is new");
                check(!ended(panel, cx), "coming back jumps to the end");
                BEFORE.set(row(panel, 30));
                arrive(panel, talk(40), cx);
            }
            3 => {
                check(row(panel, 30) == BEFORE.get(), "new messages move what is read");
                // Another chat, whose messages push these out of the memory.
                panel.select_with_policy(Some("other".into()), true, cx);
                panel.select_with_policy(Some(CHAT.into()), true, cx);
                panel.fresh = true;
                panel.set_view(view("ready"));
                arrive(panel, talk(44), cx);
            }
            4 => {
                let now = row(panel, 30);
                if now != BEFORE.get() {
                    eprintln!("step {step}: at {now:?} instead of {:?}", BEFORE.get());
                }
                check(now == BEFORE.get(), "another chat moved what is read");
            }
            5 => {}
            6 => {
                check(ended(panel, cx), "scrolling to the end does not follow it");
                BEFORE.set(None);
            }
            7 => {
                check(!ended(panel, cx), "scrolling up a little does not leave the end");
                // The end comes into view because the last message shrinks.
                let mut messages = talk(44);
                messages[43].text = "Short.".into();
                arrive(panel, messages, cx);
            }
            8 => {
                BEFORE.set(row(panel, 43));
                let mut messages = talk(50);
                messages[43].text = "Short.".into();
                arrive(panel, messages, cx);
            }
            9 => {
                let now = row(panel, 43);
                if now != BEFORE.get() {
                    eprintln!("step {step}: at {now:?} instead of {:?}", BEFORE.get());
                }
                check(now.is_some() && now == BEFORE.get(), "the end is followed again by itself");
                // Exercise the same state change as the visible jump button.
                panel.follow = true;
            }
            10 => {
                check(ended(panel, cx), "the button does not lead to the end");
                check(
                    last_seen(panel, 50),
                    "jumping to latest leaves the newest message off screen",
                );
                panel.set_page_open(false, cx);
                panel.set_page_open(true, cx);
                let messages = panel.messages.to_vec();
                arrive(panel, messages, cx);
            }
            _ => {
                check(ended(panel, cx), "without anything new it is not at the end");
                check(
                    panel.local[CHAT].chat.seen.unread_from.is_none(),
                    "a line although nothing is new",
                );
            }
        }
        cx.notify();
    });
    if step == 6 {
        let list = entity.read(cx).local[CHAT].history_list.clone();
        wheel(&list, 40., window, cx);
    }
    for _ in 0..6 {
        window.draw(cx).clear(cx);
    }
    if step == 1 {
        capture(window, "chat-place");
    }
    failures
}

#[test]
#[ignore = "requires Windows GPUI; run alone with kit-interaction-smoke"]
fn native_chat_place_hidden_window() {
    run_steps("chat-place", 12, view("ready"), talk(30), chat_step);
}

/// A message whose last lines are at the top grows, and nothing below moves.
fn cut_step(
    step: usize,
    entity: &Entity<NativeManagementPanel>,
    window: &mut Window,
    cx: &mut gpui::App,
) -> Vec<&'static str> {
    const AT: usize = 14;
    const REST: f32 = 30.;
    let mut failures = Vec::new();
    let silent = json!({"workers":[]});
    entity.update(cx, |panel, cx| {
        let rows = panel.rooms.rows.clone();
        let next = || {
            let next = rows.bounds_for_item(AT + 1)?;
            Some(f32::from(next.top() - rows.viewport_bounds().top()).round())
        };
        match step {
            0 => {
                show_room(panel, silent.clone(), cx);
                panel.center = true;
                take(panel, silent, page(1..41, "accepted"), cx);
            }
            1 => rows.scroll_to(gpui::ListOffset {
                item_ix: AT + 1,
                offset_in_item: px(-REST),
            }),
            2 => {
                rows.scroll_by(px(-1.));
                rows.scroll_by(px(1.));
                let mut changed = page(1..41, "accepted");
                changed.messages[AT].text += &lines(4);
                take(panel, silent, changed, cx);
            }
            _ => {
                if next() != Some(REST) {
                    eprintln!("step {step}: at {:?} instead of {REST}", next());
                    failures.push("the end of a message above moved what is read");
                }
                if step == 3 {
                    take(panel, silent, page(1..41, "accepted"), cx);
                }
            }
        }
        cx.notify();
    });
    for _ in 0..4 {
        window.draw(cx).clear(cx);
    }
    failures
}

#[test]
#[ignore = "requires Windows GPUI; run alone with kit-interaction-smoke"]
fn native_room_cut_hidden_window() {
    run_steps("room-cut", 5, view("ready"), transcript(), cut_step);
}
