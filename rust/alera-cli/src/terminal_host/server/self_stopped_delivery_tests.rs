use super::super::bot_quota_recovery::QUOTA_MENU_WORKER;
use super::super::bot_work_requests_tests::tool;
use super::super::bot_worker_dispatch_tests::Fixture;
use super::super::bot_worker_tracking_tests::{hook, working, working_on};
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
const CODEX_IDLE: &[u8] = include_bytes!("first_message_samples/codex-3.ansi");
const CODEX_REVIEW: &[u8] = include_bytes!("first_message_samples/codex-1.ansi");

async fn setup(
    agent: &str,
    screen: &[u8],
) -> (Fixture, Box<dyn FnMut() -> Option<(Vec<u8>, Vec<u8>)>>) {
    let mut fixture = working(agent).await;
    let typed = setup_session(&mut fixture, screen).await;
    (fixture, typed)
}

async fn setup_assignment(
    agent: &str,
    screen: &[u8],
    assignment_id: &str,
) -> (Fixture, Box<dyn FnMut() -> Option<(Vec<u8>, Vec<u8>)>>) {
    let mut fixture = working_on(assignment_id, agent).await;
    let typed = setup_session(&mut fixture, screen).await;
    (fixture, typed)
}

async fn setup_session(
    fixture: &mut Fixture,
    screen: &[u8],
) -> Box<dyn FnMut() -> Option<(Vec<u8>, Vec<u8>)>> {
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
    Box::new(session.capture_test_input())
}

fn worker_target() -> Value {
    json!({"target":{"kind":"assignment","id":"assignment"}})
}

fn worker_target_for(assignment_id: &str) -> Value {
    json!({"target":{"kind":"assignment","id":assignment_id}})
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
    backdate_assignment_for(fixture, "assignment").await;
}

async fn backdate_assignment_for(fixture: &Fixture, assignment_id: &str) {
    sqlx::query(
        "UPDATE botAssignments SET updatedAt='2020-01-01T00:00:00.000Z' WHERE id=?",
    )
    .bind(assignment_id)
    .execute(fixture.actor.runtime_store.pool())
    .await
    .unwrap();
}

async fn set_assignment_state(fixture: &Fixture, state: &str) {
    sqlx::query("UPDATE botAssignments SET state=? WHERE id='assignment'")
        .bind(state)
        .execute(fixture.actor.runtime_store.pool())
        .await
        .unwrap();
}

async fn finish_first_send(fixture: &mut Fixture, message: &Value) {
    let id = message["id"].as_str().unwrap().to_owned();
    fixture
        .actor
        .agent_presence
        .revoke_management_input("recipient");
    fixture.actor.finish_room_worker_message(&id, None).await;
}

async fn assert_sends_once_then_queues(
    fixture: &mut Fixture,
    typed: &mut dyn FnMut() -> Option<(Vec<u8>, Vec<u8>)>,
    first: &Value,
    expected_text: &str,
    label: &str,
) {
    assert_sends_once_then_queues_for(
        fixture,
        typed,
        first,
        expected_text,
        label,
        "assignment",
    )
    .await;
}

