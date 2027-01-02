#![cfg(test)]

use super::bot_wake_queue_tests::{report, sent, tick, waking};
use super::bot_work_requests_tests::tool;
use super::room_delivery_tests::{answer, call, room};
use alera_core::runtime::{
    BotScheduleResult, ManagementBots, ManagementStoredEvent, NewBotAssignment,
};
use chrono::{Duration, Utc};
use serde_json::json;
use std::collections::HashMap;

#[tokio::test]
async fn bot_manages_countdown_and_group_chat_timers_and_coalesces_due_reminders() {
    let mut fixture = waking().await;
    let store = fixture.actor.runtime_store.clone();
    let chat = fixture.chat.clone();
    store.set_room_chat(&fixture.bot, &chat).await.unwrap();
    store
        .edit_management_bots(None, |all| {
            all.bots[0].own_session_ids = vec![chat.clone()];
            Ok(())
        })
        .await
        .unwrap();
    fixture
        .actor
        .management_agent
        .test_begin_action_turn(&fixture.generation);

    // Create two countdown timers via MCP tool. Both default to group chat delivery.
    let first = tool(
        &mut fixture,
        "alera.set_schedule",
        json!({"name":"Check build","prompt":"Look at CI","delaySeconds":60}),
    )
    .await
    .unwrap();
    let first_id = first["item"]["id"].as_str().unwrap().to_owned();
    assert_eq!(first["item"]["deliverToGroupChat"], true);
    assert_eq!(first["item"]["enabled"], true);

    let second = tool(
        &mut fixture,
        "alera.set_schedule",
        json!({"name":"Check logs","prompt":"Look at logs","delaySeconds":65}),
    )
    .await
    .unwrap();
    let second_id = second["item"]["id"].as_str().unwrap().to_owned();

    let listed = tool(&mut fixture, "alera.list_schedules", json!({}))
        .await
        .unwrap();
    assert_eq!(listed["items"].as_array().unwrap().len(), 2);

    // Update name via MCP without losing timing or group chat delivery.
    let updated = tool(
        &mut fixture,
        "alera.set_schedule",
        json!({"id":first_id,"name":"Check CI build"}),
    )
    .await
    .unwrap();
    assert_eq!(updated["item"]["name"], "Check CI build");
    assert_eq!(updated["item"]["deliverToGroupChat"], true);

    fixture
        .actor
        .management_agent
        .test_end_turn(&fixture.generation);
    // Make both due at the same time.
    let past = Utc::now() - Duration::seconds(5);
    fixture
        .actor
        .edit_bots(None, move |all: &mut ManagementBots| {
            for item in &mut all.schedules {
                item.next_run_at = Some(past);
            }
            Ok(())
        })
        .await
        .unwrap();
    fixture.actor.handle_bot_schedule_tick().await;
    // Neither opened a standalone schedule chat.
    let all = fixture.actor.bots().await.unwrap();
    assert!(all.schedules.iter().all(|item| item.session_id.is_none()));
    assert!(all
        .schedules
        .iter()
        .all(|item| item.last_result == Some(BotScheduleResult::Running)));
    assert_eq!(store.queued_bot_reminders().await.unwrap().len(), 2);

    // Restart recovery keeps queued group-chat reminders alive rather than failing them.
    fixture.actor.start_bot_schedules(&HashMap::new()).await;
    let all = fixture.actor.bots().await.unwrap();
    assert!(all
        .schedules
        .iter()
        .all(|item| item.last_result == Some(BotScheduleResult::Running)));

    // Also queue a worker report right beside the timers.
    let now = Utc::now();
    report(&fixture, 1, "Worker finished", now).await;
    tick(&mut fixture, now).await;
    assert!(sent(&fixture).is_empty());

    // After collect + settle windows, all three coalesce into one wake message.
    tick(&mut fixture, now + Duration::seconds(11)).await;
    tick(&mut fixture, now + Duration::seconds(14)).await;
    let messages = sent(&fixture);
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0]["origin"], "wake");
    let text = messages[0]["text"].as_str().unwrap();
    assert!(text.contains("Timer: Check CI build"), "{text}");
    assert!(text.contains("Timer: Check logs"), "{text}");
    assert!(text.contains("Title: Task 1"), "{text}");

    let all = fixture.actor.bots().await.unwrap();
    assert!(all
        .schedules
        .iter()
        .all(|item| item.last_result == Some(BotScheduleResult::Done)));

    // Cancel/delete via MCP.
    fixture
        .actor
        .management_agent
        .test_begin_action_turn(&fixture.generation);
    let deleted = tool(
        &mut fixture,
        "alera.delete_schedule",
        json!({"id":second_id}),
    )
    .await
    .unwrap();
    assert_eq!(deleted["deleted"], true);
    let listed = tool(&mut fixture, "alera.list_schedules", json!({}))
        .await
        .unwrap();
    assert_eq!(listed["items"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn group_chat_timer_waits_while_lead_is_busy_and_preserves_flag_when_toggled() {
    let mut fixture = waking().await;
    let store = fixture.actor.runtime_store.clone();
    let chat = fixture.chat.clone();
    store.set_room_chat(&fixture.bot, &chat).await.unwrap();

    // Keep the lead busy with a running turn.
    fixture
        .actor
        .management_agent
        .prompt(&fixture.generation, "working".into())
        .unwrap();

    let created = tool(
        &mut fixture,
        "alera.set_schedule",
        json!({"name":"Later","prompt":"Ping lead","delaySeconds":30}),
    )
    .await
    .unwrap();
    let id = created["item"]["id"].as_str().unwrap().to_owned();

    // An older client toggles enabled without sending deliverToGroupChat; flag stays true.
    let full = fixture.actor.bots().await.unwrap();
    let schedule = full
        .schedules
        .into_iter()
        .find(|item| item.id == id)
        .unwrap();
    call(
        &mut fixture,
        "saveBotSchedule",
        json!({
            "id": schedule.id,
            "botId": schedule.bot_id,
            "name": schedule.name,
            "prompt": schedule.prompt,
            "schedule": schedule.schedule,
            "enabled": false,
        }),
    )
    .await
    .unwrap();
    let after = fixture.actor.bots().await.unwrap();
    assert!(after.schedules[0].deliver_to_group_chat);
    assert_eq!(after.schedules[0].countdown_seconds, Some(30));

    // Queue reminder while busy and verify it waits until free.
    let now = Utc::now();
    store
        .enqueue_bot_reminder(
            alera_core::runtime::BotReminderKind::Schedule,
            &id,
            "schedule:busy:1",
            &fixture.bot,
            &chat,
            "Later",
            "Ping lead",
            now,
        )
        .await
        .unwrap();
    let before = sent(&fixture).len();
    tick(&mut fixture, now + Duration::seconds(11)).await;
    tick(&mut fixture, now + Duration::seconds(15)).await;
    assert_eq!(sent(&fixture).len(), before);

    // Once free, the reminder is delivered.
    fixture
        .actor
        .management_agent
        .test_end_turn(&fixture.generation);
    tick(&mut fixture, now + Duration::seconds(16)).await;
    tick(&mut fixture, now + Duration::seconds(19)).await;
    assert_eq!(sent(&fixture).len(), before + 1);
    assert!(sent(&fixture).last().unwrap()["text"]
        .as_str()
        .unwrap()
        .contains("Timer: Later"));
}

#[tokio::test]
async fn todos_remind_in_order_on_turn_end_and_wait_satisfaction_without_looping() {
    let mut fixture = room().await;
    let store = fixture.actor.runtime_store.clone();
    let bot = fixture.bot.clone();
    fixture.actor.bot_wakes.enabled = true;
    store.set_room_lead(Some(&bot)).await.unwrap();
    fixture
        .actor
        .management_agent
        .test_begin_action_turn(&fixture.generation);

    // Create a running assignment to wait on.
    let work_id = uuid::Uuid::new_v4().to_string();
    let now = Utc::now();
    store
        .create_bot_assignment(
            NewBotAssignment {
                id: work_id.clone(),
                bot_id: bot.clone(),
                chat_id: fixture.chat.clone(),
                title: Some("Build feature".into()),
                task: "Implement".into(),
                project_id: "project".into(),
                workspace_id: "workspace".into(),
                workspace_instance_id: "instance".into(),
                workspace_name: "Main".into(),
                profile_id: "worker".into(),
                profile_name: "Worker".into(),
                agent_type: "claude".into(),
            },
            now,
        )
        .await
        .unwrap();
    store
        .advance_bot_assignment(
            &work_id,
            alera_core::runtime::BotAssignmentEvent::Started {
                tab_id: "t".into(),
                session_id: "s".into(),
                session_instance: 1,
            },
            now,
        )
        .await
        .unwrap();

    let first = tool(
        &mut fixture,
        "alera.upsert_todo",
        json!({
            "title":"Wait for build",
            "content":"Check build output",
            "waitForAssignmentId":work_id
        }),
    )
    .await
    .unwrap();
    let first_id = first["item"]["id"].as_str().unwrap().to_owned();
    let second = tool(
        &mut fixture,
        "alera.upsert_todo",
        json!({"content":"Draft summary"}),
    )
    .await
    .unwrap();
    let second_id = second["item"]["id"].as_str().unwrap().to_owned();
    tool(
        &mut fixture,
        "alera.upsert_todo",
        json!({
            "title":"Delegated check",
            "content":"Review the worker's result",
            "status":"inProgress",
            "assignmentId":work_id,
            "waitForAssignmentId":work_id
        }),
    )
    .await
    .unwrap();
    fixture
        .actor
        .management_agent
        .test_end_turn(&fixture.generation);

    let rooms = call(&mut fixture, "rooms", json!({})).await.unwrap();
    assert!(rooms["room"]["features"]
        .as_array()
        .unwrap()
        .contains(&json!("todos")));
    assert_eq!(rooms["room"]["todos"].as_array().unwrap().len(), 3);
    assert_eq!(rooms["room"]["todos"][0]["title"], "Wait for build");
    assert_eq!(rooms["room"]["todos"][0]["details"], "Check build output");
    assert_eq!(
        rooms["room"]["todos"][0]["content"],
        "Wait for build\nCheck build output"
    );
    fixture
        .actor
        .management_agent
        .test_begin_action_turn(&fixture.generation);
    let listed = tool(&mut fixture, "alera.list_todos", json!({}))
        .await
        .unwrap();
    assert_eq!(listed["items"][0]["title"], "Wait for build");
    assert_eq!(listed["items"][0]["content"], "Check build output");
    assert_eq!(listed["items"][1]["title"], "Draft summary");
    assert_eq!(listed["items"][2]["title"], "Delegated check");

    // Finish a turn while one item waits -> queue the complete list once.
    answer(&mut fixture, 1, None, "Done.").await;
    let queued = store.queued_bot_reminders().await.unwrap();
    assert_eq!(queued.len(), 1);
    assert_eq!(queued[0].title, "Open lead todos");
    assert!(
        queued[0].body.contains("order is only a reference"),
        "{}",
        queued[0].body
    );
    assert!(
        queued[0].body.contains("1. [Waiting] Wait for build")
            && queued[0].body.contains("2. [Ready to start] Draft summary")
            && queued[0].body.contains("3. [Waiting] Delegated check"),
        "{}",
        queued[0].body
    );
    assert!(
        !queued[0].body.contains("Check build output"),
        "{}",
        queued[0].body
    );
    assert!(
        queued[0].body.contains("Waiting for Agent: Build feature"),
        "{}",
        queued[0].body
    );

    // Worker reports -> replace the queued snapshot with the complete updated list.
    store
        .advance_bot_assignment(
            &work_id,
            alera_core::runtime::BotAssignmentEvent::Reported {
                report: Some("All green.".into()),
            },
            now,
        )
        .await
        .unwrap();
    tick(&mut fixture, now).await;
    let queued = store.queued_bot_reminders().await.unwrap();
    assert_eq!(queued.len(), 1);
    assert!(queued[0]
        .body
        .contains("1. [Ready to start] Wait for build"));
    assert!(queued[0].body.contains("2. [Ready to start] Draft summary"));
    assert!(queued[0]
        .body
        .contains("3. [Ready to start] Delegated check"));
    assert!(queued[0]
        .body
        .contains("3. [Ready to start] Delegated check - Wait condition resolved: Build feature"));
    assert!(!queued[0].body.contains("Review the worker's result"));

    // A todo reminder wakes the lead on its own only after a day. Reply
    // ALERA_OK -> not posted to group chat and not re-reminded.
    tick(&mut fixture, now + Duration::hours(24)).await;
    tick(
        &mut fixture,
        now + Duration::hours(24) + Duration::seconds(3),
    )
    .await;
    let wake_events = [
        ManagementStoredEvent {
            cursor: 4,
            event: json!({"kind":"userPrompt","origin":"wake","text":"[Alera] Reminder."}),
        },
        ManagementStoredEvent {
            cursor: 5,
            event: json!({"kind":"update","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"ALERA_OK"}}}),
        },
        ManagementStoredEvent {
            cursor: 6,
            event: json!({"kind":"promptFinished","stopReason":"end_turn"}),
        },
    ];
    store
        .append_management_history(&fixture.chat, &fixture.generation, &wake_events)
        .await
        .unwrap();
    fixture
        .actor
        .management_agent
        .test_end_turn(&fixture.generation);
    fixture
        .actor
        .handle_room_tick(now + Duration::seconds(20))
        .await;
    assert!(store.queued_bot_reminders().await.unwrap().is_empty());
    let messages = call(&mut fixture, "roomMessages", json!({"projectId":"project"}))
        .await
        .unwrap();
    let bot_texts: Vec<&str> = messages["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["author"] == "bot")
        .filter_map(|m| m["text"].as_str())
        .collect();
    assert!(!bot_texts.iter().any(|text| text.contains("ALERA_OK")));

    // Completing one todo changes the list, so the next turn includes every remaining item.
    call(
        &mut fixture,
        "saveLeadTodo",
        json!({"id":first_id,"status":"completed"}),
    )
    .await
    .unwrap();
    answer(&mut fixture, 7, None, "Updated.").await;
    let queued = store.queued_bot_reminders().await.unwrap();
    assert_eq!(queued.len(), 1);
    assert!(queued[0].body.contains("1. [Ready to start] Draft summary"));
    assert!(
        queued[0].body.contains("2. [Ready to start] Delegated check"),
        "{}",
        queued[0].body
    );

    // Reorder and delete via RPC.
    let reordered = call(
        &mut fixture,
        "saveLeadTodo",
        json!({"id":second_id,"order":0}),
    )
    .await
    .unwrap();
    assert_eq!(reordered["items"][0]["id"], second_id);
    let after_delete = call(&mut fixture, "deleteLeadTodo", json!({"id":first_id}))
        .await
        .unwrap();
    assert_eq!(after_delete["items"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn only_the_lead_is_told_what_happens_to_an_open_todo() {
    let mut fixture = room().await;
    let store = fixture.actor.runtime_store.clone();
    fixture
        .actor
        .management_agent
        .test_begin_action_turn(&fixture.generation);
    store.set_room_lead(None).await.unwrap();
    let open = json!({"title":"Draft summary"});
    let plain = tool(&mut fixture, "alera.upsert_todo", open.clone())
        .await
        .unwrap();
    assert!(plain.get("note").is_none());

    store.set_room_lead(Some(&fixture.bot)).await.unwrap();
    let told = tool(&mut fixture, "alera.upsert_todo", open).await.unwrap();
    let note = told["note"].as_str().unwrap();
    for rule in [
        "does not dispatch",
        "waitForAssignmentId when it waits for a worker",
        "inProgress when it waits for the user",
    ] {
        assert!(note.contains(rule), "{note}");
    }
    let asked = json!({"id":told["item"]["id"],"status":"inProgress"});
    let asked = tool(&mut fixture, "alera.upsert_todo", asked)
        .await
        .unwrap();
    assert!(asked.get("note").is_none());
}
