#![cfg(test)]

use super::bot_worker_dispatch_tests::Fixture;
use super::bot_worker_tracking_tests::{hook, working};
use super::room_delivery::ROOM_GENERATION;
use crate::terminal_host::client::ClientHandle;
use alera_core::runtime::{
    ManagementMobileAccess, ManagementStoredEvent, MobileDevice, MobileDevicePermission,
    RoomDelivery,
};
use chrono::Utc;
use serde_json::{json, Value};

fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// A Bot whose room chat is free for its next message.
pub(super) async fn room() -> Fixture {
    room_with(true).await
}

pub(super) async fn room_with(auto_approve: bool) -> Fixture {
    let mut fixture = Fixture::new(auto_approve).await;
    make_group_chat(&mut fixture).await;
    fixture
}

pub(super) async fn make_group_chat(fixture: &mut Fixture) {
    fixture.actor.rooms.enabled = true;
    let chat = fixture.chat.clone();
    let store = fixture.actor.runtime_store.clone();
    let own = chat.clone();
    store
        .edit_management_bots(None, |all| {
            all.bots[0].own_session_ids = vec![own];
            Ok(())
        })
        .await
        .unwrap();
    store.set_room_chat(&fixture.bot, &chat).await.unwrap();
    fixture
        .actor
        .management_agent
        .test_end_turn(&fixture.generation);
}

pub(super) async fn call(
    fixture: &mut Fixture,
    method: &str,
    payload: Value,
) -> Result<Value, String> {
    fixture
        .actor
        .handle_management_agent_request(1, &format!("managementAgent.{method}"), &payload)
        .await
        .map_err(|error| error.to_string())
}

pub(super) async fn post(fixture: &mut Fixture, text: &str, more: Value) -> Result<Value, String> {
    let mut payload = json!({"messageId":id(),"projectId":"project","text":text});
    for (key, value) in more.as_object().unwrap() {
        payload[key] = value.clone();
    }
    let message = call(fixture, "postRoomMessage", payload).await?["message"].clone();
    fixture.actor.handle_room_tick(Utc::now()).await;
    Ok(message)
}

pub(super) async fn page(fixture: &mut Fixture) -> Value {
    call(fixture, "roomMessages", json!({"projectId":"project"}))
        .await
        .unwrap()
}

pub(super) async fn state(fixture: &Fixture, message: &Value) -> Option<RoomDelivery> {
    let id = message["id"].as_str().unwrap();
    let store = &fixture.actor.runtime_store;
    store.room_message(id).await.unwrap().unwrap().delivery
}

/// Ends the turn the way a real chat does, with everything saved.
pub(super) async fn answer(fixture: &mut Fixture, first: i64, origin: Option<&str>, text: &str) {
    let mut prompt = json!({"kind":"userPrompt","text":"x\nAssignment: assignment\nTitle: y"});
    if let Some(origin) = origin {
        prompt["origin"] = json!(origin);
    }
    let events = [
        prompt,
        json!({"kind":"update","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":text}}}),
        json!({"kind":"promptFinished","stopReason":"end_turn"}),
    ];
    let events: Vec<_> = (first..)
        .zip(events)
        .map(|(cursor, event)| ManagementStoredEvent { cursor, event })
        .collect();
    fixture
        .actor
        .runtime_store
        .append_management_history(&fixture.chat, &fixture.generation, &events)
        .await
        .unwrap();
    fixture
        .actor
        .management_agent
        .test_end_turn(&fixture.generation);
    fixture.actor.handle_room_tick(Utc::now()).await;
}

pub(super) fn prompts(fixture: &Fixture) -> Vec<Value> {
    let events = fixture
        .actor
        .management_agent
        .test_events(&fixture.generation);
    events
        .into_iter()
        .filter(|event| event["kind"] == "userPrompt")
        .collect()
}

