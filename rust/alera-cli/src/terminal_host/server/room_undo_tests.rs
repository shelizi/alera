use super::super::bot_worker_dispatch_tests::Fixture;
use super::super::bot_worker_tracking_tests::{hook, working};
use super::super::room_delivery::ROOM_GENERATION;
use super::super::room_delivery_tests::{
    add_phone, answer, call, from_phone, let_phone, page, post, prompts, room, state,
};
use super::super::room_undo::RECALL;
use alera_core::runtime::{
    BotAssignmentAccepter, BotAssignmentEvent, ManagementMobileAccess, RoomDelivery,
};
use chrono::{TimeDelta, Utc};
use serde_json::{json, Value};
use std::time::Duration;

fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}

fn to_bot(fixture: &Fixture) -> Value {
    json!({"target":{"kind":"bot","id":fixture.bot},"undo":true})
}

async fn later(fixture: &mut Fixture) {
    let now = Utc::now() + TimeDelta::milliseconds(3100);
    fixture.actor.handle_room_tick(now).await;
}

async fn recall(fixture: &mut Fixture, message: &Value) -> Result<Value, String> {
    let request = json!({"messageId":message["id"]});
    let answer = call(fixture, "recallRoomMessage", request).await?;
    fixture.actor.handle_room_tick(Utc::now()).await;
    Ok(answer["message"].clone())
}

async fn shown(fixture: &mut Fixture, message: &Value) -> Value {
    let all = call(fixture, "roomMessages", json!({})).await.unwrap();
    let all = all["messages"].as_array().unwrap().clone();
    all.into_iter()
        .find(|item| item["id"] == message["id"])
        .unwrap()
}

/// The Terminal took what was typed for `id`.
async fn typed(fixture: &mut Fixture, id: &str, error: Option<String>) {
    let instance = fixture.actor.sessions["recipient"].instance_id();
    let actor = &mut fixture.actor;
    // The writer gives this back before it confirms.
    actor.agent_presence.revoke_management_input("recipient");
    actor
        .finish_management_agent_message("recipient", instance, ROOM_GENERATION, id, error)
        .await;
}

#[tokio::test]
async fn a_message_waits_for_an_undo_and_leaves_in_order() {
    let mut fixture = room().await;
    let bot = to_bot(&fixture);
    let first = post(&mut fixture, "One", bot.clone()).await.unwrap();
    assert!(first["heldUntil"].is_string());
    assert_eq!(state(&fixture, &first).await, Some(RoomDelivery::Queued));
    // It waits for the end of the hold and does not look every second.
    assert!(fixture.actor.rooms.keeps_host);
    assert!(fixture.actor.rooms.next_look.unwrap() > Duration::from_secs(1));
    // One without a hold still comes after it.
    let plain = json!({"target":{"kind":"bot","id":fixture.bot}});
    let second = post(&mut fixture, "Two", plain).await.unwrap();
    assert!(second.get("heldUntil").is_none());
    assert_eq!(state(&fixture, &second).await, Some(RoomDelivery::Queued));
    assert!(prompts(&fixture).is_empty());

    later(&mut fixture).await;
    assert_eq!(state(&fixture, &first).await, Some(RoomDelivery::Answering));
    assert_eq!(state(&fixture, &second).await, Some(RoomDelivery::Queued));
    assert!(shown(&mut fixture, &first).await.get("heldUntil").is_none());
    // Too late for an undo, and it says so.
    let undo = json!({"messageId":first["id"]});
    let error = call(&mut fixture, "cancelRoomMessage", undo)
        .await
        .unwrap_err();
    assert!(error.contains("no longer in that state"));
    assert_eq!(state(&fixture, &first).await, Some(RoomDelivery::Answering));
}

#[tokio::test]
async fn an_undone_message_never_leaves() {
    let mut fixture = room().await;
    let bot = to_bot(&fixture);
    let sent = post(&mut fixture, "Oops", bot.clone()).await.unwrap();
    let undo = json!({"messageId":sent["id"]});
    let undone = call(&mut fixture, "cancelRoomMessage", undo).await.unwrap();
    assert_eq!(undone["message"]["delivery"], "cancelled");
    later(&mut fixture).await;
    assert!(prompts(&fixture).is_empty());
    assert!(!fixture.actor.rooms.keeps_host);

    // Taking it back that early is the same.
    let sent = post(&mut fixture, "Oops", bot.clone()).await.unwrap();
    let taken = recall(&mut fixture, &sent).await.unwrap();
    assert_eq!(taken["delivery"], "cancelled");
    assert!(taken.get("recall").is_none());

    // Sending it now ends the wait.
    let sent = post(&mut fixture, "Go", bot).await.unwrap();
    let now = json!({"messageId":sent["id"]});
    let now = call(&mut fixture, "sendRoomMessageNow", now).await.unwrap();
    assert!(now["message"].get("heldUntil").is_none());
    fixture.actor.handle_room_tick(Utc::now()).await;
    assert_eq!(state(&fixture, &sent).await, Some(RoomDelivery::Answering));
}