async fn assert_sends_once_then_queues_for(
    fixture: &mut Fixture,
    typed: &mut dyn FnMut() -> Option<(Vec<u8>, Vec<u8>)>,
    first: &Value,
    expected_text: &str,
    label: &str,
    assignment_id: &str,
) {
    let (bytes, enter) = typed().unwrap_or_else(|| panic!("{label}: expected message send"));
    assert!(
        String::from_utf8(bytes).unwrap().contains(expected_text),
        "{label}"
    );
    assert_eq!(enter, b"\r", "{label}");
    assert!(typed().is_none(), "{label}");
    assert_eq!(
        state(fixture, first).await,
        Some(RoomDelivery::Sending),
        "{label}"
    );

    finish_first_send(fixture, first).await;
    let second = post(fixture, "Second message", worker_target_for(assignment_id))
        .await
        .unwrap();
    assert!(typed().is_none(), "{label}: must send only once");
    assert_eq!(
        state(fixture, &second).await,
        Some(RoomDelivery::Queued),
        "{label}"
    );
    assert!(
        message_problem(fixture, &second)
            .await
            .unwrap_or_default()
            .contains("was interrupted"),
        "{label}"
    );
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
    assert!(message_problem(&fixture, &second)
        .await
        .unwrap_or_default()
        .contains("was interrupted"));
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
async fn stopped_interrupted_worker_sends_once_after_delay() {
    // 1. Unrecognizable screen after Claude interrupt still sends after AFTER_INTERRUPT.
    let (mut claude, mut typed) = setup("claude", b"").await;
    hook(&mut claude, "claude", NATIVE, "UserPromptSubmit", "").await;
    hook(&mut claude, "claude", NATIVE, "Interrupt", "").await;
    let first = post(&mut claude, "Continue", worker_target())
        .await
        .unwrap();
    assert!(typed().is_none());
    assert_eq!(state(&claude, &first).await, Some(RoomDelivery::Queued));
    assert!(message_problem(&claude, &first)
        .await
        .unwrap_or_default()
        .contains("was interrupted"));
    backdate_assignment(&claude).await;
    claude.actor.handle_room_tick(Utc::now()).await;
    assert_sends_once_then_queues(&mut claude, &mut *typed, &first, "Continue", "claude blank")
        .await;

    // 2. User pressed Esc before Devin emitted OSC 7501 state=error; not self-stopped,
    //    but Stopped worker with clean idle composer sends once after AFTER_INTERRUPT.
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
    let first = post(&mut devin, "Go ahead", worker_target()).await.unwrap();
    assert_sends_once_then_queues(&mut devin, &mut *typed, &first, "Go ahead", "devin esc").await;
}

#[tokio::test]
async fn interrupted_active_worker_sends_once_on_empty_composer() {
    // 1. Running worker with agy USER_CANCELED on empty composer.
    let (mut agy, mut typed) = setup("agy", AGY_IDLE).await;
    hook(&mut agy, "agy", NATIVE, "PreInvocation", "").await;
    send_hook(
        &mut agy,
        "agy",
        "Stop",
        json!({"terminationReason": "TERMINATION_REASON_USER_CANCELED"}),
    )
    .await;
    set_assignment_state(&agy, "running").await;
    let first = post(&mut agy, "Continue", worker_target()).await.unwrap();
    assert_sends_once_then_queues(&mut agy, &mut *typed, &first, "Continue", "agy running").await;

    // 2. Reported worker with Claude Interrupt on empty composer.
    let (mut claude, mut typed) = setup("claude", CLAUDE_IDLE).await;
    hook(&mut claude, "claude", NATIVE, "UserPromptSubmit", "").await;
    hook(&mut claude, "claude", NATIVE, "Stop", "").await;
    hook(&mut claude, "claude", NATIVE, "Interrupt", "").await;
    let item = claude
        .actor
        .runtime_store
        .bot_assignment("assignment")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(item.state, BotAssignmentState::Reported);
    let first = post(&mut claude, "Continue", worker_target())
        .await
        .unwrap();
    assert_sends_once_then_queues(
        &mut claude,
        &mut *typed,
        &first,
        "Continue",
        "claude reported",
    )
    .await;

    // 3. Accepted worker with Grok StopCancelled: two messages queued while Reported,
    //    then accepted before the empty composer appears.
    let (mut grok, mut typed) = setup("grok", b"").await;
    hook(&mut grok, "grok", NATIVE, "UserPromptSubmit", "").await;
    hook(&mut grok, "grok", NATIVE, "Stop", "").await;
    hook(&mut grok, "grok", NATIVE, "StopCancelled", "").await;
    let first = post(&mut grok, "Continue", worker_target()).await.unwrap();
    let second = post(&mut grok, "Second message", worker_target())
        .await
        .unwrap();
    assert!(typed().is_none());
    set_assignment_state(&grok, "accepted").await;
    let session = grok.actor.sessions.get_mut("recipient").unwrap();
    session.buffer = ScrollbackBuffer::new(65536, &[]);
    session.append_output(GROK_IDLE);
    grok.actor.handle_room_tick(Utc::now()).await;
    let (bytes, enter) = typed().expect("grok accepted: expected message send");
    assert!(String::from_utf8(bytes).unwrap().contains("Continue"));
    assert_eq!(enter, b"\r");
    assert!(typed().is_none());
    assert_eq!(state(&grok, &first).await, Some(RoomDelivery::Sending));
    finish_first_send(&mut grok, &first).await;
    grok.actor.handle_room_tick(Utc::now()).await;
    assert!(typed().is_none(), "grok accepted: must send only once");
    assert_eq!(state(&grok, &second).await, Some(RoomDelivery::Queued));
    assert!(message_problem(&grok, &second)
        .await
        .unwrap_or_default()
        .contains("was interrupted"));
}

#[tokio::test]
async fn interrupted_worker_with_draft_or_unverified_screen_stays_queued() {
    // 1. Stopped workers with confirmed draft text stay queued even past AFTER_INTERRUPT.
    for (label, agent, idle) in [
        ("claude", "claude", CLAUDE_IDLE),
        ("devin", "devin", DEVIN_IDLE),
        ("codex", "codex", CODEX_IDLE),
    ] {
        let mut draft = idle.to_vec();
        draft.extend_from_slice(b"\x1b[mhalf typed");
        let (mut fixture, mut typed) = setup(agent, &draft).await;
        if agent == "devin" {
            hook(&mut fixture, agent, NATIVE, "UserPromptSubmit", "").await;
            let esc = base64::engine::general_purpose::STANDARD.encode(b"\x1b");
            fixture
                .actor
                .queue_terminal_input(1, 1, &json!({"sessionId": "recipient", "dataBase64": esc}))
                .unwrap();
            let _ = typed();
            send_devin_osc_error(&mut fixture, "Model returned no response").await;
        } else {
            hook(&mut fixture, agent, NATIVE, "UserPromptSubmit", "").await;
            hook(&mut fixture, agent, NATIVE, "Interrupt", "").await;
        }
        backdate_assignment(&fixture).await;
        let msg = post(&mut fixture, "Wait", worker_target()).await.unwrap();
        assert!(typed().is_none(), "{label} stopped draft");
        assert_eq!(
            state(&fixture, &msg).await,
            Some(RoomDelivery::Queued),
            "{label} stopped draft"
        );
        assert!(
            message_problem(&fixture, &msg)
                .await
                .unwrap_or_default()
                .contains("was interrupted"),
            "{label} stopped draft"
        );
    }

    // 2. Reported worker with unrecognized screen stays queued until composer is clear.
    let (mut reported, mut typed) = setup("claude", b"").await;
    hook(&mut reported, "claude", NATIVE, "UserPromptSubmit", "").await;
    hook(&mut reported, "claude", NATIVE, "Stop", "").await;
    hook(&mut reported, "claude", NATIVE, "Interrupt", "").await;
    let msg = post(&mut reported, "Wait", worker_target()).await.unwrap();
    assert!(typed().is_none());
    assert_eq!(state(&reported, &msg).await, Some(RoomDelivery::Queued));
    assert!(message_problem(&reported, &msg)
        .await
        .unwrap_or_default()
        .contains("was interrupted"));

    // Clearing into a verified empty composer allows the queued message to send once.
    let session = reported.actor.sessions.get_mut("recipient").unwrap();
    session.buffer = ScrollbackBuffer::new(65536, &[]);
    session.append_output(CLAUDE_IDLE);
    reported.actor.handle_room_tick(Utc::now()).await;
    assert_sends_once_then_queues(&mut reported, &mut *typed, &msg, "Wait", "reported cleared")
        .await;

    // 3. Running worker with draft text stays queued.
    let mut draft = CLAUDE_IDLE.to_vec();
    draft.extend_from_slice(b"\x1b[mhalf typed");
    let (mut running, mut typed) = setup("claude", &draft).await;
    hook(&mut running, "claude", NATIVE, "UserPromptSubmit", "").await;
    hook(&mut running, "claude", NATIVE, "Interrupt", "").await;
    set_assignment_state(&running, "running").await;
    let msg = post(&mut running, "Wait", worker_target()).await.unwrap();
    assert!(typed().is_none());
    assert_eq!(state(&running, &msg).await, Some(RoomDelivery::Queued));
    assert!(message_problem(&running, &msg)
        .await
        .unwrap_or_default()
        .contains("was interrupted"));
}

#[tokio::test]
async fn stopped_or_interrupted_worker_on_menu_does_not_send() {
    for (label, agent, screen, expected) in [
        ("trust", "devin", DEVIN_TRUST.to_vec(), "trust this project or folder"),
        ("review", "codex", CODEX_REVIEW.to_vec(), "review Hooks"),
        (
            "login",
            "devin",
            [
                DEVIN_IDLE,
                &b"\x1b[16;1H\x1b[KPlease sign in\x1b[13;3H"[..],
            ]
            .concat(),
            "sign in",
        ),
        (
            "confirm",
            "devin",
            [
                DEVIN_IDLE,
                &b"\x1b[16;1H\x1b[KDo you want to proceed?\x1b[13;3H"[..],
            ]
            .concat(),
            "user confirmation",
        ),
        (
            "quota",
            "devin",
            [
                DEVIN_IDLE,
                &b"\x1b[16;1H\x1b[KRate limit exceeded\r\n> 1. Upgrade to Pro\r\n2. Switch model\x1b[13;3H"[..],
            ]
            .concat(),
            QUOTA_MENU_WORKER,
        ),
    ] {
        let (mut fixture, mut typed) = setup(agent, &screen).await;
        hook(&mut fixture, agent, NATIVE, "UserPromptSubmit", "").await;
        if agent == "devin" {
            let esc = base64::engine::general_purpose::STANDARD.encode(b"\x1b");
            fixture
                .actor
                .queue_terminal_input(1, 1, &json!({"sessionId": "recipient", "dataBase64": esc}))
                .unwrap();
            let _ = typed();
            send_devin_osc_error(&mut fixture, "Model returned no response").await;
        } else {
            hook(&mut fixture, agent, NATIVE, "Interrupt", "").await;
        }
        backdate_assignment(&fixture).await;
        let msg = post(&mut fixture, "Wait", worker_target()).await.unwrap();
        assert!(typed().is_none(), "{label}");
        assert_eq!(
            state(&fixture, &msg).await,
            Some(RoomDelivery::Queued),
            "{label}"
        );
        let problem = message_problem(&fixture, &msg).await.unwrap_or_default();
        assert!(problem.contains(expected), "{label}: {problem}");
    }

    // Reported interrupted worker sitting on a trust screen does not send either.
    let (mut reported, mut typed) = setup("claude", DEVIN_TRUST).await;
    hook(&mut reported, "claude", NATIVE, "UserPromptSubmit", "").await;
    hook(&mut reported, "claude", NATIVE, "Stop", "").await;
    hook(&mut reported, "claude", NATIVE, "Interrupt", "").await;
    let msg = post(&mut reported, "Wait", worker_target()).await.unwrap();
    assert!(typed().is_none());
    assert_eq!(state(&reported, &msg).await, Some(RoomDelivery::Queued));
    assert!(message_problem(&reported, &msg)
        .await
        .unwrap_or_default()
        .contains("trust this project or folder"));
}

#[tokio::test]
async fn codex_stopped_by_alera_sends_once_after_delay() {
    let assignment_id = "550e8400-e29b-41d4-a716-446655440100";
    let (mut fixture, mut typed) = setup_assignment("codex", CODEX_IDLE, assignment_id).await;
    hook(&mut fixture, "codex", NATIVE, "UserPromptSubmit", "").await;
    let stopped = tool(
        &mut fixture,
        "alera.stop_assignment",
        json!({"assignmentId": assignment_id}),
    )
    .await
    .unwrap();
    assert_eq!(stopped["assignment"]["state"], "stopped");
    let _ = typed();

    send_hook(&mut fixture, "codex", "Interrupt", json!({})).await;
    let presence = fixture.actor.agent_presence.get("recipient").unwrap();
    assert_eq!(presence.interrupted, Some(true));
    assert!(!fixture.actor.agent_presence.is_self_stopped("recipient"));

    let first = post(
        &mut fixture,
        "New instruction",
        worker_target_for(assignment_id),
    )
        .await
        .unwrap();
    assert!(typed().is_none(), "waits during AFTER_INTERRUPT");
    assert_eq!(state(&fixture, &first).await, Some(RoomDelivery::Queued));
    assert!(message_problem(&fixture, &first)
        .await
        .unwrap_or_default()
        .contains("was interrupted"));

    backdate_assignment_for(&fixture, assignment_id).await;
    fixture.actor.handle_room_tick(Utc::now()).await;
    assert_sends_once_then_queues_for(
        &mut fixture,
        &mut *typed,
        &first,
        "New instruction",
        "codex stopped by alera",
        assignment_id,
    )
    .await;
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
    phone
        .actor
        .rooms
        .warm
        .note_input("recipient", b"draft", false);
    let msg = post(&mut phone, "Continue", worker_target()).await.unwrap();
    assert!(typed().is_none());
    assert_eq!(state(&phone, &msg).await, Some(RoomDelivery::Queued));
    assert_eq!(
        message_problem(&phone, &msg).await.as_deref(),
        Some(PHONE_WRITES)
    );
}
