use super::super::bot_worker_tracking_tests::{hook, working};
use super::super::room_delivery::ROOM_GENERATION;
use super::super::room_delivery_tests::{page, post, state};
use alera_core::runtime::{
    BotAssignmentAccepter, BotAssignmentEvent, NewBotAssignment, RoomDelivery,
};
use chrono::Utc;
use serde_json::json;

#[tokio::test]
async fn an_accepted_assignment_message_is_delivered_while_its_terminal_runs_new_work() {
    let native = uuid::Uuid::new_v4().to_string();
    let mut fixture = working("claude").await;
    fixture.actor.rooms.enabled = true;
    hook(&mut fixture, "claude", &native, "UserPromptSubmit", "").await;
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    let mut typed = session.capture_test_input();

    let message = post(
        &mut fixture,
        "Continue the accepted work",
        json!({"target":{"kind":"assignment","id":"assignment"}}),
    )
    .await
    .unwrap();
    assert_eq!(state(&fixture, &message).await, Some(RoomDelivery::Sending));
    let (text, _) = typed().unwrap();
    assert!(String::from_utf8(text)
        .unwrap()
        .contains("Continue the accepted work"));
    drop(typed);
    let instance = fixture.actor.sessions["recipient"].instance_id();

    let store = fixture.actor.runtime_store.clone();
    store
        .advance_bot_assignment(
            "assignment",
            BotAssignmentEvent::Reported {
                report: Some("The first task is ready".into()),
            },
            Utc::now(),
        )
        .await
        .unwrap();
    store
        .advance_bot_assignment(
            "assignment",
            BotAssignmentEvent::Accepted {
                by: BotAssignmentAccepter::User,
                evidence: "Reviewed the result".into(),
            },
            Utc::now(),
        )
        .await
        .unwrap();
    let next = NewBotAssignment {
        id: "assignment-next".into(),
        bot_id: fixture.bot.clone(),
        chat_id: fixture.chat.clone(),
        title: None,
        task: "Continue the work".into(),
        project_id: "project".into(),
        workspace_id: "workspace".into(),
        workspace_instance_id: "workspace-instance".into(),
        workspace_name: "Main".into(),
        profile_id: "worker".into(),
        profile_name: "Worker".into(),
        agent_type: "claude".into(),
    };
    store.create_bot_assignment(next, Utc::now()).await.unwrap();
    let (tab_id, session_id) = {
        let session = fixture.actor.sessions.get("recipient").unwrap();
        (session.tab_id.clone(), session.id.clone())
    };
    store
        .advance_bot_assignment(
            "assignment-next",
            BotAssignmentEvent::Started {
                tab_id,
                session_id,
                session_instance: instance,
            },
            Utc::now(),
        )
        .await
        .unwrap();
    hook(&mut fixture, "claude", &native, "UserPromptSubmit", "").await;

    fixture.actor.handle_room_tick(Utc::now()).await;
    fixture
        .actor
        .finish_management_agent_message(
            "recipient",
            instance,
            ROOM_GENERATION,
            message["id"].as_str().unwrap(),
            None,
        )
        .await;
    assert_eq!(
        state(&fixture, &message).await,
        Some(RoomDelivery::Delivered)
    );
}

#[tokio::test]
async fn a_sending_assignment_message_is_uncertain_when_its_terminal_closes() {
    let native = uuid::Uuid::new_v4().to_string();
    let mut fixture = working("claude").await;
    fixture.actor.rooms.enabled = true;
    hook(&mut fixture, "claude", &native, "UserPromptSubmit", "").await;
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    let mut typed = session.capture_test_input();
    let message = post(
        &mut fixture,
        "Continue the work",
        json!({"target":{"kind":"assignment","id":"assignment"}}),
    )
    .await
    .unwrap();
    let message_id = message["id"].clone();
    assert_eq!(state(&fixture, &message).await, Some(RoomDelivery::Sending));
    assert!(typed().is_some());
    drop(typed);

    fixture.actor.sessions.remove("recipient");
    fixture.actor.handle_room_tick(Utc::now()).await;
    assert_eq!(
        state(&fixture, &message).await,
        Some(RoomDelivery::Uncertain)
    );
    let messages = page(&mut fixture).await["messages"].clone();
    let closed = messages
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == message_id)
        .unwrap();
    assert_eq!(closed["problem"], "The Terminal closed while it was sent.");
}
