#![cfg(test)]
use super::actor_test_harness::mobile_client;
use super::bot_work_requests_tests::tool;
use super::bot_worker_dispatch_tests::Fixture;
use super::bot_worker_tracking_tests::{hook, working_on};
use super::room_delivery_tests::call;
use super::{ClientHandle, ServerCommand};
use crate::agent_status::AgentHookEvent;
use alera_core::runtime::{BotAssignmentState as State, BotWakeCause, RuntimeClaudeQuotaProfile};
use base64::Engine as _;
use serde_json::json;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};

/// The tools of the lead only take a canonical ID.
const WORK: &str = "550e8400-e29b-41d4-a716-446655440012";

fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// The transcripts of a Claude account of its own.
async fn account(fixture: &Fixture) -> std::path::PathBuf {
    let account = fixture.dir.path().join("account");
    let folder = account.join("projects").join("-project");
    std::fs::create_dir_all(&folder).unwrap();
    let store = &fixture.actor.runtime_store;
    let mut settings = store.agent_quota_settings().await.unwrap();
    settings.claude_profiles = vec![RuntimeClaudeQuotaProfile {
        alias: "Test".into(),
        profile: account.to_string_lossy().into_owned(),
        show_in_usage: true,
        usage_display_name: None,
    }];
    store.set_agent_quota_settings(settings).await.unwrap();
    folder
}

/// `history` is the ID of the first record, which a continuation copies.
fn transcript(fixture: &Fixture, native: &str, history: &str, next: Option<&str>) {
    let folder = fixture.dir.path().join("account/projects/-project");
    let mut lines = vec![json!({"type":"user","uuid":history,"sessionId":native,
        "cwd":fixture.dir.path().join("project"),"message":{"role":"user","content":"Fix CI"}})];
    if let Some(next) = next {
        lines.push(json!({"type":"continued-in","sessionId":native,
            "continuedInSessionId":next}));
    }
    let text: String = lines.iter().map(|line| format!("{line}\n")).collect();
    std::fs::write(folder.join(format!("{native}.jsonl")), text).unwrap();
}

async fn accepted(native: &str) -> (Fixture, UnboundedReceiver<ServerCommand>) {
    let mut fixture = working_on(WORK, "claude").await;
    account(&fixture).await;
    hook(&mut fixture, "claude", native, "UserPromptSubmit", "").await;
    hook(&mut fixture, "claude", native, "Stop", "First").await;
    let request = json!({"assignmentId":WORK,"evidence":"Looks good"});
    call(&mut fixture, "acceptAssignment", request)
        .await
        .unwrap();
    let (inbox, commands) = unbounded_channel();
    fixture.actor.inbox = inbox;
    (fixture, commands)
}

/// The user types in the Terminal, which now has the conversation `native`.
async fn types(fixture: &mut Fixture, native: &str) {
    hook(fixture, "claude", native, "UserPromptSubmit", "").await;
    hook(fixture, "claude", native, "Stop", "Typed and done").await;
}

async fn read_link(fixture: &mut Fixture, commands: &mut UnboundedReceiver<ServerCommand>) {
    loop {
        let command = tokio::time::timeout(std::time::Duration::from_secs(10), commands.recv())
            .await
            .unwrap()
            .unwrap();
        if let ServerCommand::ConversationLinkRead { old, new, linked } = command {
            fixture
                .actor
                .handle_conversation_link(old, new, linked)
                .await;
            return;
        }
    }
}

async fn states(fixture: &Fixture) -> Vec<State> {
    let store = &fixture.actor.runtime_store;
    let mut found = store.latest_bot_assignments(None, 20).await.unwrap();
    found.sort_by_key(|item| item.created_at);
    found.iter().map(|item| item.state).collect()
}

#[tokio::test]
async fn words_typed_in_a_continued_conversation_are_told() {
    let (old, new, history) = (id(), id(), id());
    let (mut fixture, mut commands) = accepted(&old).await;
    transcript(&fixture, &old, &history, Some(&new));
    transcript(&fixture, &new, &history, None);
    let before = fixture
        .actor
        .runtime_store
        .queued_bot_wakes()
        .await
        .unwrap();
    types(&mut fixture, &new).await;
    read_link(&mut fixture, &mut commands).await;
    assert_eq!(states(&fixture).await, [State::Accepted, State::Reported]);
    let wakes = fixture
        .actor
        .runtime_store
        .queued_bot_wakes()
        .await
        .unwrap();
    assert_eq!(wakes.len(), before.len() + 1);
    // It is known by now, so nothing is read again.
    types(&mut fixture, &new).await;
    assert!(fixture.actor.bot_wakes.links.parked.is_empty());
}

