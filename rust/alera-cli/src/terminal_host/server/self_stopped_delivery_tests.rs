use super::super::bot_quota_recovery::QUOTA_MENU_WORKER;
use super::super::bot_worker_dispatch_tests::Fixture;
use super::super::bot_worker_tracking_tests::{hook, working};
use super::super::room_delivery::{PHONE_WRITES, SELF_STOPPED_UNVERIFIED};
use super::{post, state};
use crate::agent_status::AgentHookEvent;
use crate::terminal_host::buffer::ScrollbackBuffer;
use crate::terminal_host::orchestration::agent_presence::AgentPresenceState;
use crate::terminal_host::session::SessionDriver;
use alera_core::runtime::{BotAssignmentState, RoomDelivery};
use base64::Engine as _;
use chrono::Utc;
use serde_json::{json, Value};

const NATIVE: &str = "550e8400-e29b-41d4-a716-446655440099";
const DEVIN_IDLE: &[u8] = include_bytes!("first_message_samples/devin-idle.ansi");
const DEVIN_TRUST: &[u8] = include_bytes!("first_message_samples/devin-trust.ansi");
const CLAUDE_IDLE: &[u8] = include_bytes!("first_message_samples/claude-idle.ansi");
const AGY_IDLE: &[u8] = include_bytes!("first_message_samples/agy-idle.ansi");
const GROK_IDLE: &[u8] = include_bytes!("first_message_samples/grok-1.ansi");

async fn setup(
    agent: &str,
    screen: &[u8],
) -> (Fixture, Box<dyn FnMut() -> Option<(Vec<u8>, Vec<u8>)>>) {
    let mut fixture = working(agent).await;
    fixture.actor.rooms.enabled = true;
    fixture
        .actor
        .runtime_store
        .set_metadata(
            "settings.agents.agentStatusHooks",
            r#"{"claude":true,"codex":true,"copilot":true,"agy":true,"devin":true,"grok":true,"vibe":true}"#,
        )
        .await
        .unwrap();
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    session.buffer = ScrollbackBuffer::new(65536, &[]);
    session.append_output(screen);
    let typed = session.capture_test_input();
    (fixture, typed)
}

fn worker_target() -> Value {
    json!({"target":{"kind":"assignment","id":"assignment"}})
}

async fn message_problem(fixture: &Fixture, message: &Value) -> Option<String> {
    let id = message["id"].as_str().unwrap();
    fixture
        .actor
        .runtime_store
        .room_message(id)
        .await
        .unwrap()
        .unwrap()
        .problem
}

async fn backdate_assignment(fixture: &Fixture) {
    sqlx::query("UPDATE botAssignments SET updatedAt='2020-01-01T00:00:00.000Z' WHERE id='assignment'")
        .execute(fixture.actor.runtime_store.pool())
        .await
        .unwrap();
}

async fn send_hook(fixture: &mut Fixture, agent: &str, name: &str, extra: Value) {
    let mut payload = extra;
    payload["hook_event_name"] = json!(name);
    payload["session_id"] = json!(NATIVE);
    payload["cwd"] = json!(fixture.dir.path());
    fixture
        .actor
        .handle_agent_hook_event(AgentHookEvent {
            terminal_session_id: "recipient".into(),
            workspace_id: "workspace".into(),
            tab_id: "tab-recipient".into(),
            agent_type: agent.into(),
            event_name: Some(name.into()),
            payload,
        })
        .await;
}

async fn send_devin_osc_error(fixture: &mut Fixture, reason: &str) {
    let seq = format!("\x1b]7501;state=error:reason={reason}\x07");
    fixture
        .actor
        .handle_pty_output("recipient".into(), seq.into_bytes())
        .await;
}

#[tokio::test]
async fn devin_empty_error_turn_auto_sends_once_and_queues_follow_up() {
    let (mut fixture, mut typed) = setup("devin", DEVIN_IDLE).await;
    hook(&mut fixture, "devin", NATIVE, "UserPromptSubmit", "").await;
    send_devin_osc_error(&mut fixture, "Model returned no response").await;

    let presence = fixture.actor.agent_presence.get("recipient").unwrap();
    assert_eq!(presence.state, AgentPresenceState::Done);
    assert_eq!(presence.interrupted, Some(true));
    assert!(fixture.actor.agent_presence.is_self_stopped("recipient"));
    let item = fixture
        .actor
        .runtime_store
        .bot_assignment("assignment")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(item.state, BotAssignmentState::Stopped);

    let first = post(&mut fixture, "Continue", worker_target())
        .await
        .unwrap();
    let (bytes, enter) = typed().expect("empty self-stopped Devin composer receives message");
    assert!(String::from_utf8(bytes).unwrap().contains("Continue"));
    assert_eq!(enter, b"\r");
    assert!(typed().is_none());
    assert_eq!(state(&fixture, &first).await, Some(RoomDelivery::Sending));
    assert!(!fixture.actor.agent_presence.is_self_stopped("recipient"));

    let first_id = first["id"].as_str().unwrap().to_owned();
    fixture
        .actor
        .agent_presence
        .revoke_management_input("recipient");
    fixture
        .actor
        .finish_room_worker_message(&first_id, None)
        .await;
    let second = post(&mut fixture, "Second message", worker_target())
        .await
        .unwrap();
    assert!(typed().is_none(), "must auto-send only once per self-stop");
    assert_eq!(state(&fixture, &second).await, Some(RoomDelivery::Queued));
    assert!(
        message_problem(&fixture, &second)
            .await
            .unwrap_or_default()
            .contains("was interrupted")
    );
}