#[tokio::test]
async fn only_what_can_wait_is_held() {
    let mut fixture = room().await;
    let state = call(&mut fixture, "rooms", json!({})).await.unwrap();
    assert_eq!(state["room"]["undoSeconds"], 3);
    let note = post(&mut fixture, "Note", json!({"note":true,"undo":true}))
        .await
        .unwrap();
    assert!(note.get("heldUntil").is_none() && note["delivery"].is_null());
    let error = recall(&mut fixture, &note).await.unwrap_err();
    assert!(error.contains("your own message to an Agent"), "{error}");

    let bot = to_bot(&fixture);
    let command = post(&mut fixture, "/compact", bot.clone()).await.unwrap();
    assert!(command.get("heldUntil").is_none());
    call(&mut fixture, "setRoomUndo", json!({"enabled":false}))
        .await
        .unwrap();
    let state = call(&mut fixture, "rooms", json!({})).await.unwrap();
    assert_eq!(state["room"]["undoSeconds"], 0);
    let plain = post(&mut fixture, "Hi", bot.clone()).await.unwrap();
    assert!(plain.get("heldUntil").is_none());
    call(&mut fixture, "setRoomUndo", json!({"enabled":true}))
        .await
        .unwrap();
    let held = post(&mut fixture, "Hi", bot).await.unwrap();
    assert!(held["heldUntil"].is_string());
}

#[tokio::test]
async fn a_new_host_delivers_what_was_held_and_repeats_no_recall() {
    let native = id();
    let mut fixture = working("claude").await;
    hook(&mut fixture, "claude", &native, "UserPromptSubmit", "").await;
    fixture.actor.rooms.enabled = true;
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    let mut input = session.capture_test_input();
    let worker = json!({"target":{"kind":"assignment","id":"assignment"},"undo":true});
    let sent = post(&mut fixture, "Add a test", worker).await.unwrap();
    assert!(input().is_none());
    sqlx::query("UPDATE roomHolds SET until='2020-01-01T00:00:00.000Z'")
        .execute(fixture.actor.runtime_store.pool())
        .await
        .unwrap();
    fixture.actor.start_rooms().await;
    assert_eq!(state(&fixture, &sent).await, Some(RoomDelivery::Sending));
    assert!(input().is_some());
    typed(&mut fixture, sent["id"].as_str().unwrap(), None).await;

    recall(&mut fixture, &sent).await.unwrap();
    assert!(input().is_some());
    assert_eq!(shown(&mut fixture, &sent).await["recall"], "requested");
    // The Host ends before the Terminal confirmed it.
    fixture.actor.start_rooms().await;
    assert_eq!(shown(&mut fixture, &sent).await["recall"], "failed");
    assert!(input().is_none());
}

