use super::super::bot_work_requests_tests::tool;
use super::super::bot_worker_dispatch_tests::Fixture;
use super::super::bot_worker_tracking_tests::{hook, working};
use super::super::room_delivery_tests::{call, make_group_chat, page, post, room};
use super::{write_outcome, CHANGED};
use crate::terminal_host::session::PtyWriteCompletion;
use crate::terminal_host::session::{PtyEvent, Session, NOT_SUBMITTED, NOT_TYPED};
use alera_core::runtime::{RoomSendState, WorkspaceTabRecord};
use chrono::Utc;
use serde_json::{json, Value};

async fn asked_to_send(fixture: &mut Fixture) -> Value {
    let now = Utc::now();
    let tab = WorkspaceTabRecord {
        id: "tab-waits".into(),
        workspace_id: "workspace".into(),
        kind: "terminal".into(),
        title: "Release".into(),
        created_at: now,
        updated_at: now,
        payload: json!({"terminalSessionId":"waits"}),
    };
    let store = fixture.actor.runtime_store.clone();
    store.upsert_workspace_tab(tab).await.unwrap();
    let bot = json!({"target":{"kind":"bot","id":fixture.bot}});
    post(fixture, "Release it", bot).await.unwrap();
    let ask = json!({
        "confirm":{"action":"Let that Agent push?","affects":"Everyone gets the version."},
        "agent":{"workspaceId":"workspace","tabId":"tab-waits","send":"Yes, push it."}
    });
    let asked = tool(fixture, "alera.ask_user", ask).await.unwrap();
    let page = page(fixture).await;
    let messages = page["messages"].as_array().unwrap();
    let card = messages
        .iter()
        .find(|message| message["id"] == asked["questionId"]);
    card.unwrap().clone()
}

#[tokio::test]
async fn a_card_names_the_agent_and_keeps_open_while_nothing_can_be_typed() {
    let mut fixture = room().await;
    fixture.actor.rooms.typed.desktops.insert(1);
    let card = asked_to_send(&mut fixture).await;
    let agent = &card["question"]["agent"];
    assert_eq!(agent["title"], "Release");
    assert_eq!(agent["projectId"], "project");
    assert_eq!(agent["send"], "Yes, push it.");

    let press = json!({"messageId":uuid::Uuid::new_v4().to_string(),
        "questionId":card["id"],"tabId":"tab-waits","text":"Yes, push it."});
    let mut other = press.clone();
    other["text"] = json!("Yes, push all of it.");
    assert!(call(&mut fixture, "sendQuestionToAgent", other)
        .await
        .is_err());
    // Its Terminal is not running, so nothing is stored as agreed.
    assert!(call(&mut fixture, "sendQuestionToAgent", press)
        .await
        .is_err());
    // The plain answer of an older app must not agree to words it never showed.
    let agree = json!({"messageId":uuid::Uuid::new_v4().to_string(),
        "questionId":card["id"],"choices":[[0]]});
    assert!(call(&mut fixture, "answerRoomQuestion", agree)
        .await
        .is_err());
    let store = fixture.actor.runtime_store.clone();
    assert_eq!(store.open_question_tabs().await.unwrap(), ["tab-waits"]);

    let refuse = json!({"messageId":uuid::Uuid::new_v4().to_string(),
        "questionId":card["id"],"choices":[[1]]});
    call(&mut fixture, "answerRoomQuestion", refuse)
        .await
        .unwrap();
    assert!(store.open_question_tabs().await.unwrap().is_empty());
}

#[tokio::test]
async fn words_need_a_confirmation_and_a_terminal_that_exists() {
    let mut fixture = room().await;
    let bot = json!({"target":{"kind":"bot","id":fixture.bot}});
    post(&mut fixture, "Release it", bot).await.unwrap();
    for wrong in [
        json!({"confirm":{"action":"Push?","affects":"All."},
            "agent":{"workspaceId":"workspace","tabId":"nowhere"}}),
        json!({"questions":[{"question":"Which?","options":[{"label":"A"},{"label":"B"}]}],
            "agent":{"workspaceId":"workspace","tabId":"tab-waits","send":"Go."}}),
    ] {
        assert!(tool(&mut fixture, "alera.ask_user", wrong).await.is_err());
    }
}

