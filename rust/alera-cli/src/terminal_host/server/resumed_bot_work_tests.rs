#![cfg(test)]

use super::bot_worker_dispatch_tests::Fixture;
use super::bot_worker_tracking_tests::{hook, working};
use crate::agent_status::AgentHookEvent;
use crate::terminal_host::session::Session;
use alera_core::runtime::{BotAssignment, BotAssignmentState as State, WorkspaceTabRecord};
use chrono::Utc;
use serde_json::json;

async fn work(fixture: &Fixture) -> BotAssignment {
    let store = &fixture.actor.runtime_store;
    store.bot_assignment("assignment").await.unwrap().unwrap()
}

async fn wakes(fixture: &Fixture) -> usize {
    let store = &fixture.actor.runtime_store;
    store.queued_bot_wakes().await.unwrap().len()
}

pub(super) fn close(fixture: &mut Fixture) {
    fixture.actor.sessions.remove("recipient");
    fixture.actor.agent_presence.remove("recipient");
}

/// Any Hook of an Agent in the Terminal `terminal`.
pub(super) async fn says(
    fixture: &mut Fixture,
    terminal: &str,
    agent: &str,
    native: &str,
    name: &str,
) {
    let tab = fixture.actor.sessions[terminal].tab_id.clone();
    // Codex names its conversation only once it has written it down.
    let transcript = fixture
        .dir
        .path()
        .join(format!("sessions/rollout-1-{native}.jsonl"));
    if agent == "codex" && !(terminal == "later" && name == "UserPromptSubmit") {
        std::fs::create_dir_all(transcript.parent().unwrap()).unwrap();
        let meta = json!({"type":"session_meta","payload":{"id":native,"cwd":fixture.dir.path()}});
        std::fs::write(&transcript, format!("{meta}\n")).unwrap();
    } else {
        let _ = std::fs::remove_file(&transcript);
    }
    let event = AgentHookEvent {
        terminal_session_id: terminal.into(),
        workspace_id: "workspace".into(),
        tab_id: tab,
        agent_type: agent.into(),
        event_name: Some(name.into()),
        payload: json!({"hook_event_name":name,"session_id":native,"source":"resume",
            "transcript_path":transcript,"cwd":fixture.dir.path(),"prompt":"Go on","lastAssistantMessage":"The result"}),
    };
    fixture.actor.handle_agent_hook_event(event).await;
}

/// As from the list of past conversations: another tab and another process.
pub(super) async fn open_elsewhere(fixture: &mut Fixture) {
    let session = Session::driver_test_stub("later", 80, 24);
    let now = Utc::now();
    let tab = WorkspaceTabRecord {
        id: session.tab_id.clone(),
        workspace_id: "workspace".into(),
        kind: "terminal".into(),
        title: "Resumed".into(),
        created_at: now,
        updated_at: now,
        payload: json!({"terminalSessionId":"later"}),
    };
    let store = fixture.actor.runtime_store.clone();
    store.upsert_workspace_tab(tab).await.unwrap();
    fixture.actor.sessions.insert("later".into(), session);
}

#[tokio::test]
async fn a_conversation_resumed_in_another_tab_reports_only_what_is_new() {
    for agent in ["claude", "codex", "copilot"] {
        let native = uuid::Uuid::new_v4().to_string();
        let mut fixture = working(agent).await;
        says(
            &mut fixture,
            "recipient",
            agent,
            &native,
            "UserPromptSubmit",
        )
        .await;
        says(&mut fixture, "recipient", agent, &native, "Stop").await;
        assert_eq!(wakes(&fixture).await, 1, "{agent}");
        fixture.actor.lose_bot_worker("recipient", "closed").await;
        close(&mut fixture);
        open_elsewhere(&mut fixture).await;
        if agent == "claude" {
            says(&mut fixture, "later", agent, &native, "SessionStart").await;
            // The old result is neither lost nor told again.
            let item = work(&fixture).await;
            assert_eq!(item.state, State::Reported);
            assert_eq!(item.report.as_deref(), Some("The result"));
            assert_eq!(item.session_id.as_deref(), Some("later"));
            assert_eq!((item.turn_sequence, wakes(&fixture).await), (1, 1));
        }
        says(&mut fixture, "later", agent, &native, "UserPromptSubmit").await;
        if agent != "codex" {
            assert_eq!(work(&fixture).await.state, State::Running, "{agent}");
        }
        says(&mut fixture, "later", agent, &native, "Stop").await;
        let item = work(&fixture).await;
        assert_eq!(item.state, State::Reported, "{agent}");
        assert_eq!(item.report.as_deref(), Some("The result"), "{agent}");
        assert_eq!(item.turn_sequence, 2, "{agent}");
        assert!(fixture.actor.can_reach(&item), "{agent}");
    }
}

