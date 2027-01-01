use super::super::actor_test_harness::mobile_client;
use super::super::bot_worker_dispatch_tests::Fixture;
use super::super::bot_worker_tracking_tests::working;
use super::super::ClientHandle;
use super::*;
use crate::agent_status::AgentHookEvent;
use alera_core::runtime::{BotWakeCause, RoomOption, RoomQuestion};
use base64::Engine as _;
use serde_json::json;

const APP: u64 = 1;
const CLI: u64 = 2;
const PHONE: u64 = 3;

/// A worker at work whose card waits for input in its Terminal.
async fn waiting_card() -> (Fixture, String) {
    let mut fixture = working("claude").await;
    let (phone, _) = ClientHandle::test_channels();
    fixture
        .actor
        .clients
        .insert(PHONE, mobile_client(phone, "one"));
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    // Nothing reads it; the queue only has to accept the writes.
    let _receipts = Box::leak(Box::new(session.capture_test_input()));
    for client in [APP, CLI, PHONE] {
        session.attach(client);
    }
    let store = fixture.actor.runtime_store.clone();
    let item = store.bot_assignment("assignment").await.unwrap().unwrap();
    let asked = RoomQuestion {
        question: "Deploy?".into(),
        multiple: false,
        options: ["A", "B"]
            .map(|label| RoomOption {
                label: label.into(),
                description: String::new(),
            })
            .into(),
    };
    store
        .post_worker_question(&item, &[asked], Utc::now())
        .await
        .unwrap();
    let card = store.waiting_room_questions(10).await.unwrap()[0]
        .id
        .clone();
    store
        .set_question_waits_for(&card, "assignment")
        .await
        .unwrap();
    (fixture, card)
}

async fn submit(fixture: &mut Fixture, client: u64, words: &str) {
    let data = base64::engine::general_purpose::STANDARD.encode(format!("{words}\r"));
    fixture
        .actor
        .queue_terminal_input(
            client,
            1,
            &json!({"sessionId":"recipient","dataBase64":data}),
        )
        .unwrap();
    let payload = json!({"hook_event_name":"UserPromptSubmit","session_id":"c1",
        "cwd":fixture.dir.path(),"prompt":words});
    fixture
        .actor
        .handle_agent_hook_event(AgentHookEvent {
            terminal_session_id: "recipient".into(),
            workspace_id: "workspace".into(),
            tab_id: "tab-recipient".into(),
            agent_type: "claude".into(),
            event_name: Some("UserPromptSubmit".into()),
            payload,
        })
        .await;
}

/// The requirements, the notices about input and whether the card is open.
async fn seen(fixture: &Fixture, card: &str) -> (usize, Vec<BotWakeCause>, bool) {
    let store = &fixture.actor.runtime_store;
    let all = store.bot_requirements("assignment").await.unwrap();
    let wakes = store.queued_bot_wakes().await.unwrap();
    let causes = wakes
        .iter()
        .map(|wake| wake.cause)
        .filter(|cause| {
            matches!(
                cause,
                BotWakeCause::UserTyped
                    | BotWakeCause::TerminalAnswered
                    | BotWakeCause::UnconfirmedInput
            )
        })
        .collect();
    let questions = store.room_questions(card).await.unwrap().unwrap();
    (all.len(), causes, questions.open)
}

#[tokio::test]
async fn a_command_line_that_attaches_says_nothing_for_the_user() {
    let (mut fixture, card) = waiting_card().await;
    submit(&mut fixture, CLI, "you may deploy").await;
    assert_eq!(seen(&fixture, &card).await, (1, Vec::new(), true));
}

#[tokio::test]
async fn a_local_app_is_only_input_of_unknown_source() {
    let (mut fixture, card) = waiting_card().await;
    submit(&mut fixture, APP, "you may deploy").await;
    let expected = (1, vec![BotWakeCause::UnconfirmedInput], true);
    assert_eq!(seen(&fixture, &card).await, expected);
}

#[tokio::test]
async fn a_desktop_app_the_host_found_counts_as_the_user() {
    let (mut fixture, card) = waiting_card().await;
    fixture.actor.rooms.typed.desktops.insert(APP);
    submit(&mut fixture, APP, "deploy").await;
    let expected = (2, vec![BotWakeCause::UserTyped], false);
    assert_eq!(seen(&fixture, &card).await, expected);
}

#[tokio::test]
async fn a_paired_device_is_the_user() {
    let (mut fixture, card) = waiting_card().await;
    submit(&mut fixture, PHONE, "deploy").await;
    let expected = (2, vec![BotWakeCause::UserTyped], false);
    assert_eq!(seen(&fixture, &card).await, expected);
}

#[test]
fn only_what_submits_or_answers_is_noted() {
    assert!(!submits(b"go", false, false));
    assert!(submits(b"go\r", false, false));
    assert!(!submits(b"\x1b[200~a\rb\x1b[201~", false, false));
    assert!(submits(b"1", false, true));
    assert!(!submits(b"\x1b[B", false, true));
    let mut typing = TerminalTyping::default();
    typing.note("s", false, KeySource::Program);
    assert_eq!(typing.take_submitted("s"), None);
    typing.note("s", false, KeySource::Device);
    assert_eq!(typing.take_submitted("s"), Some(KeySource::Device));
    assert_eq!(typing.take_submitted("s"), None);
}
