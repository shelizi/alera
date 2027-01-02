#![cfg(test)]

use super::super::agent_renewal_launch::{apply_choice, Choice};
use super::super::bot_worker_dispatch_tests::Fixture;
use super::super::bot_worker_tracking_tests::{hook, working};
use super::{
    for_a_new_conversation, remove_old_handovers, CANNOT, NOT_CONFIRMED, WAITS_BUSY, WAITS_CLEAR,
    WAITS_DRAFT,
};
use crate::agent_status::AgentHookEvent;
use crate::terminal_host::orchestration::agent_presence::AgentPresenceState;
use crate::terminal_host::server::actor_test_harness::test_actor;
use crate::terminal_host::server::agent_title_state::AgentTitleState;
use alera_core::runtime::{
    BotAssignmentAccepter, BotAssignmentEvent, BotQuotaPauseKind, NewBotAssignment,
    NewBotQuotaPause, RoomDelivery, RoomMessage, WorkspaceTabRecord,
};
use chrono::{Duration, Utc};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::{Duration as StdDuration, SystemTime};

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

/// What is typed into the Terminal while the message is told.
async fn told_watching(fixture: &mut Fixture, text: &str) -> (RoomMessage, String) {
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    let mut typed = session.capture_test_input();
    let message = told(fixture, text).await;
    (message, typed_text(typed()))
}

#[tokio::test]
async fn an_agent_that_waits_for_a_permission_is_not_renewed() {
    let (mut fixture, _) = ended("claude", true).await;
    fixture
        .actor
        .agent_presence
        .update("recipient", "claude".into(), AgentPresenceState::Waiting);
    let (message, typed) = told_watching(&mut fixture, "Now the docs").await;
    assert_eq!(message.delivery, Some(RoomDelivery::Queued));
    assert_eq!(message.problem.as_deref(), Some(WAITS_BUSY));
    assert!(typed.is_empty());
}

#[tokio::test]
async fn an_agent_with_something_in_the_background_is_not_renewed() {
    let (mut fixture, _) = ended("claude", true).await;
    let store = fixture.actor.runtime_store.clone();
    let running = [("bg-1".to_owned(), "bash".to_owned())];
    let hour = Duration::hours(1);
    let noted = store.note_background_work(ASSIGNMENT, &running, hour, Utc::now());
    noted.await.unwrap();
    sqlx::query("UPDATE botAssignments SET backgroundUntil=? WHERE id=?")
        .bind((Utc::now() + hour).to_rfc3339())
        .bind(ASSIGNMENT)
        .execute(store.pool())
        .await
        .unwrap();
    let item = store.bot_assignment(ASSIGNMENT).await.unwrap().unwrap();
    assert!(!item.background.is_empty() && item.background_until.is_some());
    let (message, typed) = told_watching(&mut fixture, "Now the docs").await;
    assert_eq!(message.delivery, Some(RoomDelivery::Queued));
    assert_eq!(message.problem.as_deref(), Some(WAITS_BUSY));
    assert!(typed.is_empty());
}

#[tokio::test]
async fn work_that_waits_for_its_quota_keeps_the_conversation_of_its_tab() {
    let (mut fixture, _) = ended("claude", true).await;
    let store = fixture.actor.runtime_store.clone();
    let session = &fixture.actor.sessions["recipient"];
    let (tab_id, instance) = (session.tab_id.clone(), session.instance_id());
    let first = store.bot_assignment(ASSIGNMENT).await.unwrap().unwrap();
    // Another job of the same Agent, which its quota stopped.
    let other = NewBotAssignment {
        id: "waits".into(),
        bot_id: first.bot_id.clone(),
        chat_id: first.chat_id.clone(),
        title: None,
        task: "Write the tests".into(),
        project_id: first.project_id.clone(),
        workspace_id: first.workspace_id.clone(),
        workspace_instance_id: first.workspace_instance_id.clone(),
        workspace_name: first.workspace_name.clone(),
        profile_id: first.profile_id.clone(),
        profile_name: first.profile_name.clone(),
        agent_type: "claude".into(),
    };
    store
        .create_bot_assignment(other, Utc::now())
        .await
        .unwrap();
    let started = BotAssignmentEvent::Started {
        tab_id,
        session_id: "recipient".into(),
        session_instance: instance,
    };
    for event in [started, BotAssignmentEvent::Stopped] {
        let moved = store.advance_bot_assignment("waits", event, Utc::now());
        moved.await.unwrap();
    }
    let pause = NewBotQuotaPause {
        assignment_id: "waits".into(),
        bot_id: first.bot_id.clone(),
        chat_id: first.chat_id.clone(),
        kind: BotQuotaPauseKind::QuotaExhausted,
        reason: "Quota limit".into(),
        resets_at: Some(Utc::now() + Duration::minutes(40)),
        reset_text: None,
        menu_open: false,
        session_id: None,
        session_instance: None,
        tab_id: None,
        conversation_id: None,
        account_key: None,
    };
    store
        .record_bot_quota_pause(pause, Utc::now())
        .await
        .unwrap();
    let (_, typed) = told_watching(&mut fixture, "Now the docs").await;
    assert!(typed.contains("Now the docs") && !typed.contains("/clear"));
}