#[tokio::test]
async fn a_conversation_without_a_link_stays_other_work() {
    let (old, new, history) = (id(), id(), id());
    let (mut fixture, mut commands) = accepted(&old).await;
    transcript(&fixture, &old, &history, None);
    transcript(&fixture, &new, &id(), None);
    types(&mut fixture, &new).await;
    read_link(&mut fixture, &mut commands).await;
    assert_eq!(states(&fixture).await, [State::Accepted]);
}

#[tokio::test]
async fn a_link_to_a_conversation_that_began_on_its_own_is_not_followed() {
    let (old, new) = (id(), id());
    let (mut fixture, mut commands) = accepted(&old).await;
    transcript(&fixture, &old, &id(), Some(&new));
    transcript(&fixture, &new, &id(), None);
    types(&mut fixture, &new).await;
    read_link(&mut fixture, &mut commands).await;
    assert_eq!(states(&fixture).await, [State::Accepted]);
}

#[tokio::test]
async fn a_conversation_that_went_on_twice_is_followed() {
    let (old, middle, new, history) = (id(), id(), id(), id());
    let (mut fixture, mut commands) = accepted(&old).await;
    transcript(&fixture, &old, &history, Some(&middle));
    transcript(&fixture, &middle, &history, Some(&new));
    transcript(&fixture, &new, &history, None);
    types(&mut fixture, &new).await;
    read_link(&mut fixture, &mut commands).await;
    assert_eq!(states(&fixture).await, [State::Accepted, State::Reported]);
}

const PHONE: u64 = 3;

/// The user types `words` on a paired phone, and the Hooks of the turn arrive
/// while the transcripts are still to be read.
async fn types_on_the_phone(fixture: &mut Fixture, native: &str, words: &str) {
    let (phone, _) = ClientHandle::test_channels();
    fixture
        .actor
        .clients
        .insert(PHONE, mobile_client(phone, "one"));
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    let _receipts = Box::leak(Box::new(session.capture_test_input()));
    session.attach(PHONE);
    let data = base64::engine::general_purpose::STANDARD.encode(format!("{words}\r"));
    fixture
        .actor
        .queue_terminal_input(
            PHONE,
            1,
            &json!({"sessionId":"recipient","dataBase64":data}),
        )
        .unwrap();
    let payload = json!({"hook_event_name":"UserPromptSubmit","session_id":native,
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
    hook(fixture, "claude", native, "Stop", "Typed and done").await;
}

async fn typed_notices(fixture: &Fixture) -> usize {
    let store = &fixture.actor.runtime_store;
    let wakes = store.queued_bot_wakes().await.unwrap();
    wakes
        .iter()
        .filter(|wake| wake.cause == BotWakeCause::UserTyped)
        .count()
}

#[tokio::test]
async fn words_typed_while_the_transcripts_are_read_are_told_once() {
    let (old, new, history) = (id(), id(), id());
    let (mut fixture, mut commands) = accepted(&old).await;
    transcript(&fixture, &old, &history, Some(&new));
    transcript(&fixture, &new, &history, None);
    types_on_the_phone(&mut fixture, &new, "deploy").await;
    assert_eq!(typed_notices(&fixture).await, 0);
    read_link(&mut fixture, &mut commands).await;
    assert_eq!(states(&fixture).await, [State::Accepted, State::Reported]);
    assert_eq!(typed_notices(&fixture).await, 1);
    let store = &fixture.actor.runtime_store;
    let next = store.newest_continuation(WORK).await.unwrap();
    assert_eq!(store.bot_requirements(&next).await.unwrap().len(), 1);
}

#[tokio::test]
async fn words_typed_where_a_message_went_are_told_once() {
    let (old, new) = (id(), id());
    let (mut fixture, _commands) = accepted(&old).await;
    // A message to the work that no report answered yet.
    fixture.actor.rooms.enabled = true;
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    let _typed = Box::leak(Box::new(session.capture_test_input()));
    let request = json!({"assignmentId":WORK,"text":"Now the docs"});
    tool(&mut fixture, "alera.message_worker", request)
        .await
        .unwrap();
    types_on_the_phone(&mut fixture, &new, "deploy").await;
    assert_eq!(typed_notices(&fixture).await, 1);
    assert_eq!(states(&fixture).await, [State::Accepted, State::Reported]);
}
