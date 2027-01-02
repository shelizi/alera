#![cfg(test)]

use super::super::bot_worker_tracking_tests::{hook, working};
use super::{for_a_new_conversation, CANNOT, NOT_CONFIRMED, WAITS_CLEAR, WAITS_DRAFT};
use crate::agent_status::AgentHookEvent;
use crate::terminal_host::server::actor_test_harness::Fixture;
use crate::terminal_host::server::agent_title_state::AgentTitleState;
use alera_core::runtime::{
    BotAssignmentAccepter, BotAssignmentEvent, RoomDelivery, RoomMessage, WorkspaceTabRecord,
};
use chrono::{Duration, Utc};
use serde_json::{json, Value};

const ASSIGNMENT: &str = "assignment";

async fn tab(fixture: &Fixture) -> WorkspaceTabRecord {
    let id = fixture.actor.sessions["recipient"].tab_id.clone();
    let found = fixture.actor.runtime_store.find_workspace_tab(&id).await;
    found.unwrap().unwrap()
}

/// An Agent that ended its work, with one job as the limit of a conversation.
async fn ended(agent: &str, accepted: bool) -> (Fixture, String) {
    let native = uuid::Uuid::new_v4().to_string();
    let mut fixture = working(agent).await;
    fixture.actor.rooms.enabled = true;
    let mut record = tab(&fixture).await;
    record.payload["agentType"] = json!(agent);
    let store = fixture.actor.runtime_store.clone();
    store.upsert_workspace_tab(record).await.unwrap();
    hook(&mut fixture, agent, &native, "UserPromptSubmit", "").await;
    hook(&mut fixture, agent, &native, "Stop", "All fixed").await;
    if accepted {
        let event = BotAssignmentEvent::Accepted {
            by: BotAssignmentAccepter::User,
            evidence: "Reviewed".into(),
        };
        let done = store.advance_bot_assignment(ASSIGNMENT, event, Utc::now());
        done.await.unwrap();
    }
    let set = fixture.actor.set_agent_renewal("agentRenewal.jobs", "1");
    set.await.unwrap();
    (fixture, native)
}

async fn told(fixture: &mut Fixture, text: &str) -> RoomMessage {
    let store = fixture.actor.runtime_store.clone();
    let item = store.bot_assignment(ASSIGNMENT).await.unwrap().unwrap();
    let message = store
        .post_bot_instruction_with_dispatch_note("Lead", &item, text, None, None, Utc::now())
        .await
        .unwrap();
    let telling = fixture.actor.tell_room_worker(&message, ASSIGNMENT);
    telling.await.unwrap();
    now(fixture, &message).await
}

async fn now(fixture: &Fixture, message: &RoomMessage) -> RoomMessage {
    let found = fixture.actor.runtime_store.room_message(&message.id).await;
    found.unwrap().unwrap()
}

async fn cleared(fixture: &mut Fixture, native: &str) {
    let payload = json!({"hook_event_name":"SessionStart","source":"clear",
        "session_id":native,"cwd":fixture.dir.path()});
    let event = AgentHookEvent {
        terminal_session_id: "recipient".into(),
        workspace_id: "workspace".into(),
        tab_id: "tab-recipient".into(),
        agent_type: "claude".into(),
        event_name: Some("SessionStart".into()),
        payload,
    };
    fixture.actor.handle_agent_hook_event(event).await;
}

fn typed_text(input: Option<(Vec<u8>, impl Sized)>) -> String {
    input.map_or_else(String::new, |(bytes, _)| {
        String::from_utf8_lossy(&bytes).into_owned()
    })
}

#[tokio::test]
async fn work_that_is_not_accepted_goes_into_its_conversation() {
    let (mut fixture, _) = ended("claude", false).await;
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    let mut typed = session.capture_test_input();
    let message = told(&mut fixture, "Also fix the tests").await;
    assert_eq!(message.delivery, Some(RoomDelivery::Sending));
    let text = typed_text(typed());
    assert!(text.contains("Also fix the tests"));
    assert!(!text.contains("/clear"));
}