#[tokio::test]
async fn a_bot_answers_in_the_thread_once() {
    let mut fixture = room().await;
    let bot = json!({"target":{"kind":"bot","id":fixture.bot}});
    let first = post(&mut fixture, "How is it going?", bot.clone())
        .await
        .unwrap();
    let second = post(&mut fixture, "And the tests?", bot).await.unwrap();
    assert_eq!(state(&fixture, &first).await, Some(RoomDelivery::Answering));
    assert_eq!(state(&fixture, &second).await, Some(RoomDelivery::Queued));
    let sent = prompts(&fixture);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["origin"], "room");
    let text = sent[0]["text"].as_str().unwrap();
    assert!(text.contains("project Fixture") && text.ends_with("How is it going?"));

    answer(&mut fixture, 1, Some("room"), "Two of three are done.").await;
    fixture.actor.handle_room_tick(Utc::now()).await;
    assert_eq!(state(&fixture, &first).await, Some(RoomDelivery::Answered));
    // The next message only leaves once the first was answered.
    assert_eq!(
        state(&fixture, &second).await,
        Some(RoomDelivery::Answering)
    );
    let page = page(&mut fixture).await;
    assert_eq!(page["chats"][0]["chatId"], json!(fixture.chat));
    let messages = page["messages"].clone();
    assert_eq!(messages.as_array().unwrap().len(), 3);
    assert_eq!(messages[2]["author"], "bot");
    assert_eq!(messages[2]["authorName"], "Scout");
    assert_eq!(messages[2]["replyTo"], first["id"]);
    assert_eq!(messages[2]["text"], "Two of three are done.");

    // An answer to an answer brings the thread along.
    answer(&mut fixture, 4, Some("room"), "All pass.").await;
    let reply = json!({"replyTo":messages[2]["id"]});
    let reply = post(&mut fixture, "Which one is left?", reply)
        .await
        .unwrap();
    assert_eq!(reply["target"]["name"], "Scout");
    let sent = prompts(&fixture);
    let text = sent[2]["text"].as_str().unwrap();
    assert!(text.contains("> Two of three are done.") && !text.contains("All pass"));
}

#[tokio::test]
async fn what_a_bot_does_after_a_report_is_posted_but_a_private_talk_is_not() {
    let mut fixture = room().await;
    answer(&mut fixture, 1, None, "Only for the user.").await;
    answer(&mut fixture, 4, Some("wake"), "I checked and accepted it.").await;
    let messages = call(&mut fixture, "roomMessages", json!({})).await.unwrap()["messages"].clone();
    assert_eq!(messages.as_array().unwrap().len(), 1);
    assert_eq!(messages[0]["text"], "I checked and accepted it.");
    assert_eq!(messages[0]["replyTo"], Value::Null);
}

#[tokio::test]
async fn one_chat_covers_everything_and_each_message_knows_its_project() {
    let native = id();
    let mut fixture = working("claude").await;
    let store = fixture.actor.runtime_store.clone();
    let bot = json!({"projectId":"","target":{"kind":"bot","id":fixture.bot}});
    let general = post(&mut fixture, "What is next?", bot).await.unwrap();
    assert_eq!(general["projectId"], "");
    // The worker decides where a message to it belongs.
    let worker = json!({"projectId":"","target":{"kind":"assignment","id":"assignment"}});
    let told = post(&mut fixture, "Add a test", worker).await.unwrap();
    assert_eq!(told["projectId"], "project");
    assert_eq!(told["workspaceId"], "workspace");
    let shown = page(&mut fixture).await["messages"].clone();
    let shown: Vec<_> = shown.as_array().unwrap().iter().collect();
    assert!(shown.iter().any(|message| message["id"] == told["id"]));
    assert!(shown.iter().all(|message| message["id"] != general["id"]));
    let all = call(&mut fixture, "roomMessages", json!({})).await.unwrap();
    assert_eq!(
        all["messages"].as_array().unwrap().len(),
        shown.len() + 1,
        "{all}"
    );
    let rooms = call(&mut fixture, "rooms", json!({})).await.unwrap();
    assert_eq!(rooms["room"]["workers"][0]["id"], "assignment");
    let places = rooms["room"]["start"]["workspaces"].as_array().unwrap();
    assert!(places.iter().any(|place| place["projectId"] == "project"));

    // What the Bot says about a report quotes it.
    hook(&mut fixture, "claude", &native, "UserPromptSubmit", "").await;
    hook(&mut fixture, "claude", &native, "Stop", "Fixed").await;
    let chat = fixture.chat.clone();
    store.set_room_chat(&fixture.bot, &chat).await.unwrap();
    fixture.actor.rooms.enabled = true;
    answer(&mut fixture, 1, Some("wake"), "Looks right to me.").await;
    let messages = page(&mut fixture).await["messages"].clone();
    let last = messages.as_array().unwrap().last().unwrap();
    assert_eq!(last["text"], "Looks right to me.");
    assert_eq!(last["projectId"], "project");
    assert_eq!(last["quote"]["text"], "Fixed");

    // Accepting it in the same turn does not hide the report.
    let accept = json!({"assignmentId":"assignment","evidence":"I read the file"});
    call(&mut fixture, "acceptAssignment", accept)
        .await
        .unwrap();
    answer(&mut fixture, 4, Some("wake"), "Accepted.").await;
    let messages = page(&mut fixture).await["messages"].clone();
    let last = messages.as_array().unwrap().last().unwrap();
    assert_eq!(last["text"], "Accepted.");
    assert_eq!(last["quote"]["text"], "Fixed");
}

