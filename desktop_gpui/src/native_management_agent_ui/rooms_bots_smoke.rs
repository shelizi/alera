//! Hidden-window test: other Bots that work for the lead in the group chat.
use super::{chat_smoke::*, rooms_smoke::sample_page, rooms_tools_smoke::*, *};
use alera_gpui_desktop::{management_bot_work, management_rooms::{RoomPage, RoomTarget}};

fn bot_work(id: &str, name: &str, state: &str, more: Value) -> Value {
    let mut work = json!({"id":id,"title":"Sort the open issues","botId":BOT,"workerBotId":id,
        "state":state,"projectId":"p","workspaceId":"","workspaceName":"","profileName":name,
        "tabId":null,"canBeTold":true,"canClose":false,"canReopen":false,"activity":null,
        "updatedAt":"2026-12-29T10:00:00Z"});
    for (key, value) in more.as_object().unwrap() {
        work[key] = value.clone();
    }
    work
}

fn working() -> Value {
    json!({"activity":{"state":"working","since":"2026-12-29T10:00:00Z"}})
}

/// What the lead gave out, and the report of one of them.
fn given() -> RoomPage {
    let say = |sequence: u64, more: Value| {
        let mut message = json!({"sequence":sequence,"id":format!("b{sequence}"),"projectId":"p",
            "createdAt":"2026-12-29T10:00:00Z"});
        for (key, value) in more.as_object().unwrap() {
            message[key] = value.clone();
        }
        message
    };
    let to = |id: &str, name: &str| json!({"kind":"assignment","id":id,"name":name});
    RoomPage::read(&json!({"hasMore":false,
        "chats":[{"projectId":"","botId":"one","chatId":"chat-one"}],
        "assignments":[bot_work("one", "Issues", "running", working()),
            bot_work("two", "Writer", "reported", json!({"title":"Draft the notes","report":"The notes are ready."}))],
        "messages":[
            say(1, json!({"author":"user","authorName":"You","text":"Prepare the release."})),
            say(2, json!({"author":"bot","authorId":BOT,"authorName":"Scout","assignmentId":"one",
                "text":"Sort the open issues by what blocks the release.","target":to("one", "Issues"),
                "delivery":"delivered"})),
            say(3, json!({"author":"worker","authorId":"two","authorName":"Writer","assignmentId":"two",
                "event":"reported","text":"The notes are ready."})),
            say(4, json!({"author":"user","authorName":"You","text":"Only those of this week",
                "target":to("one", "Issues"),"delivery":"queued"}))]}))
    .unwrap()
}

/// A message for two Bots, one of which has answered.
/// Two reports of the lead's work. The first is checked as `check` says.
fn reported(check: &str) -> Value {
    let one = json!({"leadCheck":check,"title":"Open dropped files","workerBotId":null,
        "reportMessageId":"r1"});
    let two = json!({"leadCheck":"checking","title":"Draft the notes","workerBotId":null,
        "reportMessageId":"r2"});
    json!([bot_work("one", "Codex", "reported", one), bot_work("two", "Claude", "reported", two)])
}

fn reports(check: &str) -> RoomPage {
    let told = |sequence: u64, id: &str, name: &str, text: &str| {
        json!({"sequence":sequence,"id":format!("r{sequence}"),"projectId":"p",
            "createdAt":"2026-12-29T10:00:00Z","author":"worker","authorId":id,"authorName":name,
            "event":"reported","assignmentId":id,"text":text})
    };
    RoomPage::read(&json!({"hasMore":false,
        "assignments":reported(check),
        "messages":[told(1, "one", "Codex", "Files open when they are dropped. All tests pass."),
            told(2, "two", "Claude", "The notes are ready.")]}))
    .unwrap()
}

fn asked_two() -> RoomPage {
    let to = |id: &str, name: &str, delivery: &str| {
        json!({"kind":"bot","id":id,"name":name,"delivery":delivery,"problem":null,"recall":null})
    };
    RoomPage::read(&json!({"hasMore":false,"chats":[],"assignments":[],"messages":[
        {"sequence":1,"id":"a","projectId":"p","author":"user","authorName":"You",
            "createdAt":"2026-12-29T10:00:00Z","text":"Can the release go out today?",
            "target":{"kind":"bot","id":"issues","name":"Issues"},"delivery":"answered",
            "targets":[to("issues", "Issues", "answered"), to("writer", "Writer", "answering")]},
        {"sequence":3,"id":"c","projectId":"p","author":"bot","authorId":"issues",
            "authorName":"Issues","createdAt":"2026-12-29T10:01:00Z","replyTo":"a",
            "quote":{"authorName":"You","text":"Can the release go out today?"},
            "text":"Yes. No open issue blocks it."}]}))
    .unwrap()
}

