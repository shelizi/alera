use super::super::room_delivery::UNHEARD_WORKER;
use super::{fresh, hook, id, target, tool};
use crate::terminal_host::server::room_delivery_tests::{page, state};
use alera_core::runtime::{BotAssignmentAccepter, BotAssignmentEvent, BotWakeCause, RoomDelivery};
use chrono::Utc;
use serde_json::json;

fn propose(text: &str) -> serde_json::Value {
    let mut request = target();
    request["text"] = json!(text);
    request
}

async fn agy_ask(fixture: &mut super::Fixture, native: &str) {
    fixture
        .actor
        .handle_agent_hook_event(crate::agent_status::AgentHookEvent {
            terminal_session_id: "recipient".into(),
            workspace_id: "workspace".into(),
            tab_id: "tab-recipient".into(),
            agent_type: "agy".into(),
            event_name: Some("PreToolUse".into()),
            payload: json!({
                "hook_event_name": "PreToolUse",
                "session_id": native,
                "tool_name": "AskUserQuestion",
            }),
        })
        .await;
}

#[tokio::test]
async fn propose_agent_message_queues_for_busy_asking_typing_phone_and_unheard_agents() {
    let native = id();
    let mut fixture = fresh("agy").await;
    fixture.actor.rooms.enabled = true;
    hook(&mut fixture, "agy", &native, "PreInvocation", "").await;
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    let instance = session.instance_id();
    let mut typed = session.capture_test_input();

    // Busy agent that does not read while working queues in order.
    let first = tool(&mut fixture, "alera.propose_agent_message", propose("one"))
        .await
        .unwrap();
    let second = tool(&mut fixture, "alera.propose_agent_message", propose("two"))
        .await
        .unwrap();
    let cancel_me = tool(&mut fixture, "alera.propose_agent_message", propose("skip"))
        .await
        .unwrap();
    for receipt in [&first, &second, &cancel_me] {
        assert_eq!(receipt["kind"], "messageQueued", "{receipt}");
        assert_eq!(receipt["deliveryStatus"], "queued", "{receipt}");
        assert!(receipt["reason"].is_string(), "{receipt}");
    }
    assert!(typed().is_none());

    let listed = tool(&mut fixture, "alera.list_sent_messages", json!({}))
        .await
        .unwrap();
    assert_eq!(listed["items"].as_array().unwrap().len(), 3);
    assert_eq!(listed["items"][0]["text"], "one");
    assert_eq!(listed["items"][1]["text"], "two");
    assert_eq!(listed["items"][2]["text"], "skip");

    let cancelled = tool(
        &mut fixture,
        "alera.cancel_sent_message",
        json!({"messageId": cancel_me["messageId"]}),
    )
    .await
    .unwrap();
    assert_eq!(cancelled["cancelled"], true);

    // Asking the user keeps queued messages out of the prompt.
    agy_ask(&mut fixture, &native).await;
    fixture.actor.handle_room_tick(Utc::now()).await;
    assert!(typed().is_none());
    let first_msg = page(&mut fixture).await["messages"][0].clone();
    assert!(first_msg["problem"].as_str().unwrap().contains("question"));

    // Phone draft holds delivery even after the agent finishes.
    hook(&mut fixture, "agy", &native, "Stop", "Done").await;
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    session.driver = crate::terminal_host::session::SessionDriver::Mobile {
        client_id: 7,
        device_id: "phone".into(),
        device_name: "Phone".into(),
    };
    fixture
        .actor
        .rooms
        .warm
        .note_input("recipient", b"draft", false);
    fixture.actor.handle_room_tick(Utc::now()).await;
    assert!(typed().is_none());
    let first_msg = page(&mut fixture).await["messages"][0].clone();
    assert!(first_msg["problem"].as_str().unwrap().contains("phone"));

    // Clearing the phone draft delivers "one" once; "two" waits while typing.
    fixture
        .actor
        .rooms
        .warm
        .note_input("recipient", b"\r", false);
    fixture.actor.handle_room_tick(Utc::now()).await;
    let (bytes, _) = typed().unwrap();
    assert!(String::from_utf8(bytes).unwrap().contains("one"));
    assert!(typed().is_none());
    assert_eq!(
        state(&fixture, &first_msg).await,
        Some(RoomDelivery::Sending)
    );

    let first_id = first["messageId"].as_str().unwrap().to_owned();
    fixture
        .actor
        .agent_presence
        .revoke_management_input("recipient");
    fixture
        .actor
        .finish_management_agent_message("recipient", instance, "room", &first_id, None)
        .await;
    fixture.actor.handle_room_tick(Utc::now()).await;
    let (bytes, _) = typed().unwrap();
    assert!(String::from_utf8(bytes).unwrap().contains("two"));
    assert!(typed().is_none());

    // Unheard Terminal after Host takeover queues with UNHEARD_WORKER.
    let mut unheard = fresh("codex").await;
    unheard.actor.rooms.enabled = true;
    let session = unheard.actor.sessions.get_mut("recipient").unwrap();
    session.agent_identity.first_message_start = None;
    session.agent_identity.unheard = true;
    let mut typed = session.capture_test_input();
    let queued = tool(
        &mut unheard,
        "alera.propose_agent_message",
        propose("after"),
    )
    .await
    .unwrap();
    assert_eq!(queued["kind"], "messageQueued", "{queued}");
    assert_eq!(queued["reason"], UNHEARD_WORKER);
    assert!(typed().is_none());
}