#[tokio::test]
async fn a_message_to_nobody_is_a_note_unless_the_room_has_a_lead() {
    let mut fixture = room().await;
    let note = post(&mut fixture, "Remember the release", json!({}))
        .await
        .unwrap();
    assert_eq!(note["delivery"], Value::Null);
    assert!(prompts(&fixture).is_empty());
    let lead = json!({"projectId":"project","botId":fixture.bot});
    call(&mut fixture, "setRoomLead", lead).await.unwrap();
    let sent = post(&mut fixture, "Plan the release", json!({}))
        .await
        .unwrap();
    assert_eq!(state(&fixture, &sent).await, Some(RoomDelivery::Answering));
    let rooms = call(&mut fixture, "rooms", json!({})).await.unwrap();
    assert_eq!(rooms["rooms"][0]["leadBotId"], json!(fixture.bot));
    assert_eq!(rooms["room"]["leadBotId"], json!(fixture.bot));

    // The Bot is busy, so this one still waits and can be taken back.
    let waiting = post(&mut fixture, "Never mind", json!({})).await.unwrap();
    let cancel = json!({"messageId":waiting["id"]});
    call(&mut fixture, "cancelRoomMessage", cancel.clone())
        .await
        .unwrap();
    assert!(call(&mut fixture, "cancelRoomMessage", cancel)
        .await
        .is_err());
    let sent = json!({"messageId":sent["id"]});
    assert!(call(&mut fixture, "cancelRoomMessage", sent).await.is_err());

    for wrong in [
        json!({"target":{"kind":"bot","id":id()}}),
        json!({"target":{"kind":"assignment","id":id()}}),
        json!({"projectId":"missing"}),
        json!({"workspaceId":"missing"}),
        json!({"text":"  "}),
    ] {
        assert!(post(&mut fixture, "Hi", wrong).await.is_err());
    }
}

#[tokio::test]
async fn a_new_host_repeats_nothing() {
    let mut fixture = room().await;
    let bot = json!({"target":{"kind":"bot","id":fixture.bot}});
    let asked = post(&mut fixture, "Go", bot.clone()).await.unwrap();
    let store = fixture.actor.runtime_store.clone();
    let half = post(&mut fixture, "More", bot).await.unwrap();
    let half_id = half["id"].as_str().unwrap();
    store
        .move_room_message(half_id, RoomDelivery::Queued, RoomDelivery::Sending, None)
        .await
        .unwrap();
    // The Agent went away with the last Host.
    fixture.actor.management_agent = Default::default();
    fixture.actor.start_rooms().await;
    assert_eq!(state(&fixture, &half).await, Some(RoomDelivery::Uncertain));
    assert_eq!(
        state(&fixture, &asked).await,
        Some(RoomDelivery::Interrupted)
    );
    assert!(!fixture.actor.rooms.keeps_host);
}

#[tokio::test]
async fn a_busy_worker_gets_a_message_at_once_and_answers_with_its_report() {
    let native = id();
    let mut fixture = working("claude").await;
    fixture.actor.rooms.enabled = true;
    hook(&mut fixture, "claude", &native, "UserPromptSubmit", "").await;
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    let mut typed = session.capture_test_input();
    let worker = json!({"target":{"kind":"assignment","id":"assignment"}});
    let message = post(&mut fixture, "Add a test", worker).await.unwrap();
    assert_eq!(state(&fixture, &message).await, Some(RoomDelivery::Sending));
    let worker = &page(&mut fixture).await["assignments"][0];
    assert_eq!(worker["activity"]["state"], "working");

    let (text, _) = typed().unwrap();
    assert!(String::from_utf8(text).unwrap().contains("Add a test"));
    assert!(typed().is_none());
    let instance = fixture.actor.sessions["recipient"].instance_id();
    let id = message["id"].as_str().unwrap();
    fixture
        .actor
        .finish_management_agent_message("recipient", instance, ROOM_GENERATION, id, None)
        .await;
    assert_eq!(
        state(&fixture, &message).await,
        Some(RoomDelivery::Delivered)
    );
    // The next tool does not disturb it.
    hook(&mut fixture, "claude", &native, "PostToolUse", "").await;
    hook(&mut fixture, "claude", &native, "Stop", "Test added").await;
    let page = page(&mut fixture).await;
    let last = page["messages"].as_array().unwrap().last().unwrap();
    assert_eq!(
        (&last["text"], &last["replyTo"]),
        (&json!("Test added"), &message["id"])
    );
    assert_eq!(
        state(&fixture, &message).await,
        Some(RoomDelivery::Answered)
    );
    assert_eq!(page["assignments"][0]["state"], "reported");
    assert_eq!(page["assignments"][0]["canBeTold"], true);
}