#[tokio::test]
async fn claude_begins_anew_before_new_work_and_gets_it_once() {
    let (mut fixture, _) = ended("claude", true).await;
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    let mut typed = session.capture_test_input();
    let message = told(&mut fixture, "Now the docs").await;
    assert_eq!(message.delivery, Some(RoomDelivery::Queued));
    assert_eq!(message.problem.as_deref(), Some(WAITS_CLEAR));
    let text = typed_text(typed());
    assert!(text.contains("/clear"));
    assert!(!text.contains("Now the docs"));

    // A Host that looks again, or was replaced, does not type it twice.
    let again = fixture.actor.tell_room_worker(&message, ASSIGNMENT);
    again.await.unwrap();
    assert!(typed().is_none());

    drop(typed);
    cleared(&mut fixture, &uuid::Uuid::new_v4().to_string()).await;
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    let mut typed = session.capture_test_input();
    let message = now(&fixture, &message).await;
    let again = fixture.actor.tell_room_worker(&message, ASSIGNMENT);
    again.await.unwrap();
    let text = typed_text(typed());
    assert!(text.contains("new conversation"));
    assert!(text.contains("Now the docs"));
    assert_eq!(
        now(&fixture, &message).await.delivery,
        Some(RoomDelivery::Sending)
    );
}

#[tokio::test]
async fn nothing_is_sent_to_the_long_conversation_without_a_confirmation() {
    let (mut fixture, _) = ended("claude", true).await;
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    let mut typed = session.capture_test_input();
    let message = told(&mut fixture, "Now the docs").await;
    assert!(typed().is_some());

    let mut all = fixture.actor.renewals().await.unwrap();
    let id = fixture.actor.sessions["recipient"].tab_id.clone();
    let pending = all.tabs.get_mut(&id).unwrap().pending.as_mut().unwrap();
    pending.at -= Duration::minutes(2);
    fixture.actor.keep_renewals(&all).await.unwrap();
    let again = fixture.actor.tell_room_worker(&message, ASSIGNMENT);
    again.await.unwrap();

    let message = now(&fixture, &message).await;
    assert_eq!(message.delivery, Some(RoomDelivery::Queued));
    assert_eq!(message.problem.as_deref(), Some(NOT_CONFIRMED));
    assert!(typed().is_none());
}

#[tokio::test]
async fn unsent_words_in_the_input_hold_it_back() {
    let (mut fixture, _) = ended("claude", true).await;
    fixture.actor.rooms.warm.drafts.insert("recipient".into());
    let message = told(&mut fixture, "Now the docs").await;
    assert_eq!(message.delivery, Some(RoomDelivery::Queued));
    assert_eq!(message.problem.as_deref(), Some(WAITS_DRAFT));
}

#[tokio::test]
async fn a_tab_that_cannot_start_again_takes_no_new_work() {
    let (mut fixture, _) = ended("codex", true).await;
    let message = told(&mut fixture, "Now the docs").await;
    assert_eq!(message.delivery, Some(RoomDelivery::Failed));
    assert_eq!(message.problem.as_deref(), Some(CANNOT));
}

#[test]
fn a_tab_that_starts_again_keeps_its_settings_and_forgets_its_conversation() {
    let old = uuid::Uuid::new_v4().to_string();
    let mut tab = WorkspaceTabRecord {
        id: "tab".into(),
        workspace_id: "workspace".into(),
        kind: "terminal".into(),
        title: "Fix CI".into(),
        created_at: Utc::now(),
        updated_at: Utc::now(),
        payload: json!({"agentType":"codex","spawnOnCreate":true,"dispatchEffort":"high"}),
    };
    let mut state = AgentTitleState::new(false);
    state.observe("codex", Some(&old), "Fix CI", 1);
    state.write(&mut tab);
    let fresh = for_a_new_conversation(&tab, "Handover and task").unwrap();
    let state = AgentTitleState::read(&fresh).unwrap();
    assert_eq!(state.native_id, None);
    assert!(state.retired.contains(&format!("codex:{old}")));
    assert_eq!(fresh.title, "Fix CI");
    assert_eq!(fresh.payload["dispatchEffort"], Value::from("high"));
    assert_eq!(fresh.payload["initialPrompt"], "Handover and task");
    assert_eq!(fresh.payload["initialPromptOnce"], true);
}