#[tokio::test]
async fn a_worker_is_asked_once_to_ignore_a_message() {
    let native = id();
    let mut fixture = working("claude").await;
    hook(&mut fixture, "claude", &native, "UserPromptSubmit", "").await;
    fixture.actor.rooms.enabled = true;
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    let mut input = session.capture_test_input();
    let worker = json!({"target":{"kind":"assignment","id":"assignment"}});
    let long = format!("Add a test\n{}", "x".repeat(400));
    let sent = post(&mut fixture, &long, worker).await.unwrap();
    let message = sent["id"].as_str().unwrap().to_owned();
    input().unwrap();
    // It is on its way, so the recall waits for it.
    let asked = recall(&mut fixture, &sent).await.unwrap();
    assert_eq!(
        (&asked["recall"], &asked["delivery"]),
        (&json!("requested"), &json!("sending"))
    );
    assert!(input().is_none());
    typed(&mut fixture, &message, None).await;

    // Its approval prompt must not get the text.
    hook(&mut fixture, "claude", &native, "PermissionRequest", "").await;
    fixture.actor.handle_room_tick(Utc::now()).await;
    assert!(input().is_none());
    assert_eq!(shown(&mut fixture, &sent).await["recall"], "requested");
    hook(&mut fixture, "claude", &native, "PostToolUse", "").await;
    fixture.actor.handle_room_tick(Utc::now()).await;
    let (text, _) = input().unwrap();
    let text = String::from_utf8(text).unwrap();
    assert!(
        text.contains("> Add a test\n") && text.contains("ignore it"),
        "{text}"
    );
    // The first 200 characters of it.
    assert!(text.contains(&"x".repeat(189)) && !text.contains(&"x".repeat(190)));

    let of_recall = format!("{RECALL}{message}");
    typed(&mut fixture, &of_recall, None).await;
    fixture.actor.handle_room_tick(Utc::now()).await;
    let now = shown(&mut fixture, &sent).await;
    assert_eq!(
        (&now["recall"], &now["delivery"]),
        (&json!("delivered"), &json!("delivered"))
    );
    let again = recall(&mut fixture, &sent).await.unwrap_err();
    assert!(again.contains("already asked"), "{again}");
    assert!(input().is_none());

    // No message, no work and no state came from it.
    let page = page(&mut fixture).await;
    let mine = page["messages"].as_array().unwrap().iter();
    assert_eq!(mine.filter(|item| item["author"] == "user").count(), 1);
    assert_eq!(page["assignments"].as_array().unwrap().len(), 1);
    assert_eq!(page["assignments"][0]["state"], "running");
    let store = fixture.actor.runtime_store.clone();
    assert!(store
        .user_messages_since_told("assignment")
        .await
        .unwrap()
        .is_empty());
    let asked = store.bot_requirements("assignment").await.unwrap();
    assert!(asked.last().unwrap().taken_back);

    // The report answers the message that was taken back.
    hook(
        &mut fixture,
        "claude",
        &native,
        "Stop",
        "I changed nothing.",
    )
    .await;
    let page = self::page(&mut fixture).await;
    let last = page["messages"].as_array().unwrap().last().unwrap();
    assert_eq!(
        (&last["text"], &last["replyTo"]),
        (&json!("I changed nothing."), &sent["id"])
    );
}

#[tokio::test]
async fn an_unsure_recall_is_not_repeated_and_a_reported_work_stays_reported() {
    let native = id();
    let mut fixture = working("claude").await;
    fixture.actor.rooms.enabled = true;
    hook(&mut fixture, "claude", &native, "UserPromptSubmit", "").await;
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    let mut input = session.capture_test_input();
    let worker = json!({"target":{"kind":"assignment","id":"assignment"}});
    let sent = post(&mut fixture, "Add a test", worker).await.unwrap();
    let message = sent["id"].as_str().unwrap().to_owned();
    input().unwrap();
    typed(&mut fixture, &message, None).await;
    hook(&mut fixture, "claude", &native, "Stop", "Added").await;

    recall(&mut fixture, &sent).await.unwrap();
    input().unwrap();
    let page = page(&mut fixture).await;
    assert_eq!(page["assignments"][0]["state"], "reported");
    let broken = Some("The write failed.".to_owned());
    typed(&mut fixture, &format!("{RECALL}{message}"), broken).await;
    fixture.actor.handle_room_tick(Utc::now()).await;
    assert_eq!(shown(&mut fixture, &sent).await["recall"], "failed");
    assert_eq!(state(&fixture, &sent).await, Some(RoomDelivery::Answered));
    assert!(input().is_none());
}

/// The Terminal of accepted work is still open.
#[tokio::test]
async fn work_accepted_while_a_recall_is_typed_does_not_make_it_unsure() {
    let native = id();
    let mut fixture = working("claude").await;
    fixture.actor.rooms.enabled = true;
    hook(&mut fixture, "claude", &native, "UserPromptSubmit", "").await;
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    let mut input = session.capture_test_input();
    let worker = json!({"target":{"kind":"assignment","id":"assignment"}});
    let sent = post(&mut fixture, "Add a test", worker).await.unwrap();
    let message = sent["id"].as_str().unwrap().to_owned();
    input().unwrap();
    typed(&mut fixture, &message, None).await;
    hook(&mut fixture, "claude", &native, "Stop", "Added").await;
    recall(&mut fixture, &sent).await.unwrap();
    input().unwrap();

    let accepted = BotAssignmentEvent::Accepted {
        by: BotAssignmentAccepter::User,
        evidence: "Seen".into(),
    };
    let store = fixture.actor.runtime_store.clone();
    store
        .advance_bot_assignment("assignment", accepted, Utc::now())
        .await
        .unwrap();
    fixture.actor.handle_room_tick(Utc::now()).await;
    typed(&mut fixture, &format!("{RECALL}{message}"), None).await;
    assert_eq!(shown(&mut fixture, &sent).await["recall"], "delivered");
}