#[tokio::test]
async fn a_phone_holds_a_message_up_only_while_it_has_unsent_text() {
    use crate::terminal_host::session::SessionDriver;
    let native = id();
    let mut fixture = working("claude").await;
    fixture.actor.rooms.enabled = true;
    hook(&mut fixture, "claude", &native, "Stop", "Done").await;
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    session.driver = SessionDriver::Mobile {
        client_id: 7,
        device_id: "phone".into(),
        device_name: "Phone".into(),
    };
    let mut typed = session.capture_test_input();
    let worker = json!({"target":{"kind":"assignment","id":"assignment"}});
    let warm = &mut fixture.actor.rooms.warm;
    warm.note_input("recipient", b"Wait", false);
    let held = post(&mut fixture, "Add a test", worker.clone())
        .await
        .unwrap();
    assert!(typed().is_none());
    assert_eq!(state(&fixture, &held).await, Some(RoomDelivery::Queued));
    let shown = page(&mut fixture).await["messages"].clone();
    let shown = shown.as_array().unwrap().last().unwrap().clone();
    assert_eq!(shown["problem"], super::room_delivery::PHONE_WRITES);

    // It sent its text and only looks on.
    let warm = &mut fixture.actor.rooms.warm;
    warm.note_input("recipient", b"\r", false);
    fixture.actor.handle_room_tick(Utc::now()).await;
    let (text, _) = typed().unwrap();
    assert!(String::from_utf8(text).unwrap().contains("Add a test"));
    assert_eq!(state(&fixture, &held).await, Some(RoomDelivery::Sending));
}

#[tokio::test]
async fn every_message_names_what_it_came_from() {
    let mut fixture = room().await;
    let bot = json!({"target":{"kind":"bot","id":fixture.bot}});
    let asked = post(&mut fixture, "Fix the build", bot.clone())
        .await
        .unwrap();
    let chat = fixture.chat.clone();
    let behind = fixture.actor.message_behind(&chat, None).await.unwrap();
    assert_eq!(json!(behind), asked["id"]);
    answer(&mut fixture, 1, Some("room"), "I started one.").await;
    // Nothing is guessed after the turn.
    assert_eq!(
        fixture.actor.message_behind(&chat, None).await.unwrap(),
        None
    );
    let other = post(&mut fixture, "Hello", bot).await.unwrap();
    let answered = page(&mut fixture).await["messages"][1].clone();
    assert_eq!(answered["replyTo"], asked["id"]);
    for id in [&asked["id"], &answered["id"]] {
        let story = call(&mut fixture, "roomRelations", json!({"messageId":id}))
            .await
            .unwrap()["messages"]
            .clone();
        let ids: Vec<_> = story.as_array().unwrap().iter().map(|m| &m["id"]).collect();
        assert_eq!(ids, [&asked["id"], &answered["id"]]);
    }
    let alone = json!({"messageId":other["id"]});
    let alone = call(&mut fixture, "roomRelations", alone).await.unwrap();
    assert_eq!(alone["messages"].as_array().unwrap().len(), 1);
    let gone = json!({"messageId":id()});
    assert!(call(&mut fixture, "roomRelations", gone).await.is_err());
}

#[tokio::test]
async fn what_an_agent_says_on_the_way_shows_only_when_asked_for() {
    let mut fixture = room().await;
    let bot = json!({"target":{"kind":"bot","id":fixture.bot}});
    let state = call(&mut fixture, "rooms", json!({})).await.unwrap();
    assert_eq!(state["room"]["liveReplies"], false);
    for (first, live) in [(1, false), (4, true)] {
        let request = json!({"live":live});
        call(&mut fixture, "setRoomLiveReplies", request)
            .await
            .unwrap();
        post(&mut fixture, "Fix the build", bot.clone())
            .await
            .unwrap();
        let state = call(&mut fixture, "rooms", json!({})).await.unwrap();
        assert_eq!(state["room"]["live"].is_array(), live);
        assert_eq!(state["room"]["live"][0]["text"] == "", live);
        answer(&mut fixture, first, Some("room"), "Done.").await;
    }
}