#[tokio::test]
async fn reported_worker_with_osc_error_auto_sends_on_empty_composer() {
    let (mut fixture, mut typed) = setup("devin", DEVIN_IDLE).await;
    hook(&mut fixture, "devin", NATIVE, "UserPromptSubmit", "").await;
    hook(&mut fixture, "devin", NATIVE, "Stop", "").await;
    send_devin_osc_error(&mut fixture, "Model returned no response").await;

    let item = fixture
        .actor
        .runtime_store
        .bot_assignment("assignment")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(item.state, BotAssignmentState::Reported);
    assert!(fixture.actor.agent_presence.is_self_stopped("recipient"));

    let msg = post(&mut fixture, "Continue", worker_target())
        .await
        .unwrap();
    let (bytes, enter) = typed().expect("reported worker receives auto-send");
    assert!(String::from_utf8(bytes).unwrap().contains("Continue"));
    assert_eq!(enter, b"\r");
    assert!(typed().is_none());
    assert_eq!(state(&fixture, &msg).await, Some(RoomDelivery::Sending));
}

#[tokio::test]
async fn stop_failure_auto_sends_on_empty_claude_composer() {
    let (mut fixture, mut typed) = setup("claude", CLAUDE_IDLE).await;
    hook(&mut fixture, "claude", NATIVE, "UserPromptSubmit", "").await;
    send_hook(
        &mut fixture,
        "claude",
        "StopFailure",
        json!({"last_assistant_message": "API Error: empty response"}),
    )
    .await;
    assert!(fixture.actor.agent_presence.is_self_stopped("recipient"));

    let msg = post(&mut fixture, "Retry step", worker_target())
        .await
        .unwrap();
    let (bytes, enter) = typed().expect("empty Claude composer receives message");
    assert!(String::from_utf8(bytes).unwrap().contains("Retry step"));
    assert_eq!(enter, b"\r");
    assert!(typed().is_none());
    assert_eq!(state(&fixture, &msg).await, Some(RoomDelivery::Sending));
}

#[tokio::test]
async fn user_interrupts_stay_queued_even_after_delay() {
    // 1. Claude user interrupt.
    let (mut claude, mut typed) = setup("claude", CLAUDE_IDLE).await;
    hook(&mut claude, "claude", NATIVE, "UserPromptSubmit", "").await;
    hook(&mut claude, "claude", NATIVE, "Interrupt", "").await;
    backdate_assignment(&claude).await;
    let msg = post(&mut claude, "Wait", worker_target()).await.unwrap();
    assert!(typed().is_none());
    assert_eq!(state(&claude, &msg).await, Some(RoomDelivery::Queued));
    assert!(message_problem(&claude, &msg)
        .await
        .unwrap_or_default()
        .contains("was interrupted"));

    // 2. agy USER_CANCELED stop.
    let (mut agy, mut typed) = setup("agy", AGY_IDLE).await;
    hook(&mut agy, "agy", NATIVE, "PreInvocation", "").await;
    send_hook(
        &mut agy,
        "agy",
        "Stop",
        json!({"terminationReason": "TERMINATION_REASON_USER_CANCELED"}),
    )
    .await;
    backdate_assignment(&agy).await;
    let msg = post(&mut agy, "Wait", worker_target()).await.unwrap();
    assert!(typed().is_none());
    assert_eq!(state(&agy, &msg).await, Some(RoomDelivery::Queued));
    assert!(message_problem(&agy, &msg)
        .await
        .unwrap_or_default()
        .contains("was interrupted"));

    // 3. Grok StopCancelled (user interrupt or declined permission).
    let (mut grok, mut typed) = setup("grok", GROK_IDLE).await;
    hook(&mut grok, "grok", NATIVE, "UserPromptSubmit", "").await;
    hook(&mut grok, "grok", NATIVE, "StopCancelled", "").await;
    backdate_assignment(&grok).await;
    let msg = post(&mut grok, "Wait", worker_target()).await.unwrap();
    assert!(typed().is_none());
    assert_eq!(state(&grok, &msg).await, Some(RoomDelivery::Queued));
    assert!(message_problem(&grok, &msg)
        .await
        .unwrap_or_default()
        .contains("was interrupted"));

    // 4. User pressed Esc before Devin emitted OSC 7501 state=error.
    let (mut devin, mut typed) = setup("devin", DEVIN_IDLE).await;
    hook(&mut devin, "devin", NATIVE, "UserPromptSubmit", "").await;
    let esc = base64::engine::general_purpose::STANDARD.encode(b"\x1b");
    devin
        .actor
        .queue_terminal_input(1, 1, &json!({"sessionId": "recipient", "dataBase64": esc}))
        .unwrap();
    let _ = typed();
    send_devin_osc_error(&mut devin, "Model returned no response").await;
    assert!(!devin.actor.agent_presence.is_self_stopped("recipient"));
    backdate_assignment(&devin).await;
    let msg = post(&mut devin, "Wait", worker_target()).await.unwrap();
    assert!(typed().is_none());
    assert_eq!(state(&devin, &msg).await, Some(RoomDelivery::Queued));
    assert!(message_problem(&devin, &msg)
        .await
        .unwrap_or_default()
        .contains("was interrupted"));
}

