use alera_core::runtime::BotAssignmentState as State;
#[cfg(feature = "isolated-host-conformance")]
use chrono::Utc;
use serde_json::json;

use super::super::agent_title_state::AgentTitleState;
use super::super::bot_worker_dispatch_tests::Fixture;
use super::super::bot_worker_tracking_tests::{hook, working};
use super::*;

const NATIVE: &str = "2807512d-f440-4f4d-a575-f5763d2e0bfc";

/// A tab as a restart of Alera leaves it: nobody shows it, and in the end no
/// Terminal runs in it.
async fn unopened() -> Fixture {
    let mut fixture = working("claude").await;
    hook(&mut fixture, "claude", NATIVE, "UserPromptSubmit", "").await;
    hook(&mut fixture, "claude", NATIVE, "Stop", "Done").await;
    let store = fixture.actor.runtime_store.clone();
    let tab = store.find_workspace_tab("tab-recipient").await.unwrap();
    let mut tab = tab.unwrap();
    tab.payload = json!({"terminalSessionId":"recipient","agentType":"claude","spawnOnCreate":true,
        "initialPrompt":"Fix CI","initialManagedAgentLaunch":{"executable":"claude","arguments":[]}});
    let mut state = AgentTitleState::new(false);
    state.observe("claude", Some(NATIVE), "", 0);
    state.write(&mut tab);
    store.upsert_workspace_tab(tab).await.unwrap();
    fixture.actor.sessions.remove("recipient");
    fixture.actor.agent_presence.remove("recipient");
    fixture
}

fn target() -> (String, String, String) {
    (
        "workspace".into(),
        "tab-recipient".into(),
        "recipient".into(),
    )
}

/// Stands in for the Terminal that the Host started again.
fn started_again(fixture: &mut Fixture) {
    let mut session = Session::driver_test_stub("recipient", 80, 24);
    session.agent_identity.resumed = Some("claude");
    fixture.actor.sessions.insert("recipient".into(), session);
    fixture
        .actor
        .rooms
        .reopened
        .insert("recipient".into(), None);
}

async fn worker(fixture: &Fixture) -> BotAssignment {
    let store = &fixture.actor.runtime_store;
    store.bot_assignment("assignment").await.unwrap().unwrap()
}

#[test]
fn only_a_whole_message_is_held() {
    let call = |tool: &str, mode: Option<&str>, text: &str| {
        let mut arguments = json!({"workspaceId":"w","tabId":"t","handle":"h","text":text});
        if let Some(mode) = mode {
            arguments["mode"] = json!(mode);
        }
        recipient(&json!({"tool":tool,"arguments":arguments})).is_some()
    };
    assert!(call("alera.propose_agent_message", None, "Go on"));
    assert!(call(
        "alera.propose_terminal_input",
        Some("submit"),
        "Go on"
    ));
    assert!(!call("alera.propose_terminal_input", Some("submit"), ""));
    assert!(!call("alera.propose_terminal_input", Some("type"), "Go on"));
    assert!(!call("alera.propose_terminal_input", Some("interrupt"), ""));
}

