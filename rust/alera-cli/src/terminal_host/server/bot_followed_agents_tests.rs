use super::bot_work_requests_tests::tool;
use super::bot_worker_dispatch_tests::Fixture;
use super::bot_worker_tracking_tests::{hook, working};
use super::room_delivery_tests::{page, state};
use alera_core::runtime::{BotAssignmentState as State, RoomDelivery};
use chrono::Utc;
use serde_json::{json, Value};

fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// An Agent the user started, which has worked once.
async fn own(native: &str) -> Fixture {
    let mut fixture = working("claude").await;
    let store = fixture.actor.runtime_store.clone();
    for table in ["botAssignments", "roomMessages"] {
        sqlx::query(sqlx::AssertSqlSafe(format!("DELETE FROM {table}")))
            .execute(store.pool())
            .await
            .unwrap();
    }
    hook(&mut fixture, "claude", native, "UserPromptSubmit", "").await;
    fixture
}

fn target() -> Value {
    json!({"workspaceId":"workspace","tabId":"tab-recipient","handle":"recipient"})
}

async fn work(fixture: &Fixture, id: &Value) -> State {
    let store = &fixture.actor.runtime_store;
    let item = store.bot_assignment(id.as_str().unwrap()).await.unwrap();
    item.unwrap().state
}

async fn wakes(fixture: &Fixture) -> usize {
    let store = &fixture.actor.runtime_store;
    store.queued_bot_wakes().await.unwrap().len()
}

#[tokio::test]
async fn a_bot_sees_every_agent_and_follows_one() {
    let native = id();
    let mut fixture = own(&native).await;
    let agents = tool(&mut fixture, "alera.list_agents", json!({}))
        .await
        .unwrap();
    let agent = agents["items"][0].clone();
    assert_eq!(
        (&agent["handle"], &agent["state"], &agent["projectName"]),
        (&json!("recipient"), &json!("working"), &json!("Fixture"))
    );
    assert_eq!(
        (&agent["title"], &agent["prompt"]),
        (&json!("Worker"), &json!("Fix CI"))
    );
    assert!(agent["assignmentId"].is_null());
    let other = json!({"projectId":"elsewhere"});
    let other = tool(&mut fixture, "alera.list_agents", other)
        .await
        .unwrap();
    assert_eq!(other["total"], 0);

    let followed = tool(&mut fixture, "alera.follow_agent", target())
        .await
        .unwrap();
    let work_id = followed["assignmentId"].clone();
    assert_eq!(followed["state"], "running");
    let again = tool(&mut fixture, "alera.follow_agent", target())
        .await
        .unwrap();
    assert_eq!(again["assignmentId"], work_id);
    // Following is no news, and leaves the worktree free for a worker.
    assert_eq!(page(&mut fixture).await["messages"], json!([]));
    let store = fixture.actor.runtime_store.clone();
    assert!(store.busy_assignment_workspaces().await.unwrap().is_empty());
    store
        .check_bot_dispatch(&fixture.bot, "workspace")
        .await
        .unwrap();

    hook(&mut fixture, "claude", &native, "Stop", "All green").await;
    assert_eq!(work(&fixture, &work_id).await, State::Reported);
    assert_eq!(wakes(&fixture).await, 1);
    let agents = tool(&mut fixture, "alera.list_agents", json!({}))
        .await
        .unwrap();
    assert_eq!(agents["items"][0]["assignmentId"], work_id);
    assert_eq!(agents["items"][0]["lastAnswer"], "All green");

    let gone = json!({"assignmentId":work_id});
    tool(&mut fixture, "alera.unfollow_agent", gone.clone())
        .await
        .unwrap();
    assert_eq!(wakes(&fixture).await, 0);
    assert!(tool(&mut fixture, "alera.unfollow_agent", gone)
        .await
        .is_err());
}

#[tokio::test]
async fn an_instruction_waits_until_the_agent_is_idle() {
    let native = id();
    let mut fixture = own(&native).await;
    fixture.actor.rooms.enabled = true;
    let followed = tool(&mut fixture, "alera.follow_agent", target())
        .await
        .unwrap();
    let request = json!({"assignmentId":followed["assignmentId"],"text":"Add a test"});
    tool(&mut fixture, "alera.message_worker", request)
        .await
        .unwrap();
    let message = page(&mut fixture).await["messages"][0].clone();
    assert_eq!(message["author"], "bot");
    assert_eq!(message["target"]["kind"], "assignment");
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    let mut typed = session.capture_test_input();
    fixture.actor.handle_room_tick(Utc::now()).await;
    assert!(typed().is_none());
    assert_eq!(state(&fixture, &message).await, Some(RoomDelivery::Queued));

    hook(&mut fixture, "claude", &native, "Stop", "Done").await;
    fixture.actor.handle_room_tick(Utc::now()).await;
    let (text, _) = typed().unwrap();
    assert!(String::from_utf8(text).unwrap().contains("Add a test"));
}

#[tokio::test]
async fn an_idle_agent_is_followed_without_a_message_and_may_be_closed() {
    let native = id();
    let mut fixture = own(&native).await;
    hook(&mut fixture, "claude", &native, "Stop", "Done").await;
    let followed = tool(&mut fixture, "alera.follow_agent", target())
        .await
        .unwrap();
    let work_id = followed["assignmentId"].clone();
    assert_eq!(followed["state"], "reported");
    assert_eq!(wakes(&fixture).await, 0);
    hook(&mut fixture, "claude", &native, "UserPromptSubmit", "").await;
    assert_eq!(work(&fixture, &work_id).await, State::Running);
    fixture.actor.lose_bot_worker("recipient", "closed").await;
    assert_eq!(work(&fixture, &work_id).await, State::Stopped);
    assert_eq!(wakes(&fixture).await, 0);
}

#[tokio::test]
async fn only_a_known_agent_can_be_followed_and_reviewed_actions_stay_reviewed() {
    let native = id();
    let mut fixture = own(&native).await;
    for (key, value) in [("handle", "x"), ("tabId", "x"), ("workspaceId", "x")] {
        let mut wrong = target();
        wrong[key] = json!(value);
        assert!(tool(&mut fixture, "alera.follow_agent", wrong)
            .await
            .is_err());
    }
    let followed = tool(&mut fixture, "alera.follow_agent", target())
        .await
        .unwrap();
    let store = fixture.actor.runtime_store.clone();
    let mut prefs = store.management_preferences().await.unwrap();
    prefs.preferences.mcp_auto_approve = false;
    store
        .compare_and_set_management_preferences(prefs.revision, prefs.preferences)
        .await
        .unwrap();
    let request = json!({"assignmentId":followed["assignmentId"],"text":"Add a test"});
    let refused = tool(&mut fixture, "alera.message_worker", request).await;
    assert!(refused.unwrap_err().contains("reviews every action"));
}
