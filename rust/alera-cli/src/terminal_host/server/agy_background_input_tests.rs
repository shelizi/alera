use super::{hook, tool, working, Fixture};
use crate::agent_status::AgentHookEvent;
use crate::terminal_host::buffer::ScrollbackBuffer;
use crate::terminal_host::orchestration::agent_presence::AgentPresenceState;
use alera_core::runtime::{BotAssignmentState, RoomDelivery};
use serde_json::json;

const IDLE: &[u8] = include_bytes!("first_message_samples/agy-idle.ansi");
const LOADING: &[u8] = include_bytes!("first_message_samples/agy-loading.ansi");

fn instruct(text: &str) -> serde_json::Value {
    json!({"assignmentId":"assignment","text":text})
}

fn control() -> serde_json::Value {
    json!({
        "sessionId":"recipient",
        "expectedWorkspaceId":"workspace",
        "expectedTabId":"tab-recipient",
    })
}

fn paint(fixture: &mut Fixture, screen: &[u8]) {
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    session.buffer = ScrollbackBuffer::new(65536, &[]);
    if !screen.is_empty() {
        session.append_output(screen);
    }
}

/// Working because `fullyIdle` is false, with whatever screen the caller paints.
async fn background(screen: &[u8]) -> Fixture {
    let native = uuid::Uuid::new_v4().to_string();
    let mut fixture = working("agy").await;
    fixture.actor.rooms.enabled = true;
    fixture
        .actor
        .runtime_store
        .set_metadata(
            "settings.agents.agentStatusHooks",
            r#"{"agy":true}"#,
        )
        .await
        .unwrap();
    hook(&mut fixture, "agy", &native, "PreInvocation", "").await;
    let cwd = fixture.dir.path().to_owned();
    fixture
        .actor
        .handle_agent_hook_event(AgentHookEvent {
            terminal_session_id: "recipient".into(),
            workspace_id: "workspace".into(),
            tab_id: "tab-recipient".into(),
            agent_type: "agy".into(),
            event_name: Some("Stop".into()),
            payload: json!({
                "hook_event_name": "Stop",
                "session_id": native,
                "cwd": cwd,
                "fullyIdle": false,
                "lastAssistantMessage": "Still going",
            }),
        })
        .await;
    paint(&mut fixture, screen);
    fixture
}

#[tokio::test]
async fn an_empty_composer_takes_one_message_while_background_work_runs() {
    let mut fixture = background(IDLE).await;
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    let mut typed = session.capture_test_input();
    let sent = tool(
        &mut fixture,
        "alera.message_worker",
        instruct("ping background"),
    )
    .await
    .unwrap();
    assert_eq!(sent["kind"], "messageSent", "{sent}");
    let (bytes, enter) = typed().expect("the empty composer is typed into once");
    let text = String::from_utf8(bytes.clone()).unwrap();
    assert!(text.contains("ping background"), "{text}");
    assert!(!bytes.contains(&3));
    assert_eq!(enter, b"\r");
    assert!(typed().is_none());

    let second = tool(&mut fixture, "alera.message_worker", instruct("second ping"))
        .await
        .unwrap();
    assert_eq!(second["kind"], "messageQueued", "{second}");
    assert!(typed().is_none());

    let presence = fixture.actor.agent_presence.get("recipient").unwrap();
    assert_eq!(presence.state, AgentPresenceState::Working);
    let item = fixture
        .actor
        .runtime_store
        .bot_assignment("assignment")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(item.state, BotAssignmentState::Running);
    assert!(fixture
        .actor
        .runtime_store
        .queued_bot_wakes()
        .await
        .unwrap()
        .is_empty());
}

#[tokio::test]
async fn a_loading_screen_keeps_the_message_queued() {
    let mut fixture = background(LOADING).await;
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    let mut typed = session.capture_test_input();
    let queued = tool(&mut fixture, "alera.message_worker", instruct("wait here"))
        .await
        .unwrap();
    assert_eq!(queued["kind"], "messageQueued", "{queued}");
    assert!(typed().is_none());
}