#[tokio::test]
async fn the_lead_can_be_neither_archived_nor_deleted() {
    let mut fixture = room().await;
    let lead = json!({"projectId":"","botId":fixture.bot});
    let bots = call(&mut fixture, "bots", json!({})).await.unwrap();
    let mut archived = bots["bots"].clone();
    archived[0]["archived"] = json!(true);
    call(&mut fixture, "setRoomLead", lead).await.unwrap();
    let bots = call(&mut fixture, "bots", json!({})).await.unwrap();
    assert_eq!(bots["leadBotId"], json!(fixture.bot));
    for wrong in [archived, json!([])] {
        let request = json!({"expectedRevision":bots["revision"],"bots":wrong});
        let refused = call(&mut fixture, "saveBots", request).await.unwrap_err();
        assert!(refused.contains("The lead"), "{refused}");
    }
    let mut renamed = bots["bots"].clone();
    renamed[0]["name"] = json!("Chief");
    let request = json!({"expectedRevision":bots["revision"],"bots":renamed});
    let saved = call(&mut fixture, "saveBots", request).await.unwrap();
    assert_eq!(saved["bots"][0]["name"], "Chief");
}

/// A paired phone as client 3.
pub(super) async fn add_phone(fixture: &mut Fixture) {
    let (phone, _) = ClientHandle::test_channels();
    fixture
        .actor
        .clients
        .insert(3, super::actor_test_harness::mobile_client(phone, "phone"));
    let store = fixture.actor.runtime_store.clone();
    store
        .upsert_mobile_device(MobileDevice {
            id: "phone".into(),
            display_name: "Phone".into(),
            token_hash: "hash".into(),
            public_key_b64: None,
            permission: MobileDevicePermission::FullControl,
            paired_at: Utc::now(),
            last_seen_at: None,
            last_ip: None,
            revoked_at: None,
        })
        .await
        .unwrap();
}

pub(super) async fn let_phone(fixture: &Fixture, access: ManagementMobileAccess) {
    let store = &fixture.actor.runtime_store;
    let mut stored = store.management_preferences().await.unwrap();
    stored.preferences.mobile_access = access;
    store
        .compare_and_set_management_preferences(stored.revision, stored.preferences)
        .await
        .unwrap();
}

pub(super) async fn from_phone(
    fixture: &mut Fixture,
    method: &str,
    payload: Value,
) -> Result<Value, String> {
    let method = format!("mobile.management.{method}");
    let actor = &mut fixture.actor;
    let answer = actor.handle_mobile_management_request(3, &method, &payload);
    answer.await.map_err(|error| error.to_string())
}

#[tokio::test]
async fn a_phone_writes_only_as_far_as_the_desktop_allows() {
    let mut fixture = room().await;
    add_phone(&mut fixture).await;
    for (access, reads, writes) in [
        (ManagementMobileAccess::Disabled, false, false),
        (ManagementMobileAccess::ReadOnly, true, false),
        (ManagementMobileAccess::Control, true, true),
    ] {
        let_phone(&fixture, access).await;
        for (method, payload, allowed) in [
            ("rooms", json!({}), reads),
            ("roomMessages", json!({"projectId":"project"}), reads),
            (
                "postRoomMessage",
                json!({"messageId":id(),"projectId":"project","text":"Hello"}),
                writes,
            ),
            (
                "markRoomRead",
                json!({"projectId":"project","sequence":1}),
                writes,
            ),
        ] {
            let result = from_phone(&mut fixture, method, payload).await;
            assert_eq!(result.is_ok(), allowed, "{access:?} {method} {result:?}");
        }
    }
    assert_eq!(page(&mut fixture).await["messages"][0]["text"], "Hello");
}

async fn start(fixture: &mut Fixture, message: &str) -> Result<Value, String> {
    let request = json!({"messageId":message,"projectId":"project","workspaceId":"workspace",
        "profileId":"worker","text":"Fix the failing build"});
    let started = call(fixture, "startRoomWorker", request).await?;
    Ok(started["message"].clone())
}

