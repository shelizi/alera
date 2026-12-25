use super::bot_worker_dispatch_tests::Fixture;
use super::bot_worker_tracking_tests::{hook, working};
use super::room_delivery::ROOM_GENERATION;
use alera_core::runtime::{ManagementStoredEvent, RoomDelivery};
use chrono::Utc;
use serde_json::{json, Value};

fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// A Bot whose room chat is free for its next message.
async fn room() -> Fixture {
    let mut fixture = Fixture::new(true).await;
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
    store
        .set_room_chat("project", &fixture.bot, &chat)
        .await
        .unwrap();
    fixture
        .actor
        .management_agent
        .test_end_turn(&fixture.generation);
    fixture
}

async fn call(fixture: &mut Fixture, method: &str, payload: Value) -> Result<Value, String> {
    fixture
        .actor
        .handle_management_agent_request(1, &format!("managementAgent.{method}"), &payload)
        .await
        .map_err(|error| error.to_string())
}

async fn post(fixture: &mut Fixture, text: &str, more: Value) -> Result<Value, String> {
    let mut payload = json!({"messageId":id(),"projectId":"project","text":text});
    for (key, value) in more.as_object().unwrap() {
        payload[key] = value.clone();
    }
    let message = call(fixture, "postRoomMessage", payload).await?["message"].clone();
    fixture.actor.handle_room_tick(Utc::now()).await;
    Ok(message)
}

async fn page(fixture: &mut Fixture) -> Value {
    call(fixture, "roomMessages", json!({"projectId":"project"}))
        .await
        .unwrap()
}

async fn state(fixture: &Fixture, message: &Value) -> Option<RoomDelivery> {
    let id = message["id"].as_str().unwrap();
    let store = &fixture.actor.runtime_store;
    store.room_message(id).await.unwrap().unwrap().delivery
}

/// Ends the turn the way a real chat does, with everything saved.
async fn answer(fixture: &mut Fixture, first: i64, origin: Option<&str>, text: &str) {
    let mut prompt = json!({"kind":"userPrompt","text":"x"});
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

fn prompts(fixture: &Fixture) -> Vec<Value> {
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
    let messages = page(&mut fixture).await["messages"].clone();
    assert_eq!(messages.as_array().unwrap().len(), 1);
    assert_eq!(messages[0]["text"], "I checked and accepted it.");
    assert_eq!(messages[0]["replyTo"], Value::Null);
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
async fn a_worker_gets_a_message_when_it_is_free_and_answers_with_its_report() {
    let native = id();
    let mut fixture = working("claude").await;
    fixture.actor.rooms.enabled = true;
    hook(&mut fixture, "claude", &native, "UserPromptSubmit", "").await;
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    let mut typed = session.capture_test_input();
    let worker = json!({"target":{"kind":"assignment","id":"assignment"}});
    let message = post(&mut fixture, "Add a test", worker).await.unwrap();
    assert_eq!(state(&fixture, &message).await, Some(RoomDelivery::Queued));
    assert!(typed().is_none());
    hook(&mut fixture, "claude", &native, "Stop", "Fixed").await;
    fixture.actor.handle_room_tick(Utc::now()).await;
    assert_eq!(state(&fixture, &message).await, Some(RoomDelivery::Sending));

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
    hook(&mut fixture, "claude", &native, "UserPromptSubmit", "").await;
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
async fn a_phone_writes_only_as_far_as_the_desktop_allows() {
    use crate::terminal_host::client::ClientHandle;
    use alera_core::runtime::{ManagementMobileAccess, MobileDevice, MobileDevicePermission};
    let mut fixture = room().await;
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
            revoked_at: None,
        })
        .await
        .unwrap();
    for (access, reads, writes) in [
        (ManagementMobileAccess::Disabled, false, false),
        (ManagementMobileAccess::ReadOnly, true, false),
        (ManagementMobileAccess::Control, true, true),
    ] {
        let mut stored = store.management_preferences().await.unwrap();
        stored.preferences.mobile_access = access;
        store
            .compare_and_set_management_preferences(stored.revision, stored.preferences)
            .await
            .unwrap();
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
            let result = fixture
                .actor
                .handle_mobile_management_request(
                    3,
                    &format!("mobile.management.{method}"),
                    &payload,
                )
                .await;
            assert_eq!(result.is_ok(), allowed, "{access:?} {method} {result:?}");
        }
    }
    assert_eq!(page(&mut fixture).await["messages"][0]["text"], "Hello");
}