#[tokio::test]
async fn accepted_work_and_stopped_silent_agents_queue_safely() {
    let native = id();
    let mut fixture = fresh("agy").await;
    fixture.actor.rooms.enabled = true;
    hook(&mut fixture, "agy", &native, "PreInvocation", "").await;
    let followed = tool(&mut fixture, "alera.follow_agent", target())
        .await
        .unwrap();
    let work_id = followed["assignmentId"].as_str().unwrap().to_owned();
    hook(&mut fixture, "agy", &native, "Stop", "First").await;
    let store = fixture.actor.runtime_store.clone();
    store
        .advance_bot_assignment(
            &work_id,
            BotAssignmentEvent::Accepted {
                by: BotAssignmentAccepter::Bot,
                evidence: "checked".into(),
            },
            Utc::now(),
        )
        .await
        .unwrap();
    agy_ask(&mut fixture, &native).await;
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    let mut typed = session.capture_test_input();
    let queued = tool(
        &mut fixture,
        "alera.propose_agent_message",
        propose("Follow-up on accepted"),
    )
    .await
    .unwrap();
    assert_eq!(queued["kind"], "messageQueued", "{queued}");
    assert_eq!(queued["assignmentId"], work_id);
    assert!(typed().is_none());
    hook(&mut fixture, "agy", &native, "PostToolUse", "").await;
    fixture.actor.handle_room_tick(Utc::now()).await;
    // Still busy inside agy, so wait until Stop.
    assert!(typed().is_none());
    hook(&mut fixture, "agy", &native, "Stop", "Ready").await;
    fixture.actor.handle_room_tick(Utc::now()).await;
    let (bytes, _) = typed().unwrap();
    assert!(String::from_utf8(bytes)
        .unwrap()
        .contains("Follow-up on accepted"));

    // A stopped silent agent sitting at a trust prompt must never bypass the gate.
    let mut silent = fresh("agy").await;
    silent.actor.rooms.enabled = true;
    let session = silent.actor.sessions.get_mut("recipient").unwrap();
    session.append_output(include_bytes!("first_message_samples/agy-1.ansi"));
    let mut typed = session.capture_test_input();
    let followed = tool(&mut silent, "alera.follow_agent", target())
        .await
        .unwrap();
    let queued = tool(
        &mut silent,
        "alera.message_worker",
        json!({"assignmentId": followed["assignmentId"], "text": "Do work"}),
    )
    .await
    .unwrap();
    assert_eq!(queued["kind"], "messageQueued", "{queued}");
    assert!(queued["reason"].as_str().unwrap().contains("trust"));
    assert!(typed().is_none());
    // Backdate updated_at past AFTER_INTERRUPT and verify the Stopped bypass still refuses.
    sqlx::query("UPDATE botAssignments SET updatedAt='2020-01-01T00:00:00.000Z' WHERE id=?")
        .bind(followed["assignmentId"].as_str().unwrap())
        .execute(silent.actor.runtime_store.pool())
        .await
        .unwrap();
    silent.actor.handle_room_tick(Utc::now()).await;
    assert!(typed().is_none());
}