#[tokio::test]
async fn the_bot_hears_what_an_agent_without_open_work_says_after_the_press() {
    let native = uuid::Uuid::new_v4().to_string();
    let mut fixture = working("claude").await;
    let store = fixture.actor.runtime_store.clone();
    for table in ["botAssignments", "roomMessages"] {
        sqlx::query(sqlx::AssertSqlSafe(format!("DELETE FROM {table}")))
            .execute(store.pool())
            .await
            .unwrap();
    }
    let hooks = "settings.agents.agentStatusHooks";
    store
        .set_metadata(hooks, r#"{"claude":true}"#)
        .await
        .unwrap();
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    session.agent_identity.declared = Some("claude".into());
    session.agent_identity.detected = Some("claude");
    let instance = session.instance_id();
    let mut writes = session.capture_test_write_receipts();
    make_group_chat(&mut fixture).await;
    hook(&mut fixture, "claude", &native, "UserPromptSubmit", "").await;
    hook(&mut fixture, "claude", &native, "Stop", "I may not push.").await;
    fixture.actor.rooms.typed.desktops.insert(1);

    let bot = json!({"target":{"kind":"bot","id":fixture.bot}});
    post(&mut fixture, "Release it", bot).await.unwrap();
    let ask = json!({
        "confirm":{"action":"Let that Agent push?","affects":"Everyone."},
        "agent":{"workspaceId":"workspace","tabId":"tab-recipient","send":"Yes, push it."}
    });
    let asked = tool(&mut fixture, "alera.ask_user", ask).await.unwrap();
    let press = json!({"messageId":uuid::Uuid::new_v4().to_string(),
        "questionId":asked["questionId"],"tabId":"tab-recipient","text":"Yes, push it."});
    call(&mut fixture, "sendQuestionToAgent", press.clone())
        .await
        .unwrap();
    let (completion, pasted, submit) = writes().expect("the words were queued");
    assert!(String::from_utf8_lossy(&pasted).contains("Yes, push it."));
    assert!(submit.contains(&b'\r'));
    let event = PtyEvent::InputWritten {
        completion,
        error: None,
    };
    fixture
        .actor
        .handle_pty_event("recipient".into(), event)
        .await;
    let card = store.room_questions(asked["questionId"].as_str().unwrap());
    let sent = card.await.unwrap().unwrap().agent.unwrap().sent.unwrap();
    assert_eq!(sent.state, RoomSendState::Sent);
    // The same press and another one write nothing more.
    call(&mut fixture, "sendQuestionToAgent", press.clone())
        .await
        .unwrap();
    let mut again = press;
    again["messageId"] = json!(uuid::Uuid::new_v4().to_string());
    assert!(call(&mut fixture, "sendQuestionToAgent", again)
        .await
        .is_err());
    assert!(writes().is_none());

    let work = store.bot_assignment_of_session("recipient", instance);
    let work = work.await.unwrap().unwrap();
    assert_eq!(work.bot_id, fixture.bot);
    hook(&mut fixture, "claude", &native, "UserPromptSubmit", "").await;
    hook(&mut fixture, "claude", &native, "Stop", "Blocked again.").await;
    let now = store.bot_assignment(&work.id).await.unwrap().unwrap();
    assert_eq!(now.state, alera_core::runtime::BotAssignmentState::Reported);
}

/// A running Agent that takes input, and a card for it.
async fn card_for_running_agent(
    native: &str,
) -> (
    Fixture,
    Value,
    Box<dyn FnMut() -> Option<(PtyWriteCompletion, Vec<u8>, Vec<u8>)>>,
) {
    let mut fixture = working("claude").await;
    let store = fixture.actor.runtime_store.clone();
    let hooks = "settings.agents.agentStatusHooks";
    store
        .set_metadata(hooks, r#"{"claude":true,"codex":true}"#)
        .await
        .unwrap();
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    session.agent_identity.declared = Some("claude".into());
    session.agent_identity.detected = Some("claude");
    let writes = session.capture_test_write_receipts();
    make_group_chat(&mut fixture).await;
    hook(&mut fixture, "claude", native, "UserPromptSubmit", "").await;
    hook(&mut fixture, "claude", native, "Stop", "I may not push.").await;
    fixture.actor.rooms.typed.desktops.insert(1);
    let bot = json!({"target":{"kind":"bot","id":fixture.bot}});
    post(&mut fixture, "Release it", bot).await.unwrap();
    let ask = json!({
        "confirm":{"action":"Let that Agent push?","affects":"Everyone."},
        "agent":{"workspaceId":"workspace","tabId":"tab-recipient","send":"Yes, push it."}
    });
    let asked = tool(&mut fixture, "alera.ask_user", ask).await.unwrap();
    let press = json!({"messageId":uuid::Uuid::new_v4().to_string(),
        "questionId":asked["questionId"],"tabId":"tab-recipient","text":"Yes, push it."});
    (fixture, press, writes)
}

async fn refused_as_changed(fixture: &mut Fixture, press: Value) {
    let error = call(fixture, "sendQuestionToAgent", press)
        .await
        .unwrap_err();
    assert!(error.to_string().contains(CHANGED), "{error}");
    let store = fixture.actor.runtime_store.clone();
    assert_eq!(store.open_question_tabs().await.unwrap(), ["tab-recipient"]);
}

#[tokio::test]
async fn a_card_of_a_terminal_that_was_restarted_sends_nothing() {
    let native = uuid::Uuid::new_v4().to_string();
    let (mut fixture, press, _) = card_for_running_agent(&native).await;
    // The same ids, another process.
    let mut restarted = Session::driver_test_stub("recipient", 80, 24);
    restarted.agent_identity.declared = Some("claude".into());
    restarted.agent_identity.detected = Some("claude");
    let mut writes = restarted.capture_test_write_receipts();
    fixture.actor.sessions.insert("recipient".into(), restarted);
    refused_as_changed(&mut fixture, press).await;
    assert!(writes().is_none());
}

#[tokio::test]
async fn a_card_sends_nothing_after_the_agent_left_or_started_another_conversation() {
    let native = uuid::Uuid::new_v4().to_string();
    let (mut fixture, press, mut writes) = card_for_running_agent(&native).await;
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    session.agent_identity.departures += 1;
    refused_as_changed(&mut fixture, press).await;
    assert!(writes().is_none());

    let (mut fixture, press, mut writes) = card_for_running_agent(&native).await;
    let other = uuid::Uuid::new_v4().to_string();
    hook(&mut fixture, "claude", &other, "UserPromptSubmit", "").await;
    hook(&mut fixture, "claude", &other, "Stop", "Another task.").await;
    refused_as_changed(&mut fixture, press).await;
    assert!(writes().is_none());
}

#[test]
fn what_became_of_the_words_is_told_apart() {
    let state = |error: Option<String>| write_outcome(error.as_deref()).0;
    assert_eq!(state(None), RoomSendState::Sent);
    let revoked = format!("Management input {NOT_TYPED}; no automatic replay.");
    assert_eq!(state(Some(revoked)), RoomSendState::Failed);
    let pasted = format!("Management input {NOT_SUBMITTED}; paste may remain.");
    assert_eq!(state(Some(pasted)), RoomSendState::Pasted);
    let replaced = "Original PTY changed before acknowledgment.".to_owned();
    assert_eq!(state(Some(replaced)), RoomSendState::Unknown);
}