fn bots_step(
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
    page.update(cx, |panel, cx| match step {
        0 => {
            let one = bot_work("one", "Issues", "running", working());
            let room = json!({"workers":[one],"features":["board","close","stopAnswer"]});
            show_room(panel, room.clone(), cx);
            take(panel, room, given(), cx);
            panel.rooms.working_open = true;
            let busy = panel.room_busy();
            check(
                busy.len() == 1
                    && busy[0].place == Some(rooms_working::RoomPlace::Chat("chat-one".into())),
                "the Bot does not lead to its chat",
            );
            // Stop and Open, but nothing to close.
            check(panel.work_buttons("t", &busy[0], cx).len() == 2, "the buttons are wrong");
            let last = panel.rooms.page.messages.last().unwrap().clone();
            // Open Chat and Cancel: a Bot is never interrupted for a message.
            check(panel.room_actions(&last, false, cx).len() == 2, "a Bot can be interrupted");
        }
        // The picture of this step shows the messages and the list.
        1 => {
            panel.show_room_panel(rooms_board::RoomPanel::Board, cx);
            let board = json!({"assignments":[
                bot_work("three", "Tests", "preparing", json!({"title":"Look at the slow tests"})),
                bot_work("one", "Issues", "running", working()),
                bot_work("two", "Writer", "reported", json!({"title":"Draft the notes",
                    "report":"The notes are ready."}))]});
            let items = management_bot_work::read_board(&board).unwrap();
            check(panel.take_board(Ok(items)), "the board is not taken");
        }
        // The picture of this step shows the board.
        2 => {
            panel.show_room_panel(rooms_board::RoomPanel::Messages, cx);
            take(panel, json!({"workers":[]}), sample_page("running"), cx);
            check(panel.room_busy().is_empty(), "an older Host shows a Bot at work");
        }
        3 => {
            let room = json!({"workers":[],"features":["severalBots","recall"]});
            show_room(panel, room.clone(), cx);
            take(panel, room, asked_two(), cx);
            panel.rooms.working_open = true;
            let names: Vec<_> = panel.room_busy().into_iter().map(|one| one.name).collect();
            check(names == ["Writer"], "not the one Bot that still answers");
            let message = panel.rooms.page.messages[0].clone();
            let labels = panel.room_actions(&message, false, cx).len();
            check(labels == 1, "it cannot be taken back once for all");
            let bot = |id: &str, name: &str| RoomTarget {
                bot: true,
                id: id.into(),
                name: name.into(),
            };
            panel.rooms.target = Some(bot("issues", "Issues"));
            panel.rooms.also_to = vec![bot("writer", "Writer")];
            check(!panel.goes_to_lead(), "it seems to go to the lead");
        }
        // The picture of this step shows two answers and two recipients.
        4 => {
            panel.drop_recipient("issues", cx);
            let left: Vec<_> = panel.recipients().map(|to| to.name.clone()).collect();
            check(left == ["Writer"], "the wrong recipient is left");
            panel.clear_recipient();
            check(panel.recipients().next().is_none(), "a recipient stays");
            let room = json!({"workers":reported("open")});
            show_room(panel, room.clone(), cx);
            take(panel, room, reports("open"), cx);
            check(panel.room_reports().len() == 2, "a report is not in the list");
            panel.rooms.working_open = true;
        }
        // The picture of this step shows a button on the card and in the list.
        5 => {
            let message = panel.rooms.page.messages[0].clone();
            check(panel.room_actions(&message, false, cx).len() == 1, "the lead cannot be asked");
            take(panel, json!({"workers":reported("asked")}), reports("asked"), cx);
            let message = panel.rooms.page.messages[0].clone();
            check(panel.room_actions(&message, false, cx).is_empty(), "it can be asked twice");
            let reports = panel.room_reports();
            let now: Vec<_> = reports.iter().map(|(item, _)| item.is_being_checked()).collect();
            check(now.iter().filter(|now| **now).count() == 1, "not the one that is checked");
        }
        // The picture of this step shows that the first one waits for the lead.
        _ => {}
    });
    page.update(cx, |_, cx| cx.notify());
    window.draw(cx).clear(cx);
    failures
}

#[test]
#[ignore = "requires Windows GPUI; run alone with kit-interaction-smoke"]
fn native_room_bots_hidden_window() {
    run_steps("room-bots", 7, view("ready"), transcript(), bots_step);
}
