//! Hidden-window test of what the group chat offers around its messages.
use super::{
    center_tabs::BotChatEvent, chat_smoke::*, rooms::RoomLook, rooms_smoke::sample_page,
    rooms_working::RoomPlace, *,
};
use alera_gpui_desktop::{
    management_bots::BotProfile,
    management_rooms::{read_rooms, RoomPage, RoomState},
};
use std::cell::RefCell;

const BOT: &str = "cccccccc-cccc-4ccc-8ccc-cccccccccccc";

thread_local! {
    static OPENED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// Shows the group chat of all projects with these workers.
fn show_room(panel: &mut NativeManagementPanel, room: Value, cx: &mut Context<NativeManagementPanel>) {
    panel.center = false;
    panel.expanded = true;
    panel.bots.profiles = vec![BotProfile {
        id: BOT.into(),
        name: "Scout".into(),
        ..Default::default()
    }];
    panel.open_room(Some(String::new()), cx);
    take(panel, room, sample_page("running"), cx);
}

/// The answer of the Host to one look.
fn take(
    panel: &mut NativeManagementPanel,
    room: Value,
    page: RoomPage,
    cx: &mut Context<NativeManagementPanel>,
) {
    let rooms = read_rooms(&json!({"rooms":[
        {"projectId":"p","name":"App","lastMessage":{"sequence":4}},
        {"projectId":"q","name":"Site"}]}));
    let look = RoomLook {
        rooms: rooms.unwrap(),
        state: RoomState::read(&json!({"room":room})),
        page: Some(Ok(page)),
    };
    panel.take_rooms(Ok(look), cx);
    cx.notify();
}

fn worker(id: &str, activity: &str) -> Value {
    json!({"id":id,"title":format!("Job {activity}"),"state":"running","projectId":"p",
        "workspaceId":"w","workspaceName":"main","profileName":"Codex","tabId":id,"canBeTold":true,
        "activity":{"state":activity,"since":"2026-12-25T10:00:00Z"}})
}

fn working_step(
    step: usize,
    page: &Entity<NativeManagementPanel>,
    window: &mut Window,
    cx: &mut gpui::App,
) -> Vec<&'static str> {
    let mut failures = Vec::new();
    let mut check = |ok: bool, name: &'static str| {
        if !ok {
            failures.push(name);
        }
    };
    let summary = |panel: &NativeManagementPanel| {
        let parts = panel.working_summary(&panel.room_busy());
        let parts = parts.into_iter().map(|(text, _)| text);
        parts.collect::<Vec<_>>().join(" · ")
    };
    match step {
        0 => {
            cx.subscribe(page, |_, event: &BotChatEvent, _| {
                if let BotChatEvent::OpenWorker { tab, .. } = event {
                    OPENED.with_borrow_mut(|opened| opened.push(tab.clone()));
                }
            })
            .detach();
            page.update(cx, |panel, cx| {
                let room = json!({"workers":[worker("a", "working"), worker("b", "waiting")]});
                show_room(panel, room, cx);
                check(
                    summary(panel) == "1 Working · 1 Waiting for Your Answer",
                    "the line does not count who works",
                );
                let busy = panel.room_busy();
                check(
                    busy[0].waits && busy[0].title == "Job waiting" && !busy[1].waits,
                    "whoever waits is not first",
                );
                panel.rooms.working_open = true;
            });
        }
        1 => page.update(cx, |panel, cx| {
            check(
                OPENED.with_borrow(Vec::is_empty),
                "opening the list left the chat",
            );
            let place = panel.room_busy()[0].place.clone().unwrap();
            check(
                matches!(&place, RoomPlace::Terminal { tab, .. } if tab == "b"),
                "a row leads to another Terminal",
            );
            panel.open_room_place(place, cx);
        }),
        _ => page.update(cx, |panel, cx| {
            check(
                OPENED.with_borrow(|opened| *opened == ["b"]),
                "the Terminal did not open",
            );
            let room = json!({"workers":[worker("a", "working")]});
            take(panel, room, sample_page("running"), cx);
            check(
                summary(panel) == "Codex · Job working · Working",
                "one alone does not say what it does",
            );
            take(panel, json!({"workers":[]}), sample_page("accepted"), cx);
            check(panel.room_working(cx).is_none(), "the line stays without work");
        }),
    }
    window.draw(cx).clear(cx);
    failures
}

#[test]
#[ignore = "requires Windows GPUI; run alone with kit-interaction-smoke"]
fn native_room_working_hidden_window() {
    run_steps("room-working", 3, view("ready"), transcript(), working_step);
}