/// Opens a real Terminal, so it only runs where the Agent hooks of the
/// current user are left alone.
#[cfg(feature = "isolated-host-conformance")]
#[tokio::test]
async fn a_person_starts_a_worker_that_reports_to_the_room_only() {
    let _environment = crate::test_environment::set(&[("ALERA_TEST_ISOLATED_HOST", "1")]);
    let mut fixture = Fixture::new(true).await;
    fixture.actor.rooms.enabled = true;
    let choices = page(&mut fixture).await["start"].clone();
    assert_eq!(choices["agents"][0]["name"], "Worker");
    assert_eq!(choices["workspaces"][0]["busy"], false);

    let first = id();
    let message = start(&mut fixture, &first).await.unwrap();
    assert_eq!(message["delivery"], "delivered", "{message}");
    assert_eq!(message["target"]["name"], "Worker");
    // The app may ask again when it missed the answer.
    let again = start(&mut fixture, &first).await.unwrap();
    assert_eq!(again["target"], message["target"]);
    assert_eq!(fixture.actor.sessions.len(), 1);
    let refused = start(&mut fixture, &id()).await.unwrap_err();
    assert!(refused.contains("Another worker"), "{refused}");

    let store = fixture.actor.runtime_store.clone();
    let work = message["target"]["id"].as_str().unwrap();
    let report = alera_core::runtime::BotAssignmentEvent::Reported {
        report: Some("Fixed".into()),
    };
    store
        .advance_bot_assignment(work, report, Utc::now())
        .await
        .unwrap();
    assert!(store.queued_bot_wakes().await.unwrap().is_empty());
    let page = page(&mut fixture).await;
    let messages = page["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 3);
    assert_eq!(messages[0]["delivery"], "answered");
    assert_eq!(messages[2]["replyTo"], json!(first));
    assert_eq!(page["start"]["workspaces"][0]["busy"], false);
    let accept = json!({"assignmentId":work,"evidence":"Looks good"});
    call(&mut fixture, "acceptAssignment", accept)
        .await
        .unwrap();
    for (_, mut session) in fixture.actor.sessions.drain() {
        let _ = session.terminate(true, &fixture.actor.history, 1024).await;
    }
}

#[tokio::test]
async fn a_worker_that_does_not_start_leaves_a_failed_message() {
    let mut fixture = Fixture::new(true).await;
    fixture.break_launch();
    let message = start(&mut fixture, &id()).await.unwrap();
    assert_eq!(message["delivery"], "failed", "{message}");
    assert!(message["problem"].is_string());
    assert!(fixture.actor.sessions.is_empty());
    let state = fixture
        .actor
        .runtime_store
        .bot_dispatch_state("user")
        .await
        .unwrap();
    assert_eq!(state.consecutive_failures, 0);
}

#[tokio::test]
async fn send_now_interrupts_a_busy_worker_and_then_types() {
    let native = id();
    let mut fixture = working("claude").await;
    fixture.actor.rooms.enabled = true;
    hook(&mut fixture, "claude", &native, "UserPromptSubmit", "").await;
    // One that does not keep what is typed while it works.
    let mut busy = fixture
        .actor
        .agent_presence
        .get("recipient")
        .unwrap()
        .clone();
    busy.agent_type = "agy".into();
    fixture.actor.agent_presence.update_full("recipient", busy);
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    let mut typed = session.capture_test_input();
    let worker = json!({"target":{"kind":"assignment","id":"assignment"}});
    let message = post(&mut fixture, "Do this first", worker).await.unwrap();
    assert!(typed().is_none());
    let now = json!({"messageId":message["id"]});
    call(&mut fixture, "sendRoomMessageNow", now.clone())
        .await
        .unwrap();
    assert_eq!(typed().unwrap().0, b"\x03");
    assert!(typed().is_none());
    assert!(call(&mut fixture, "sendRoomMessageNow", now).await.is_err());

    // Claude reports no interrupt, so nothing else says that it is free.
    let id = message["id"].as_str().unwrap();
    fixture.actor.handle_room_worker_interrupted(id).await;
    let (text, _) = typed().unwrap();
    assert!(String::from_utf8(text).unwrap().contains("Do this first"));
    assert!(typed().is_none());
    assert_eq!(state(&fixture, &message).await, Some(RoomDelivery::Sending));
}

#[tokio::test]
async fn an_agent_gets_messages_while_it_works() {
    let mut fixture = room().await;
    fixture
        .actor
        .management_agent
        .test_connect_native(&fixture.generation);
    let bot = json!({"target":{"kind":"bot","id":fixture.bot}});
    let work = post(&mut fixture, "Do the work", bot.clone())
        .await
        .unwrap();
    let quick = post(&mut fixture, "What is 5 + 6?", bot.clone())
        .await
        .unwrap();
    let next = post(&mut fixture, "And then?", bot).await.unwrap();
    for message in [&work, &quick, &next] {
        assert_eq!(
            state(&fixture, message).await,
            Some(RoomDelivery::Answering)
        );
    }
    // It shows in the chat once the Agent read it.
    assert_eq!(prompts(&fixture).len(), 1);
    fixture
        .actor
        .management_agent
        .test_join(&fixture.generation);
    let told = prompts(&fixture);
    assert_eq!((told.len(), &told[1]["joined"]), (2, &json!(true)));
    assert_eq!(told[1]["turnId"], told[0]["turnId"]);
    assert_eq!(told[1]["message"], quick["id"]);

    let said = |text: &str| json!({"kind":"update","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":text}}});
    let tool = json!({"kind":"update","update":{"sessionUpdate":"tool_call"}});
    let save = async |fixture: &mut Fixture, first: i64, events: Vec<Value>| {
        let events: Vec<_> = (first..)
            .zip(events)
            .map(|(cursor, event)| ManagementStoredEvent { cursor, event })
            .collect();
        let store = &fixture.actor.runtime_store;
        store
            .append_management_history(&fixture.chat, &fixture.generation, &events)
            .await
            .unwrap();
        // Looking twice must not say it twice.
        fixture.actor.handle_room_tick(Utc::now()).await;
        fixture.actor.handle_room_tick(Utc::now()).await;
    };
    let begun = vec![
        told[0].clone(),
        tool.clone(),
        told[1].clone(),
        said("11"),
        tool,
    ];
    save(&mut fixture, 1, begun).await;
    assert_eq!(state(&fixture, &quick).await, Some(RoomDelivery::Answered));
    assert_eq!(state(&fixture, &work).await, Some(RoomDelivery::Answering));
    let messages = page(&mut fixture).await["messages"].clone();
    assert_eq!(messages.as_array().unwrap().len(), 4);
    assert_eq!(
        (&messages[3]["text"], &messages[3]["replyTo"]),
        (&json!("11"), &quick["id"])
    );

    // The end of the turn answers the work, and the Agent goes on at once.
    fixture
        .actor
        .management_agent
        .test_finish(&fixture.generation);
    let end = json!({"kind":"promptFinished","stopReason":"end_turn"});
    let link = crate::management_room_mcp::message_link(quick["id"].as_str().unwrap());
    let done = format!("Done. [The sum]({link}) was right.");
    save(&mut fixture, 6, vec![said(&done), end]).await;
    let messages = page(&mut fixture).await["messages"].clone();
    assert_eq!(messages.as_array().unwrap().len(), 5);
    assert_eq!(
        (&messages[4]["text"], &messages[4]["replyTo"]),
        (&json!(done), &work["id"])
    );
    // Both show on the answer, each with its beginning.
    assert_eq!(messages[4]["quote"]["text"], "Do the work");
    assert_eq!(
        messages[4]["alsoAnswers"],
        json!([{"messageId":quick["id"],"authorName":"You","text":"What is 5 + 6?"}])
    );
    assert!(messages[3]["alsoAnswers"].is_null());
    let asked = json!({"messageId":quick["id"]});
    let story = call(&mut fixture, "roomRelations", asked).await.unwrap();
    let story = story["messages"].as_array().unwrap().clone();
    assert_eq!(story.last().unwrap()["id"], messages[4]["id"]);
    assert_eq!(state(&fixture, &work).await, Some(RoomDelivery::Answered));
    assert_eq!(state(&fixture, &next).await, Some(RoomDelivery::Answering));
    let told = prompts(&fixture);
    assert_eq!(told[2]["message"], next["id"]);
    assert_ne!(told[2]["turnId"], told[0]["turnId"]);
}

