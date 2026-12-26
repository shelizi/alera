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
    store.set_room_chat(&fixture.bot, &chat).await.unwrap();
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
    std::env::set_var("ALERA_TEST_ISOLATED_HOST", "1");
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
        let _ = session.terminate(true, &fixture.actor.history, 1024);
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
async fn the_lead_stays_the_same_when_its_agent_changes() {
    let mut fixture = room().await;
    let rooms = call(&mut fixture, "rooms", json!({})).await.unwrap();
    assert_eq!(rooms["room"].get("lead"), Some(&Value::Null));
    let bot = json!({"projectId":"project","botId":fixture.bot});
    call(&mut fixture, "setRoomLead", bot).await.unwrap();
    let chat = fixture.chat.clone();
    let save = |provider: &str, asks: bool| {
        json!({"name":"Lead","instructions":"Plan first.",
        "provider":provider,"asksFirst":asks})
    };
    let first = post(&mut fixture, "Plan the release", json!({}))
        .await
        .unwrap();
    // It works on an answer, so nothing changes yet.
    assert!(call(&mut fixture, "saveRoomLead", save("claude", true))
        .await
        .is_err());
    let rooms = call(&mut fixture, "rooms", json!({})).await.unwrap();
    assert_eq!(rooms["room"]["lead"]["name"], "Scout");
    answer(&mut fixture, 1, Some("room"), "Three steps.").await;
    assert_eq!(state(&fixture, &first).await, Some(RoomDelivery::Answered));

    fixture.actor.management_agent = Default::default();
    let choices = fixture.actor.runtime_dir.join("management-agent-choices");
    std::fs::create_dir_all(&choices).unwrap();
    let file = choices.join(format!("management-agent-{chat}.json"));
    std::fs::write(&file, br#"{"model":"gpt"}"#).unwrap();
    let lead = call(&mut fixture, "saveRoomLead", save("claude", true))
        .await
        .unwrap();
    assert_eq!(lead["id"], json!(fixture.bot));
    assert_eq!(lead["chatId"], json!(chat));
    assert_eq!(
        (&lead["provider"], &lead["asksFirst"]),
        (&json!("claude"), &json!(true))
    );
    assert_eq!(lead["models"], json!({"codex":"gpt"}));
    let messages = call(&mut fixture, "roomMessages", json!({})).await.unwrap()["messages"].clone();
    let last = messages.as_array().unwrap().last().unwrap();
    assert_eq!(last["text"], "Codex → Claude Code");
    let home =
        crate::management_bot_instructions::conversation_folder(&fixture.actor.runtime_dir, &chat);
    let text = std::fs::read_to_string(home.join("AGENTS.md")).unwrap();
    assert!(text.contains("Plan first.") && text.contains("Before you start a worker"));
    let kept = fixture
        .actor
        .runtime_dir
        .join("management-agent-handoffs")
        .join(&chat);
    let brief = std::fs::read_to_string(kept).unwrap();
    assert!(brief.contains("Three steps."), "{brief}");

    // What was chosen before comes back by itself.
    let lead = call(&mut fixture, "saveRoomLead", save("codex", false))
        .await
        .unwrap();
    assert_eq!(lead["provider"], "codex");
    assert!(std::fs::read_to_string(&file).unwrap().contains("gpt"));
    let text = std::fs::read_to_string(home.join("AGENTS.md")).unwrap();
    assert!(text.contains("without asking first"));

    let note = post(&mut fixture, "Only for me", json!({"note":true}))
        .await
        .unwrap();
    assert_eq!(note["delivery"], Value::Null);
}

#[tokio::test]
async fn a_lead_can_be_set_up_without_a_bot() {
    let mut fixture = room().await;
    let new = json!({"name":"Lead","instructions":"","provider":"claude","asksFirst":false});
    let lead = call(&mut fixture, "saveRoomLead", new).await.unwrap();
    assert_ne!(lead["id"], json!(fixture.bot));
    assert!(lead["chatId"].is_string());
    let long =
        json!({"name":"Lead","instructions":"x".repeat(501),"provider":"claude","asksFirst":false});
    assert!(call(&mut fixture, "saveRoomLead", long).await.is_err());
}
