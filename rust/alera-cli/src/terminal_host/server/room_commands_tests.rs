use super::room_delivery_tests::{answer, call, page, post, prompts, room, state};
use alera_core::runtime::RoomDelivery;
use chrono::Utc;
use serde_json::json;

#[tokio::test]
async fn a_command_arrives_as_written_in_a_turn_of_its_own() {
    let mut fixture = room().await;
    let of_bot = json!({"botId":fixture.bot});
    let bot = json!({"target":{"kind":"bot","id":fixture.bot}});
    let none = call(&mut fixture, "roomCommands", of_bot.clone()).await.unwrap();
    assert_eq!(none["commands"], json!([]));
    let agent = &fixture.actor.management_agent;
    agent.test_commands(&fixture.generation, &["compact", "review"]);
    agent.test_connect_native(&fixture.generation);
    let known = call(&mut fixture, "roomCommands", of_bot).await.unwrap();
    assert_eq!(known["commands"][1]["name"], "review");
    assert!(known["commands"][0]["description"].is_string());

    let first = post(&mut fixture, "Begin", bot.clone()).await.unwrap();
    let command = post(&mut fixture, "/compact keep the plan", bot.clone()).await.unwrap();
    let after = post(&mut fixture, "And now?", bot.clone()).await.unwrap();
    // Neither joins the running turn, and the order stays.
    for waiting in [&command, &after] {
        assert_eq!(state(&fixture, waiting).await, Some(RoomDelivery::Queued));
    }
    answer(&mut fixture, 1, Some("room"), "Begun.").await;
    assert_eq!(state(&fixture, &first).await, Some(RoomDelivery::Answered));
    let sent = prompts(&fixture);
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[1]["text"], "/compact keep the plan");
    assert_eq!(sent[1]["message"], command["id"]);
    // Nothing joins the turn of the command either.
    fixture.actor.handle_room_tick(Utc::now()).await;
    assert_eq!(state(&fixture, &after).await, Some(RoomDelivery::Queued));

    // It says nothing, and still shows that it ran.
    let history = [
        json!({"kind":"userPrompt","text":"/compact keep the plan","origin":"room","message":command["id"]}),
        json!({"kind":"promptFinished","stopReason":"end_turn"}),
    ];
    let history: Vec<_> = (4..)
        .zip(history)
        .map(|(cursor, event)| alera_core::runtime::ManagementStoredEvent { cursor, event })
        .collect();
    let store = fixture.actor.runtime_store.clone();
    store
        .append_management_history(&fixture.chat, &fixture.generation, &history)
        .await
        .unwrap();
    fixture.actor.management_agent.test_end_turn(&fixture.generation);
    fixture.actor.handle_room_tick(Utc::now()).await;
    assert_eq!(state(&fixture, &command).await, Some(RoomDelivery::Answered));
    let page = page(&mut fixture).await;
    let ran = page["messages"].as_array().unwrap().last().unwrap().clone();
    assert_eq!((&ran["text"], &ran["replyTo"]), (&json!("Ran /compact."), &command["id"]));
    assert_eq!(state(&fixture, &after).await, Some(RoomDelivery::Answering));
}

#[tokio::test]
async fn what_the_agent_does_not_know_stays_a_message() {
    let mut fixture = room().await;
    let bot = json!({"target":{"kind":"bot","id":fixture.bot}});
    // Its commands are not known yet, so nothing is decided.
    let message = post(&mut fixture, "/etc/hosts is wrong", bot).await.unwrap();
    assert_eq!(state(&fixture, &message).await, Some(RoomDelivery::Queued));
    assert!(prompts(&fixture).is_empty());
    let agent = &fixture.actor.management_agent;
    agent.test_commands(&fixture.generation, &["compact"]);
    fixture.actor.handle_room_tick(Utc::now()).await;
    assert_eq!(state(&fixture, &message).await, Some(RoomDelivery::Answering));
    let text = prompts(&fixture)[0]["text"].as_str().unwrap().to_owned();
    assert!(text.starts_with("[Alera]") && text.ends_with("/etc/hosts is wrong"));
}