#[tokio::test]
async fn a_command_waits_for_its_own_turn_and_holds_up_nothing() {
    let mut fixture = room().await;
    let agents = &fixture.actor.management_agent;
    agents.test_connect_native(&fixture.generation);
    agents.test_commands(&fixture.generation, &["compact"]);
    let bot = json!({"target":{"kind":"bot","id":fixture.bot}});
    let mut sent = Vec::new();
    for text in ["Do the work", "/compact", "And then?"] {
        sent.push(post(&mut fixture, text, bot.clone()).await.unwrap());
    }
    let now = [
        state(&fixture, &sent[0]).await,
        state(&fixture, &sent[1]).await,
        state(&fixture, &sent[2]).await,
    ];
    use RoomDelivery::{Answering, Queued};
    assert_eq!(now, [Some(Answering), Some(Queued), Some(Answering)]);
    let page = call(&mut fixture, "roomMessages", json!({})).await.unwrap();
    let why = page["messages"][1]["problem"].as_str().unwrap();
    assert!(why.starts_with("A command runs on its own"), "{why}");
}

#[tokio::test]
async fn an_agent_that_takes_nothing_while_it_works_says_so() {
    let mut fixture = room().await;
    let bot = json!({"target":{"kind":"bot","id":fixture.bot}});
    post(&mut fixture, "Do the work", bot.clone())
        .await
        .unwrap();
    let next = post(&mut fixture, "And then?", bot).await.unwrap();
    assert_eq!(state(&fixture, &next).await, Some(RoomDelivery::Queued));
    let page = call(&mut fixture, "roomMessages", json!({})).await.unwrap();
    let why = page["messages"][1]["problem"].as_str().unwrap();
    assert!(
        why.starts_with("This Agent takes no message while it works"),
        "{why}"
    );
}