#[tokio::test]
async fn send_now_types_into_an_empty_composer_without_ctrl_c() {
    let mut fixture = background(LOADING).await;
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    let mut typed = session.capture_test_input();
    let queued = tool(&mut fixture, "alera.message_worker", instruct("send this"))
        .await
        .unwrap();
    assert_eq!(queued["kind"], "messageQueued", "{queued}");
    assert!(typed().is_none());

    paint(&mut fixture, IDLE);
    let id = queued["messageId"].as_str().unwrap();
    fixture
        .actor
        .send_room_message_now(id, false)
        .await
        .unwrap();
    let (bytes, enter) = typed().expect("send now types the queued text");
    let text = String::from_utf8(bytes.clone()).unwrap();
    assert!(text.contains("send this"), "{text}");
    assert!(!bytes.contains(&3));
    assert!(!enter.contains(&3));
    assert_eq!(enter, b"\r");
    assert!(typed().is_none());
}

#[tokio::test]
async fn ctrl_c_is_not_sent_at_an_empty_composer() {
    let mut fixture = background(IDLE).await;
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    let mut typed = session.capture_test_input();
    let payload = control();
    for request in [1, 2] {
        let error = fixture
            .actor
            .queue_verified_agent_interrupt(1, request, &payload)
            .unwrap_err();
        assert!(
            error.to_string().contains("Nothing was sent"),
            "{error}"
        );
    }
    assert!(typed().is_none());
}

#[tokio::test]
async fn stopping_background_agy_does_not_send_ctrl_c() {
    let mut fixture = background(IDLE).await;
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    let mut typed = session.capture_test_input();
    let stopped = tool(
        &mut fixture,
        "alera.stop_assignment",
        json!({"assignmentId":"assignment"}),
    )
    .await
    .unwrap();
    assert_eq!(stopped["assignment"]["state"], "stopped");
    assert!(typed().is_none());
    let again = tool(
        &mut fixture,
        "alera.stop_assignment",
        json!({"assignmentId":"assignment"}),
    )
    .await
    .unwrap_err();
    assert!(again.contains("not active"), "{again}");
    assert!(typed().is_none());
}

#[tokio::test]
async fn a_running_turn_still_gets_one_ctrl_c() {
    let mut fixture = background(b"").await;
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    let mut typed = session.capture_test_input();
    fixture
        .actor
        .queue_verified_agent_interrupt(1, 1, &control())
        .unwrap();
    let (bytes, deferred) = typed().unwrap();
    assert_eq!(bytes, b"\x03");
    assert!(deferred.is_empty());
    assert!(typed().is_none());
}

#[tokio::test]
async fn the_exit_confirmation_takes_neither_ctrl_c_nor_text() {
    let mut fixture = background(b"press ctrl+c again to exit\r\n").await;
    assert!(!fixture.actor.agy_background_input_open("recipient"));
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    let mut typed = session.capture_test_input();
    let error = fixture
        .actor
        .queue_verified_agent_interrupt(1, 1, &control())
        .unwrap_err();
    assert!(error.to_string().contains("Nothing was sent"), "{error}");
    let queued = tool(&mut fixture, "alera.message_worker", instruct("not now"))
        .await
        .unwrap();
    assert_eq!(queued["kind"], "messageQueued", "{queued}");
    let id = queued["messageId"].as_str().unwrap().to_owned();
    fixture
        .actor
        .send_room_message_now(&id, false)
        .await
        .unwrap();
    assert!(typed().is_none());
    let stored = fixture
        .actor
        .runtime_store
        .room_message(&id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stored.delivery, Some(RoomDelivery::Queued));
    assert!(stored
        .problem
        .unwrap_or_default()
        .contains("Nothing was sent"));
}