#[tokio::test]
async fn a_message_is_held_until_the_resumed_agent_takes_it() {
    let mut fixture = unopened().await;
    started_again(&mut fixture);
    let actor = &mut fixture.actor;
    assert!(actor.agent_message_waits(&target()).await.unwrap());
    let started = |source: &str| crate::agent_status::AgentHookEvent {
        terminal_session_id: "recipient".into(),
        workspace_id: "workspace".into(),
        tab_id: "tab-recipient".into(),
        agent_type: "claude".into(),
        event_name: Some("SessionStart".into()),
        payload: json!({"session_id":NATIVE,"source":source}),
    };
    actor.handle_agent_hook_event(started("resume")).await;
    assert!(actor.agent_message_waits(&target()).await.unwrap());
    tokio::time::sleep(Duration::from_millis(1600)).await;
    assert!(!actor.agent_message_waits(&target()).await.unwrap());

    // The next one waits while this one is typed, but not for its whole turn.
    let permit = actor.agent_presence.management_input_permit("recipient");
    assert!(actor.agent_message_waits(&target()).await.unwrap());
    permit.unwrap().revoke();
    hook(&mut fixture, "claude", NATIVE, "UserPromptSubmit", "").await;
    let actor = &mut fixture.actor;
    assert!(!actor.agent_message_waits(&target()).await.unwrap());
    let workspace = actor
        .management_workspace_target("workspace")
        .await
        .unwrap();
    actor
        .capture_management_agent_input(workspace, "tab-recipient", "recipient")
        .unwrap();

    // An approval is answered by the user, however long that takes.
    hook(&mut fixture, "claude", NATIVE, "PermissionRequest", "").await;
    let actor = &mut fixture.actor;
    assert!(!actor.agent_message_waits(&target()).await.unwrap());
    let workspace = actor
        .management_workspace_target("workspace")
        .await
        .unwrap();
    let refused = actor.capture_management_agent_input(workspace, "tab-recipient", "recipient");
    assert!(refused.unwrap_err().to_string().contains("question"));
}

#[tokio::test]
async fn a_proposed_message_is_typed_by_itself_and_only_once() {
    let mut fixture = unopened().await;
    started_again(&mut fixture);
    let (inbox, mut commands) = tokio::sync::mpsc::unbounded_channel();
    fixture.actor.inbox = inbox;
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    let mut typed = session.capture_test_input();
    let payload = json!({"generation":fixture.generation,"capability":fixture.token,
        "tool":"alera.propose_agent_message","arguments":{"workspaceId":"workspace",
            "tabId":"tab-recipient","handle":"recipient","text":"Go on"}});
    let until = Instant::now() + HOLD;
    let actor = &mut fixture.actor;
    actor.send_or_hold_agent_message(2, 1, payload, until).await;
    let event = crate::agent_status::AgentHookEvent {
        terminal_session_id: "recipient".into(),
        workspace_id: "workspace".into(),
        tab_id: "tab-recipient".into(),
        agent_type: "claude".into(),
        event_name: Some("SessionStart".into()),
        payload: json!({"session_id":NATIVE,"source":"resume"}),
    };
    let mut looks = 0;
    // Nothing is left to look again once it was sent.
    while let Ok(Some(command)) = tokio::time::timeout(LOOK_AGAIN * 4, commands.recv()).await {
        let ServerCommand::HeldAgentMessage {
            client_id,
            request_id,
            payload,
            until,
        } = command
        else {
            continue;
        };
        looks += 1;
        if looks == 1 {
            assert!(typed().is_none());
            actor.handle_agent_hook_event(event.clone()).await;
        }
        actor
            .send_or_hold_agent_message(client_id, request_id, payload, until)
            .await;
    }
    assert!(looks > 1);
    let (text, _) = typed().unwrap();
    assert!(String::from_utf8(text).unwrap().contains("Go on"));
    assert!(typed().is_none());
}

#[tokio::test]
async fn a_tab_that_would_not_go_on_is_never_opened() {
    let mut fixture = unopened().await;
    let store = fixture.actor.runtime_store.clone();
    let tab = store.find_workspace_tab("tab-recipient").await.unwrap();
    let mut tab = tab.unwrap();
    AgentTitleState::new(false).write(&mut tab);
    store.upsert_workspace_tab(tab).await.unwrap();
    assert!(!fixture.actor.agent_message_waits(&target()).await.unwrap());
    let item = worker(&fixture).await;
    assert!(fixture.actor.bring_back_worker(item).await.is_err());
    assert!(fixture.actor.sessions.is_empty());
}