#[tokio::test]
async fn a_room_message_to_a_bot_busy_with_its_own_turn_waits_with_a_reason() {
    let mut fixture = room().await;
    let direct = json!({
        "managementSessionId": fixture.chat,
        "generation": fixture.generation,
        "text": "Direct turn",
    });
    call(&mut fixture, "prompt", direct).await.unwrap();
    let bot = json!({"target":{"kind":"bot","id":fixture.bot}});
    let waiting = post(&mut fixture, "From the room", bot).await.unwrap();
    assert_eq!(state(&fixture, &waiting).await, Some(RoomDelivery::Queued));
    let page = call(&mut fixture, "roomMessages", json!({})).await.unwrap();
    let why = page["messages"][0]["problem"].as_str().unwrap();
    assert!(
        why.starts_with("This Agent takes no message while it works"),
        "{why}"
    );
    answer(&mut fixture, 1, None, "Done direct.").await;
    fixture.actor.handle_room_tick(Utc::now()).await;
    assert_eq!(
        state(&fixture, &waiting).await,
        Some(RoomDelivery::Answering)
    );
    assert_eq!(prompts(&fixture).len(), 2);
}

#[tokio::test]
async fn a_chat_of_a_bot_takes_what_the_user_writes_while_it_works() {
    let mut fixture = room().await;
    let bot = json!({"target":{"kind":"bot","id":fixture.bot}});
    post(&mut fixture, "Do the work", bot).await.unwrap();
    let request = json!({"managementSessionId":fixture.chat,"generation":fixture.generation,
        "text":"Also this","meanwhile":true});
    assert!(call(&mut fixture, "prompt", request.clone()).await.is_err());
    let agents = &fixture.actor.management_agent;
    agents.test_connect_native(&fixture.generation);
    assert_eq!(
        agents.named_status(&fixture.chat).unwrap()["takesMore"],
        true
    );
    let told = call(&mut fixture, "prompt", request).await.unwrap();
    assert_eq!(told["accepted"], true);
    let agents = &fixture.actor.management_agent;
    let live = agents.named_status(&fixture.chat).unwrap();
    assert_eq!(live["unread"][0]["text"], "Also this");
    assert_eq!(live["unread"][0]["id"], told["waitingId"]);
    agents.test_join(&fixture.generation);
    assert_eq!(
        agents.named_status(&fixture.chat).unwrap()["unread"],
        json!([])
    );
    let read = prompts(&fixture).pop().unwrap();
    assert_eq!(
        (&read["text"], &read["joined"]),
        (&json!("Also this"), &json!(true))
    );
    assert!(read["origin"].is_null() && read["message"].is_null());
}

#[tokio::test]
async fn a_message_to_a_bot_can_name_its_project() {
    let mut fixture = room().await;
    let live = fixture.actor.management_agent.named_status(&fixture.chat);
    assert_eq!(live.unwrap()["takesProject"], true);
    let ask = |project: &str| {
        json!({"managementSessionId":fixture.chat,"generation":fixture.generation,
            "text":"Look","projectId":project})
    };
    let (unknown, known) = (ask("nowhere"), ask("project"));
    assert!(call(&mut fixture, "prompt", unknown).await.is_err());
    call(&mut fixture, "prompt", known).await.unwrap();
    let shown = prompts(&fixture).pop().unwrap();
    assert_eq!(
        (&shown["text"], &shown["project"]["id"]),
        (&json!("Look"), &json!("project"))
    );
}

#[path = "self_stopped_delivery_tests.rs"]
mod self_stopped_tests;