#[tokio::test]
async fn a_bot_hears_of_a_recall_while_it_works_and_after_its_answer() {
    let mut fixture = room().await;
    let bot = json!({"target":{"kind":"bot","id":fixture.bot}});
    let first = post(&mut fixture, "Do it", bot.clone()).await.unwrap();
    // This program takes nothing before its turn ends.
    recall(&mut fixture, &first).await.unwrap();
    assert_eq!(shown(&mut fixture, &first).await["recall"], "requested");
    assert_eq!(prompts(&fixture).len(), 1);
    let next = post(&mut fixture, "Something else", bot.clone())
        .await
        .unwrap();
    answer(&mut fixture, 1, Some("room"), "Done.").await;
    // The recall goes before what was written later.
    let told = prompts(&fixture);
    assert_eq!(told.len(), 2);
    assert_eq!(told[1]["message"], first["id"]);
    let text = told[1]["text"].as_str().unwrap();
    assert!(
        text.contains("> Do it\n") && text.contains("ignore it"),
        "{text}"
    );
    let now = shown(&mut fixture, &first).await;
    assert_eq!(
        (&now["recall"], &now["delivery"]),
        (&json!("delivered"), &json!("answering"))
    );
    assert_eq!(state(&fixture, &next).await, Some(RoomDelivery::Queued));
    answer(&mut fixture, 4, Some("room"), "I changed one file.").await;
    assert_eq!(state(&fixture, &first).await, Some(RoomDelivery::Answered));
    assert_eq!(state(&fixture, &next).await, Some(RoomDelivery::Answering));
    let all = page(&mut fixture).await["messages"].clone();
    let all = all.as_array().unwrap();
    assert_eq!(
        all.iter().filter(|item| item["author"] == "user").count(),
        2
    );
    let last = all.last().unwrap();
    assert_eq!(
        (&last["text"], &last["replyTo"]),
        (&json!("I changed one file."), &first["id"])
    );

    // Claude Code and Codex hear it within the running turn.
    let generation = fixture.generation.clone();
    fixture
        .actor
        .management_agent
        .test_connect_native(&generation);
    recall(&mut fixture, &next).await.unwrap();
    assert_eq!(shown(&mut fixture, &next).await["recall"], "delivered");
    fixture.actor.management_agent.test_join(&generation);
    let told = prompts(&fixture);
    let joined = told.last().unwrap();
    assert_eq!(
        (&joined["joined"], &joined["message"]),
        (&json!(true), &next["id"])
    );

    // Only what the user wrote can be taken back.
    assert!(recall(&mut fixture, last).await.is_err());
    assert!(recall(&mut fixture, &json!({"id":id()})).await.is_err());
}

#[tokio::test]
async fn a_phone_takes_back_only_as_far_as_the_desktop_allows() {
    let mut fixture = room().await;
    add_phone(&mut fixture).await;
    for (access, allowed) in [
        (ManagementMobileAccess::Disabled, false),
        (ManagementMobileAccess::ReadOnly, false),
        (ManagementMobileAccess::Control, true),
        (ManagementMobileAccess::Review, true),
    ] {
        let_phone(&fixture, access).await;
        let bot = to_bot(&fixture);
        let held = post(&mut fixture, "Oops", bot).await.unwrap();
        let request = json!({"messageId":held["id"]});
        let taken = from_phone(&mut fixture, "recallRoomMessage", request).await;
        assert_eq!(taken.is_ok(), allowed, "{access:?}");
        let set = from_phone(&mut fixture, "setRoomUndo", json!({"enabled":true})).await;
        assert_eq!(set.is_ok(), allowed, "{access:?}");
        let own = json!({"messageId":id(),"projectId":"","text":"Hi","undo":true,
            "target":{"kind":"bot","id":fixture.bot}});
        let own = from_phone(&mut fixture, "postRoomMessage", own).await;
        assert_eq!(
            own.is_ok_and(|own| own["message"]["heldUntil"].is_string()),
            allowed
        );
    }
}