#[tokio::test]
async fn a_new_host_waits_for_the_confirmation_and_sends_once() {
    let (mut fixture, _) = ended("claude", true).await;
    let (message, typed) = told_watching(&mut fixture, "Now the docs").await;
    assert!(typed.contains("/clear"));

    // The Terminal outlives the Host, everything else in memory does not.
    let sessions = std::mem::take(&mut fixture.actor.sessions);
    let next = test_actor(&fixture.dir, HashMap::new(), sessions).await;
    drop(std::mem::replace(&mut fixture.actor, next));
    fixture.actor.rooms.enabled = true;
    let store = fixture.actor.runtime_store.clone();
    store.settle_interrupted_room_messages().await.unwrap();

    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    let mut typed = session.capture_test_input();
    let message = now(&fixture, &message).await;
    assert_eq!(message.delivery, Some(RoomDelivery::Queued));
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
    assert!(typed_text(typed()).contains("Now the docs"));
    let message = now(&fixture, &message).await;
    let again = fixture.actor.tell_room_worker(&message, ASSIGNMENT);
    again.await.unwrap();
    assert!(typed().is_none());
}

fn argv(tab: &WorkspaceTabRecord) -> String {
    let words = &tab.payload["initialManagedAgentLaunch"]["arguments"];
    let words = words.as_array().unwrap().iter();
    words
        .filter_map(Value::as_str)
        .collect::<Vec<_>>()
        .join(" ")
}

fn launched(agent: &str, arguments: &[&str]) -> WorkspaceTabRecord {
    WorkspaceTabRecord {
        id: "tab".into(),
        workspace_id: "workspace".into(),
        kind: "terminal".into(),
        title: "Fix CI".into(),
        created_at: Utc::now(),
        updated_at: Utc::now(),
        payload: json!({"agentType":agent,"spawnOnCreate":true,
            "initialManagedAgentLaunch":{"executable":agent,"arguments":arguments}}),
    }
}

#[test]
fn the_new_process_takes_the_present_model_and_thinking_level() {
    let mut tab = launched("pi", &["--model", "old/one", "--thinking", "low"]);
    let choice = Choice {
        model: Some("new/two".into()),
        effort: Some("high".into()),
    };
    assert_eq!(apply_choice(&mut tab, &choice), None);
    assert_eq!(argv(&tab), "--model new/two --thinking high");

    let mut tab = launched("codex", &["--model", "old", "--search"]);
    let choice = Choice {
        model: Some("new".into()),
        effort: None,
    };
    let note = apply_choice(&mut tab, &choice).unwrap();
    assert!(note.contains("thinking level") && !note.contains("current model"));
    assert_eq!(argv(&tab), "--search --model new");

    let mut tab = launched("pi", &["--model", "old/one"]);
    assert!(apply_choice(&mut tab, &Choice::default()).is_some());
    assert_eq!(argv(&tab), "--model old/one");
}

#[tokio::test]
async fn without_a_transcript_the_choice_is_what_the_host_kept() {
    let fixture = working("pi").await;
    let record = tab(&fixture).await;
    let remembered = fixture.actor.remember_agent_model(&record.id, "new/two");
    remembered.await.unwrap();
    let remembered = fixture.actor.remember_agent_effort(&record.id, "high");
    remembered.await.unwrap();
    let mut record = tab(&fixture).await;
    // No transcript of Pi is read, whatever ID it has.
    record.payload["agentType"] = json!("pi");
    let choice = fixture.actor.current_choice(&record).await.unwrap();
    assert_eq!(choice.model.as_deref(), Some("new/two"));
    assert_eq!(choice.effort.as_deref(), Some("high"));
}

#[test]
fn only_old_handovers_are_cleared() {
    let folder = tempfile::tempdir().unwrap();
    let aged = |name: &str, days: u64| {
        let path = folder.path().join(name);
        let file = std::fs::File::create(&path).unwrap();
        let at = SystemTime::now() - StdDuration::from_secs(days * 24 * 60 * 60);
        file.set_modified(at).unwrap();
        path
    };
    let old = aged("old.md", 31);
    let recent = aged("recent.md", 29);
    let other = aged("old.txt", 31);
    remove_old_handovers(folder.path(), SystemTime::now());
    assert!(!old.exists());
    assert!(recent.exists() && other.exists());
}