#[tokio::test]
async fn draft_text_stays_queued_then_auto_sends_when_cleared() {
    let mut draft = DEVIN_IDLE.to_vec();
    draft.extend_from_slice(b"\x1b[mhalf typed");
    let (mut fixture, mut typed) = setup("devin", &draft).await;
    hook(&mut fixture, "devin", NATIVE, "UserPromptSubmit", "").await;
    send_devin_osc_error(&mut fixture, "Model returned no response").await;

    let msg = post(&mut fixture, "Continue", worker_target())
        .await
        .unwrap();
    assert!(typed().is_none());
    assert_eq!(state(&fixture, &msg).await, Some(RoomDelivery::Queued));
    assert_eq!(
        message_problem(&fixture, &msg).await.as_deref(),
        Some(SELF_STOPPED_UNVERIFIED)
    );

    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    session.buffer = ScrollbackBuffer::new(65536, &[]);
    session.append_output(DEVIN_IDLE);
    fixture.actor.handle_room_tick(Utc::now()).await;
    let (bytes, enter) = typed().expect("sends once composer is cleared");
    assert!(String::from_utf8(bytes).unwrap().contains("Continue"));
    assert_eq!(enter, b"\r");
    assert!(typed().is_none());
    assert_eq!(state(&fixture, &msg).await, Some(RoomDelivery::Sending));
}

#[tokio::test]
async fn menus_and_unverified_screens_do_not_send() {
    for (label, screen, expected) in [
        ("trust", DEVIN_TRUST.to_vec(), "trust this project or folder"),
        (
            "login",
            [
                DEVIN_IDLE,
                &b"\x1b[16;1H\x1b[KPlease sign in\x1b[13;3H"[..],
            ]
            .concat(),
            "sign in",
        ),
        (
            "confirm",
            [
                DEVIN_IDLE,
                &b"\x1b[16;1H\x1b[KDo you want to proceed?\x1b[13;3H"[..],
            ]
            .concat(),
            "user confirmation",
        ),
        (
            "quota",
            [
                DEVIN_IDLE,
                &b"\x1b[16;1H\x1b[KRate limit exceeded\r\n> 1. Upgrade to Pro\r\n2. Switch model\x1b[13;3H"[..],
            ]
            .concat(),
            QUOTA_MENU_WORKER,
        ),
    ] {
        let (mut fixture, mut typed) = setup("devin", &screen).await;
        hook(&mut fixture, "devin", NATIVE, "UserPromptSubmit", "").await;
        send_devin_osc_error(&mut fixture, "Model returned no response").await;
        let msg = post(&mut fixture, "Continue", worker_target())
            .await
            .unwrap();
        assert!(typed().is_none(), "{label}");
        assert_eq!(
            state(&fixture, &msg).await,
            Some(RoomDelivery::Queued),
            "{label}"
        );
        let problem = message_problem(&fixture, &msg).await.unwrap_or_default();
        assert!(problem.contains(expected), "{label}: {problem}");
    }

    // Agent without a verified idle composer sample fails closed with exact reason.
    let (mut vibe, mut typed) = setup("vibe", b"").await;
    send_hook(&mut vibe, "vibe", "pre_agent", json!({"prompt": "Ship"})).await;
    send_hook(
        &mut vibe,
        "vibe",
        "notification",
        json!({"notification_type": "turn_failed"}),
    )
    .await;
    let msg = post(&mut vibe, "Continue", worker_target()).await.unwrap();
    assert!(typed().is_none());
    assert_eq!(state(&vibe, &msg).await, Some(RoomDelivery::Queued));
    assert_eq!(
        message_problem(&vibe, &msg).await.as_deref(),
        Some(SELF_STOPPED_UNVERIFIED)
    );

    // Phone draft still holds delivery.
    let (mut phone, mut typed) = setup("devin", DEVIN_IDLE).await;
    hook(&mut phone, "devin", NATIVE, "UserPromptSubmit", "").await;
    send_devin_osc_error(&mut phone, "Model returned no response").await;
    phone.actor.sessions.get_mut("recipient").unwrap().driver = SessionDriver::Mobile {
        client_id: 7,
        device_id: "phone".into(),
        device_name: "Phone".into(),
    };
    phone.actor.rooms.warm.note_input("recipient", b"draft", false);
    let msg = post(&mut phone, "Continue", worker_target()).await.unwrap();
    assert!(typed().is_none());
    assert_eq!(state(&phone, &msg).await, Some(RoomDelivery::Queued));
    assert_eq!(
        message_problem(&phone, &msg).await.as_deref(),
        Some(PHONE_WRITES)
    );
}