#[tokio::test]
async fn a_worker_stays_reachable_after_alera_started_its_terminal_again() {
    let mut fixture = unopened().await;
    started_again(&mut fixture);
    let item = worker(&fixture).await;
    assert_eq!(item.state, State::Reported);
    assert!(!fixture.actor.can_reach(&item));
    fixture.actor.recover_bot_work().await;
    let item = worker(&fixture).await;
    assert_eq!(item.state, State::Reported);
    assert!(fixture.actor.can_reach(&item));

    // The turn of this one ended with Alera, which its Bot hears about.
    hook(&mut fixture, "claude", NATIVE, "UserPromptSubmit", "").await;
    started_again(&mut fixture);
    fixture.actor.agent_presence.remove("recipient");
    fixture.actor.recover_bot_work().await;
    let item = worker(&fixture).await;
    assert_eq!(item.state, State::Lost);
    let item = fixture.actor.bring_back_worker(item).await.unwrap();
    assert_eq!(item.state, State::Stopped);
    assert!(fixture.actor.can_reach(&item));
}

/// Opens a real Terminal, but only looks at what would be typed into it.
#[cfg(feature = "isolated-host-conformance")]
#[tokio::test]
async fn the_host_opens_the_tab_in_the_background_and_sends_the_message_once() {
    use super::super::room_delivery::OPENING_WORKER;
    use alera_core::runtime::{NewRoomMessage, RoomDelivery, RoomTarget, RoomTargetKind};
    let _environment = crate::test_environment::set(&[("ALERA_TEST_ISOLATED_HOST", "1")]);
    let mut fixture = unopened().await;
    let (inbox, mut commands) = tokio::sync::mpsc::unbounded_channel();
    fixture.actor.inbox = inbox;
    fixture.actor.clients.clear();
    let store = fixture.actor.runtime_store.clone();
    let message = NewRoomMessage {
        id: uuid::Uuid::new_v4().to_string(),
        project_id: Some("project".into()),
        workspace_id: Some("workspace".into()),
        text: "Go on".into(),
        target: Some(RoomTarget {
            kind: RoomTargetKind::Assignment,
            id: "assignment".into(),
            name: "Worker".into(),
        }),
        ..Default::default()
    };
    let message = store.post_room_message(message, Utc::now()).await.unwrap();
    let state = |id: String| {
        let store = store.clone();
        async move { store.room_message(&id).await.unwrap().unwrap() }
    };
    let tell = "assignment";
    fixture
        .actor
        .tell_room_worker(&message, tell)
        .await
        .unwrap();
    let typed = loop {
        match commands.recv().await.unwrap() {
            ServerCommand::TerminalStartupInput { command, .. } => break command,
            _ => continue,
        }
    };
    assert!(
        typed.contains("--resume") && typed.contains(NATIVE),
        "{typed}"
    );
    assert!(!typed.contains("Fix CI"));
    let waits = state(message.id.clone()).await;
    assert_eq!(waits.delivery, Some(RoomDelivery::Queued));
    assert_eq!(waits.problem.as_deref(), Some(OPENING_WORKER));

    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    let mut written = session.capture_test_input();
    let event = crate::agent_status::AgentHookEvent {
        terminal_session_id: "recipient".into(),
        workspace_id: "workspace".into(),
        tab_id: "tab-recipient".into(),
        agent_type: "claude".into(),
        event_name: Some("SessionStart".into()),
        payload: json!({"session_id":NATIVE,"source":"resume"}),
    };
    fixture.actor.handle_agent_hook_event(event).await;
    tokio::time::sleep(Duration::from_millis(1600)).await;
    for _ in 0..2 {
        let now = state(message.id.clone()).await;
        fixture.actor.tell_room_worker(&now, tell).await.unwrap();
    }
    let (text, _) = written().unwrap();
    assert!(String::from_utf8(text).unwrap().contains("Go on"));
    assert!(written().is_none());
    let sent = state(message.id.clone()).await;
    assert_eq!(sent.delivery, Some(RoomDelivery::Sending));
    for (_, mut session) in fixture.actor.sessions.drain() {
        session.terminate(true, &fixture.actor.history, 1024).await;
    }
}