#[tokio::test]
async fn close_and_agent_exit_notify_bot_while_restart_preserves_queue() {
    let native = id();
    // 1. Terminal close marks queued as failed and notifies the Bot.
    let mut closed = fresh("agy").await;
    closed.actor.rooms.enabled = true;
    hook(&mut closed, "agy", &native, "PreInvocation", "").await;
    let queued = tool(&mut closed, "alera.propose_agent_message", propose("Wait"))
        .await
        .unwrap();
    let msg_id = queued["messageId"].as_str().unwrap();
    closed
        .actor
        .handle_session_exit("recipient".into(), 1)
        .await;
    let store = closed.actor.runtime_store.clone();
    let msg = store.room_message(msg_id).await.unwrap().unwrap();
    assert_eq!(msg.delivery, Some(RoomDelivery::Failed));
    assert!(msg.problem.as_deref().unwrap().contains("Terminal closed"));
    let wakes = store.queued_bot_wakes().await.unwrap();
    assert!(wakes
        .iter()
        .any(|wake| wake.cause == BotWakeCause::Undelivered
            && wake.message_id.as_deref() == Some(msg_id)));

    // 2. Agent exit (SessionEnd) marks queued as failed and notifies the Bot.
    let mut exited = fresh("claude").await;
    exited.actor.rooms.enabled = true;
    hook(&mut exited, "claude", &native, "PermissionRequest", "").await;
    let queued = tool(&mut exited, "alera.propose_agent_message", propose("Wait"))
        .await
        .unwrap();
    let msg_id = queued["messageId"].as_str().unwrap();
    hook(&mut exited, "claude", &native, "SessionEnd", "").await;
    let store = exited.actor.runtime_store.clone();
    let msg = store.room_message(msg_id).await.unwrap().unwrap();
    assert_eq!(msg.delivery, Some(RoomDelivery::Failed));
    assert!(msg.problem.as_deref().unwrap().contains("Agent ended"));
    let wakes = store.queued_bot_wakes().await.unwrap();
    assert!(wakes
        .iter()
        .any(|wake| wake.cause == BotWakeCause::Undelivered
            && wake.message_id.as_deref() == Some(msg_id)));

    // 3. Host restart keeps queued messages intact and turns sending into uncertain.
    let mut restart = fresh("agy").await;
    restart.actor.rooms.enabled = true;
    hook(&mut restart, "agy", &native, "PreInvocation", "").await;
    let sending = tool(
        &mut restart,
        "alera.propose_agent_message",
        propose("In flight"),
    )
    .await
    .unwrap();
    let queued = tool(&mut restart, "alera.propose_agent_message", propose("Next"))
        .await
        .unwrap();
    let sending_id = sending["messageId"].as_str().unwrap();
    let queued_id = queued["messageId"].as_str().unwrap();
    let store = restart.actor.runtime_store.clone();
    store
        .move_room_message(
            sending_id,
            RoomDelivery::Queued,
            RoomDelivery::Sending,
            None,
        )
        .await
        .unwrap();
    restart.actor.dispose().await;
    // dispose() must not fail queued messages.
    assert_eq!(
        store
            .room_message(queued_id)
            .await
            .unwrap()
            .unwrap()
            .delivery,
        Some(RoomDelivery::Queued)
    );
    store.settle_interrupted_room_messages().await.unwrap();
    assert_eq!(
        store
            .room_message(sending_id)
            .await
            .unwrap()
            .unwrap()
            .delivery,
        Some(RoomDelivery::Uncertain)
    );
    assert_eq!(
        store
            .room_message(queued_id)
            .await
            .unwrap()
            .unwrap()
            .delivery,
        Some(RoomDelivery::Queued)
    );
}