#[tokio::test]
async fn work_that_was_cut_off_goes_on_after_its_tab_was_closed() {
    let native = uuid::Uuid::new_v4().to_string();
    let mut fixture = working("claude").await;
    hook(&mut fixture, "claude", &native, "UserPromptSubmit", "").await;
    fixture.actor.lose_bot_worker("recipient", "closed").await;
    assert_eq!(work(&fixture).await.state, State::Lost);
    close(&mut fixture);
    open_elsewhere(&mut fixture).await;
    says(&mut fixture, "later", "claude", &native, "SessionStart").await;
    let item = work(&fixture).await;
    assert_eq!((item.state, item.last_error), (State::Stopped, None));
    says(&mut fixture, "later", "claude", &native, "UserPromptSubmit").await;
    says(&mut fixture, "later", "claude", &native, "Stop").await;
    assert_eq!(work(&fixture).await.state, State::Reported);
}

#[tokio::test]
async fn a_worker_the_host_started_again_reports_its_next_turn() {
    for cut_off in [false, true] {
        let native = uuid::Uuid::new_v4().to_string();
        let mut fixture = working("claude").await;
        hook(&mut fixture, "claude", &native, "UserPromptSubmit", "").await;
        if !cut_off {
            hook(&mut fixture, "claude", &native, "Stop", "First result").await;
        }
        close(&mut fixture);
        let mut session = Session::driver_test_stub("recipient", 80, 24);
        session.agent_identity.resumed = Some("claude");
        fixture.actor.sessions.insert("recipient".into(), session);
        fixture.actor.recover_bot_work().await;
        let before = work(&fixture).await;
        assert_eq!(
            before.state,
            if cut_off {
                State::Lost
            } else {
                State::Reported
            }
        );
        says(&mut fixture, "recipient", "claude", &native, "SessionStart").await;
        let item = work(&fixture).await;
        assert!(item.conversation_id.is_some());
        assert!(fixture.actor.has_terminal(&item));
        says(
            &mut fixture,
            "recipient",
            "claude",
            &native,
            "UserPromptSubmit",
        )
        .await;
        says(&mut fixture, "recipient", "claude", &native, "Stop").await;
        let item = work(&fixture).await;
        assert_eq!(item.state, State::Reported);
        assert_eq!(item.turn_sequence, before.turn_sequence + 1);
    }
}

#[tokio::test]
async fn only_the_conversation_of_open_work_is_taken_up() {
    let native = uuid::Uuid::new_v4().to_string();
    let mut fixture = working("claude").await;
    hook(&mut fixture, "claude", &native, "UserPromptSubmit", "").await;
    hook(&mut fixture, "claude", &native, "Stop", "Done").await;
    open_elsewhere(&mut fixture).await;
    // The first Terminal still has it.
    says(&mut fixture, "later", "claude", &native, "SessionStart").await;
    assert_eq!(
        work(&fixture).await.session_id.as_deref(),
        Some("recipient")
    );
    close(&mut fixture);
    fixture.actor.agent_presence.remove("later");
    // What the user opened and nobody follows stays private.
    let other = uuid::Uuid::new_v4().to_string();
    says(&mut fixture, "later", "claude", &other, "UserPromptSubmit").await;
    says(&mut fixture, "later", "claude", &other, "Stop").await;
    let item = work(&fixture).await;
    assert_eq!(item.session_id.as_deref(), Some("recipient"));
    assert_eq!((item.turn_sequence, wakes(&fixture).await), (1, 1));
}
