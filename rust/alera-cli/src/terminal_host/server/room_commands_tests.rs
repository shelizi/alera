use super::super::room_delivery_tests::{answer, call, page, post, prompts, room, state};
use alera_core::runtime::RoomDelivery;
use chrono::Utc;
use serde_json::json;

#[tokio::test]
async fn a_command_arrives_as_written_in_a_turn_of_its_own() {
    let mut fixture = room().await;
    let of_bot = json!({"botId":fixture.bot});
    let bot = json!({"target":{"kind":"bot","id":fixture.bot}});
    let none = call(&mut fixture, "roomCommands", of_bot.clone())
        .await
        .unwrap();
    assert_eq!(none["commands"], json!([]));
    let agent = &fixture.actor.management_agent;
    agent.test_commands(&fixture.generation, &["compact", "review"]);
    agent.test_connect_native(&fixture.generation);
    let known = call(&mut fixture, "roomCommands", of_bot).await.unwrap();
    assert_eq!(known["commands"][1]["name"], "review");
    assert!(known["commands"][0]["description"].is_string());

    let first = post(&mut fixture, "Begin", bot.clone()).await.unwrap();
    let command = post(&mut fixture, "/compact keep the plan", bot.clone())
        .await
        .unwrap();
    let after = post(&mut fixture, "And now?", bot.clone()).await.unwrap();
    // Only the command waits. Words join the running turn at once.
    assert_eq!(state(&fixture, &command).await, Some(RoomDelivery::Queued));
    assert_eq!(state(&fixture, &after).await, Some(RoomDelivery::Answering));
    fixture
        .actor
        .management_agent
        .test_join(&fixture.generation);
    answer(&mut fixture, 1, Some("room"), "Begun.").await;
    assert_eq!(state(&fixture, &first).await, Some(RoomDelivery::Answered));
    let sent = prompts(&fixture);
    assert_eq!(sent.len(), 3);
    assert_eq!(sent[2]["text"], "/compact keep the plan");
    assert_eq!(sent[2]["message"], command["id"]);
    let joined = after;
    // Nothing joins the turn of the command either.
    let after = post(&mut fixture, "What is left?", bot.clone())
        .await
        .unwrap();
    assert_eq!(state(&fixture, &after).await, Some(RoomDelivery::Queued));

    // It says nothing, and still shows that it ran.
    let history = [
        json!({"kind":"userPrompt","text":"And now?","origin":"room","message":joined["id"]}),
        json!({"update":{"sessionUpdate":"agent_message_chunk","content":{"text":"Nearly done."}}}),
        json!({"kind":"promptFinished","stopReason":"end_turn"}),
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
    fixture
        .actor
        .management_agent
        .test_end_turn(&fixture.generation);
    fixture.actor.handle_room_tick(Utc::now()).await;
    assert_eq!(
        state(&fixture, &command).await,
        Some(RoomDelivery::Answered)
    );
    let page = page(&mut fixture).await;
    let ran = page["messages"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(
        (&ran["text"], &ran["replyTo"]),
        (&json!("Ran /compact."), &command["id"])
    );
    assert_eq!(state(&fixture, &after).await, Some(RoomDelivery::Answering));
}

#[tokio::test]
async fn what_the_agent_does_not_know_stays_a_message() {
    let mut fixture = room().await;
    let bot = json!({"target":{"kind":"bot","id":fixture.bot}});
    // Its commands are not known yet, so nothing is decided.
    let message = post(&mut fixture, "/etc/hosts is wrong", bot)
        .await
        .unwrap();
    assert_eq!(state(&fixture, &message).await, Some(RoomDelivery::Queued));
    assert!(prompts(&fixture).is_empty());
    let agent = &fixture.actor.management_agent;
    agent.test_commands(&fixture.generation, &["compact"]);
    fixture.actor.handle_room_tick(Utc::now()).await;
    assert_eq!(
        state(&fixture, &message).await,
        Some(RoomDelivery::Answering)
    );
    let text = prompts(&fixture)[0]["text"].as_str().unwrap().to_owned();
    assert!(text.starts_with("[Alera]") && text.ends_with("/etc/hosts is wrong"));
}

#[tokio::test]
async fn stopping_an_answer_keeps_what_was_said_and_what_waits() {
    let mut fixture = room().await;
    let of_bot = json!({"botId":fixture.bot});
    let stop = call(&mut fixture, "stopRoomAnswer", of_bot.clone())
        .await
        .unwrap();
    assert_eq!(stop["stopped"], false);
    // A turn the user began in the chat of the Bot itself goes on.
    let agent = &fixture.actor.management_agent;
    agent.prompt(&fixture.generation, "Hi".into()).unwrap();
    let stop = call(&mut fixture, "stopRoomAnswer", of_bot.clone())
        .await
        .unwrap();
    assert_eq!(stop["stopped"], false);
    fixture
        .actor
        .management_agent
        .test_end_turn(&fixture.generation);

    let bot = json!({"target":{"kind":"bot","id":fixture.bot}});
    let first = post(&mut fixture, "Look at it", bot.clone()).await.unwrap();
    let second = post(&mut fixture, "And then this", bot).await.unwrap();
    let stop = call(&mut fixture, "stopRoomAnswer", of_bot).await.unwrap();
    assert_eq!(stop["stopped"], true);
    let live = fixture
        .actor
        .management_agent
        .named_status(&fixture.chat)
        .unwrap();
    assert_eq!(live["phase"], "cancelling");
    let history = [
        json!({"kind":"userPrompt","text":"[Alera]","origin":"room","message":first["id"]}),
        json!({"kind":"update","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"So far"}}}),
        json!({"kind":"promptFinished","stopReason":"cancelled"}),
    ];
    let history: Vec<_> = (1..)
        .zip(history)
        .map(|(cursor, event)| alera_core::runtime::ManagementStoredEvent { cursor, event })
        .collect();
    let store = fixture.actor.runtime_store.clone();
    store
        .append_management_history(&fixture.chat, &fixture.generation, &history)
        .await
        .unwrap();
    fixture
        .actor
        .management_agent
        .test_end_turn(&fixture.generation);
    fixture.actor.handle_room_tick(Utc::now()).await;
    assert_eq!(
        state(&fixture, &first).await,
        Some(RoomDelivery::Interrupted)
    );
    assert_eq!(
        state(&fixture, &second).await,
        Some(RoomDelivery::Answering)
    );
    let page = page(&mut fixture).await;
    let said = page["messages"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(
        (&said["text"], &said["replyTo"]),
        (&json!("So far"), &first["id"])
    );
}
