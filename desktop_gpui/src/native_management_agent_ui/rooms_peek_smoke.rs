//! Hidden-window test of a message shown above the group chat.
use super::{
    center_tabs::BotChatEvent,
    chat_smoke::*,
    rooms_tools_smoke::{show_room, take, BOT},
    *,
};
use alera_gpui_desktop::management_rooms::RoomPage;
use std::cell::RefCell;

thread_local! {
    static OPENED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

fn work(state: &str, owner: &str) -> Value {
    json!({"id":"a","botId":owner,"acceptedBy":if state == "accepted" { "bot" } else { "" },
        "acceptedEvidence":"Read the change and ran all 42 tests.","title":"Fix the login","state":state,"projectId":"p","workspaceId":"w",
        "workspaceName":"main","profileName":"Codex","tabId":"a","reportMessageId":"done"})
}

fn entry(sequence: i64, id: &str, more: Value) -> Value {
    let mut entry = json!({"sequence":sequence,"id":id,"projectId":"p","author":"bot",
        "authorId":BOT,"authorName":"Scout","createdAt":"2026-12-28T10:00:00Z"});
    for (key, value) in more.as_object().unwrap() {
        entry[key] = value.clone();
    }
    entry
}

/// A question that is not on the page, as the Host tells of it.
fn question(answers: Value) -> RoomPage {
    let open = answers.is_null();
    let item = json!({"question":"Which database fits this project?","options":[
        {"label":"SQLite","description":"One file, nothing to install"},
        {"label":"Postgres","description":"A server of its own"}]});
    RoomPage::read(&json!({"assignments":[],"messages":[entry(2, "ask", json!({
        "text":"Which database fits this project?",
        "question":{"items":[item],"open":open,"answers":answers}}))]}))
    .unwrap()
}

fn report(state: &str, owner: &str) -> RoomPage {
    checked(state, owner, Value::Null)
}

/// The report, with how far the check of the lead is.
fn checked(state: &str, owner: &str, check: Value) -> RoomPage {
    let mut work = work(state, owner);
    work["leadCheck"] = check;
    RoomPage::read(&json!({"assignments":[work],"messages":[entry(3, "done", json!({
        "author":"worker","authorId":"a","authorName":"Codex","event":"reported",
        "assignmentId":"a","text":"**Fixed.** All 42 tests pass.\n\n- The session is renewed.\n- See [the question](alera-message:ask)."}))]}))
    .unwrap()
}

fn chat() -> RoomPage {
    let mut messages = (10..30)
        .map(|n| {
            let text = format!("Step {n} is done.");
            entry(n, &format!("m{n}"), json!({"text":text}))
        })
        .collect::<Vec<_>>();
    messages.push(entry(30, "answer", json!({
        "text":"Two things wait for you: [which database to use](alera-message:ask) and [the login fix](alera-message:done). [The old plan](alera-message:old) is off.",
        "citations":[
            {"messageId":"ask","state":"asks","authorName":"Scout","text":"Which database?"},
            {"messageId":"done","state":"checking","authorName":"Codex","text":"Fix the login"},
            {"messageId":"old","state":"gone"}]})));
    RoomPage::read(&json!({"hasMore":true,"assignments":[],"messages":messages})).unwrap()
}

fn peek_step(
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
            let owner = cx.entity();
            cx.subscribe(&owner, |_, _, event: &BotChatEvent, _| {
                if let BotChatEvent::OpenWorker { tab, .. } = event {
                    OPENED.with_borrow_mut(|opened| opened.push(tab.clone()));
                }
            })
            .detach();
            let room = json!({"workers":[],"features":["ownAnswers"],"showsRelations":true});
            show_room(panel, room.clone(), cx);
            panel.rooms.page = RoomPage::default();
            take(panel, room, chat(), cx);
        }
        // The picture of this step shows the links.
        1 => {
            panel.peek_message("ask", cx);
            check(panel.bot_form_open(), "the message does not open above the chat");
            check(panel.in_room() && panel.rooms.seek.is_none(), "the chat was left");
            panel.take_peek(Ok((Some(question(Value::Null)), None)), cx);
        }
        // The question, open.
        2 => {
            panel.choose_in_room("ask", 0, 0, cx);
            check(
                panel.rooms.choices.get("ask").is_some_and(|chosen| chosen[0].contains(&0)),
                "a choice cannot be made there",
            );
            panel.choose_own_answer("ask", 0, window, cx);
            check(
                panel.rooms.own_answers.contains_key(&("ask".into(), 0)),
                "an own answer cannot be written there",
            );
            panel.leave_own_answer("ask", 0);
            panel.choose_in_room("ask", 0, 1, cx);
        }
        // With a choice.
        3 => {
            panel.send_room_choices("ask", cx);
            check(panel.rooms.busy, "the answer is not sent from there");
            panel.take_peek(Ok((Some(question(json!([[1]]))), None)), cx);
        }
        // Answered. The Host of this test cannot be reached.
        4 => {
            check(panel.rooms.error.is_some(), "nothing says that it was not sent");
            panel.close_peek(cx);
            check(!panel.bot_form_open(), "it does not close");
            panel.peek_message("done", cx);
            panel.take_peek(Ok((Some(report("reported", "user")), None)), cx);
        }
        // Work that waits.
        5 => {
            let page = panel.rooms.page_with("done");
            let message = page.message("done").unwrap().clone();
            check(
                panel.room_actions(&message, true, cx).len() == 2,
                "it cannot be marked as done or opened there",
            );
            // Its Bot checks the same work, so nothing is left for the user.
            panel.take_peek(Ok((Some(report("reported", BOT)), None)), cx);
            check(
                panel.room_actions(&message, true, cx).len() == 1,
                "work of a Bot can be ended by the user",
            );
            check(
                panel.reply_target(&message).is_some_and(|target| target.bot && target.id == BOT),
                "an answer to the result does not go to its Bot",
            );
            // It says that nobody checks it, so the user can ask for that.
            let open = checked("reported", BOT, json!("open"));
            panel.take_peek(Ok((Some(open), None)), cx);
            check(
                panel.room_actions(&message, true, cx).len() == 2,
                "the lead cannot be asked for a check there",
            );
            let asked = checked("reported", BOT, json!("asked"));
            panel.take_peek(Ok((Some(asked), None)), cx);
            check(
                panel.room_actions(&message, true, cx).len() == 1,
                "the lead can be asked twice",
            );
            // From here to what it refers to, and back.
            panel.peek_message("ask", cx);
            panel.take_peek(Ok((Some(question(Value::Null)), None)), cx);
        }
        // Another message in the same place.
        6 => {
            panel.back_to_peek(cx);
            panel.take_peek(Ok((Some(report("accepted", BOT)), None)), cx);
            let message = panel.rooms.page_with("done").message("done").unwrap().clone();
            check(
                panel.room_actions(&message, true, cx).len() == 1,
                "accepted work can be accepted again",
            );
        }
        7 => {
            panel.close_peek(cx);
            panel.peek_message("old", cx);
            panel.take_peek(Ok((None, None)), cx);
        }
        // A message that is gone.
        8 => {
            check(panel.bot_form_open(), "nothing says that it is gone");
            panel.dismiss_bot_form(cx);
            check(!panel.bot_form_open(), "Escape does not close it");
        }
        _ => {}
    });
    page.update(cx, |_, cx| cx.notify());
    window.draw(cx).clear(cx);
    failures
}

#[test]
#[ignore = "requires Windows GPUI; run alone with kit-interaction-smoke"]
fn native_room_peek_hidden_window() {
    run_steps("room-peek", 10, view("ready"), transcript(), peek_step);
}
