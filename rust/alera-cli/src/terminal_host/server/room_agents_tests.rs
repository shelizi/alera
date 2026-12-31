use super::super::bot_work_requests_tests::tool;
use super::super::bot_worker_dispatch_tests::Fixture;
use super::super::bot_worker_tracking_tests::{hook, working};
use super::super::resumed_bot_work_tests::{close, open_elsewhere, says};
use super::super::room_delivery_tests::{call, page};
use crate::terminal_host::session::Session;
use alera_core::runtime::USER_ASSIGNMENTS;
use serde_json::{json, Value};

fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// An Agent the user opened, which works on something of its own.
async fn own(agent: &str, native: &str) -> Fixture {
    let mut fixture = working(agent).await;
    let store = fixture.actor.runtime_store.clone();
    for table in ["botAssignments", "roomMessages"] {
        sqlx::query(sqlx::AssertSqlSafe(format!("DELETE FROM {table}")))
            .execute(store.pool())
            .await
            .unwrap();
    }
    says(&mut fixture, "recipient", agent, native, "UserPromptSubmit").await;
    fixture
}

async fn agents(fixture: &mut Fixture) -> Vec<Value> {
    let found = call(fixture, "roomAgents", json!({})).await.unwrap();
    found["agents"].as_array().unwrap().clone()
}

async fn follow(fixture: &mut Fixture) -> Value {
    let target = json!({"workspaceId":"workspace","tabId":"tab-recipient"});
    let found = call(fixture, "followRoomAgent", target).await.unwrap();
    found["agents"][0].clone()
}

async fn told(fixture: &mut Fixture) -> usize {
    let page = page(fixture).await;
    let messages = page["messages"].as_array().unwrap().iter();
    messages
        .filter(|message| message["event"] == "reported")
        .count()
}

#[tokio::test]
async fn an_agent_reports_to_the_chat_only_while_the_user_has_added_it() {
    let native = id();
    let mut fixture = own("claude", &native).await;
    let shown = agents(&mut fixture).await.remove(0);
    assert_eq!(
        (
            &shown["link"],
            &shown["state"],
            &shown["projectName"],
            &shown["workspaceName"]
        ),
        (
            &json!("none"),
            &json!("working"),
            &json!("Fixture"),
            &json!("Main")
        )
    );
    assert_eq!(
        (&shown["problem"], &shown["agentName"]),
        (&Value::Null, &json!("Claude Code"))
    );
    says(&mut fixture, "recipient", "claude", &native, "Stop").await;
    assert_eq!(told(&mut fixture).await, 0);

    let added = follow(&mut fixture).await;
    assert_eq!(
        (&added["link"], &added["botName"]),
        (&json!("followed"), &Value::Null)
    );
    assert_eq!(
        follow(&mut fixture).await["assignmentId"],
        added["assignmentId"]
    );
    assert_eq!(told(&mut fixture).await, 0, "adding it is no news");
    hook(&mut fixture, "claude", &native, "UserPromptSubmit", "").await;
    hook(&mut fixture, "claude", &native, "Stop", "All green").await;
    assert_eq!(told(&mut fixture).await, 1);
    let store = fixture.actor.runtime_store.clone();
    assert!(store.queued_bot_wakes().await.unwrap().is_empty());

    let gone = json!({"assignmentId":added["assignmentId"]});
    let left = call(&mut fixture, "unfollowRoomAgent", gone.clone())
        .await
        .unwrap();
    assert_eq!(left["agents"][0]["link"], "none");
    call(&mut fixture, "unfollowRoomAgent", gone).await.unwrap();
    let before = told(&mut fixture).await;
    hook(&mut fixture, "claude", &native, "UserPromptSubmit", "").await;
    hook(&mut fixture, "claude", &native, "Stop", "Private").await;
    assert_eq!(told(&mut fixture).await, before);
}

#[tokio::test]
async fn an_added_agent_stays_added_when_its_conversation_goes_on() {
    for agent in ["claude", "codex", "copilot"] {
        let native = id();
        let mut fixture = own(agent, &native).await;
        says(&mut fixture, "recipient", agent, &native, "Stop").await;
        follow(&mut fixture).await;
        fixture.actor.lose_bot_worker("recipient", "closed").await;
        close(&mut fixture);
        let closed = agents(&mut fixture).await.remove(0);
        assert_eq!(
            (&closed["link"], &closed["state"]),
            (&json!("followed"), &json!("closed"))
        );
        open_elsewhere(&mut fixture).await;
        says(&mut fixture, "later", agent, &native, "UserPromptSubmit").await;
        says(&mut fixture, "later", agent, &native, "Stop").await;
        let shown = agents(&mut fixture).await;
        assert_eq!(shown.len(), 1, "{agent}");
        assert_eq!(shown[0]["link"], "followed", "{agent}");
        assert_eq!(told(&mut fixture).await, 1, "{agent}");
    }

    let native = id();
    let mut fixture = own("claude", &native).await;
    follow(&mut fixture).await;
    close(&mut fixture);
    let mut session = Session::driver_test_stub("recipient", 80, 24);
    session.agent_identity.resumed = Some("claude");
    fixture.actor.sessions.insert("recipient".into(), session);
    fixture.actor.recover_bot_work().await;
    hook(&mut fixture, "claude", &native, "UserPromptSubmit", "").await;
    hook(&mut fixture, "claude", &native, "Stop", "After the restart").await;
    assert_eq!(told(&mut fixture).await, 1);
}

#[tokio::test]
async fn accepted_progress_of_an_added_agent_ends_with_it() {
    let native = id();
    let mut fixture = own("claude", &native).await;
    follow(&mut fixture).await;
    hook(&mut fixture, "claude", &native, "Stop", "One").await;
    let first = agents(&mut fixture).await.remove(0)["assignmentId"].clone();
    let request = json!({"assignmentId":first,"evidence":"Good"});
    call(&mut fixture, "acceptAssignment", request)
        .await
        .unwrap();
    assert_eq!(agents(&mut fixture).await[0]["link"], "followed");
    hook(&mut fixture, "claude", &native, "UserPromptSubmit", "").await;
    hook(&mut fixture, "claude", &native, "Stop", "Two").await;
    assert_eq!(told(&mut fixture).await, 2);
    let second = agents(&mut fixture).await.remove(0)["assignmentId"].clone();
    assert_ne!(first, second);
    call(
        &mut fixture,
        "unfollowRoomAgent",
        json!({"assignmentId":second}),
    )
    .await
    .unwrap();
    assert_eq!(agents(&mut fixture).await[0]["link"], "none");
    let store = fixture.actor.runtime_store.clone();
    assert!(store
        .latest_bot_assignments(None, 5)
        .await
        .unwrap()
        .is_empty());
}

#[tokio::test]
async fn a_resumed_agent_without_work_says_so_and_can_be_added_before_it_speaks() {
    let native = id();
    let mut fixture = own("claude", &native).await;
    assert_eq!(agents(&mut fixture).await[0]["resumed"], false);
    close(&mut fixture);
    open_elsewhere(&mut fixture).await;
    let other = id();
    says(&mut fixture, "later", "claude", &other, "SessionStart").await;
    let shown = agents(&mut fixture).await.remove(0);
    assert_eq!(
        (&shown["resumed"], &shown["link"]),
        (&json!(true), &json!("none"))
    );
    let tab = shown["tabId"].clone();
    fixture.actor.agent_presence.remove("later");
    fixture
        .actor
        .sessions
        .get_mut("later")
        .unwrap()
        .agent_identity
        .detected = Some("claude");
    let target = json!({"workspaceId":"workspace","tabId":tab});
    let added = call(&mut fixture, "followRoomAgent", target).await.unwrap();
    assert_eq!(added["agents"][0]["link"], "followed");
    says(&mut fixture, "later", "claude", &other, "UserPromptSubmit").await;
    says(&mut fixture, "later", "claude", &other, "Stop").await;
    assert_eq!(told(&mut fixture).await, 1);
}

#[tokio::test]
async fn a_bot_and_the_user_see_the_same_state() {
    let native = id();
    let mut fixture = own("claude", &native).await;
    let added = follow(&mut fixture).await;
    let target = json!({"workspaceId":"workspace","tabId":"tab-recipient","handle":"recipient"});
    // The Bot takes over what the user added, so both hear of it once.
    let followed = tool(&mut fixture, "alera.follow_agent", target)
        .await
        .unwrap();
    assert_eq!(followed["assignmentId"], added["assignmentId"]);
    let shown = agents(&mut fixture).await.remove(0);
    assert_eq!(shown["link"], "followed");
    assert!(shown["botName"].is_string());
    hook(&mut fixture, "claude", &native, "Stop", "Done").await;
    let store = fixture.actor.runtime_store.clone();
    assert_eq!(store.queued_bot_wakes().await.unwrap().len(), 1);
    let gone = json!({"assignmentId":added["assignmentId"]});
    let left = call(&mut fixture, "unfollowRoomAgent", gone).await.unwrap();
    assert_eq!(left["agents"][0]["link"], "none");
    assert!(store.queued_bot_wakes().await.unwrap().is_empty());
}

#[tokio::test]
async fn given_work_cannot_be_taken_out_and_silent_agents_say_why() {
    let mut fixture = working("claude").await;
    hook(&mut fixture, "claude", &id(), "UserPromptSubmit", "").await;
    let shown = agents(&mut fixture).await.remove(0);
    assert_eq!(shown["link"], "work");
    let request = json!({"assignmentId":shown["assignmentId"]});
    assert!(call(&mut fixture, "unfollowRoomAgent", request)
        .await
        .is_err());

    let mut fixture = own("claude", &id()).await;
    let store = fixture.actor.runtime_store.clone();
    store
        .set_metadata("settings.agents.agentStatusHooks", r#"{"claude":false}"#)
        .await
        .unwrap();
    assert_eq!(agents(&mut fixture).await[0]["problem"], "hooksOff");
    let target = json!({"workspaceId":"workspace","tabId":"tab-recipient"});
    assert!(call(&mut fixture, "followRoomAgent", target).await.is_err());
    let items = store.latest_bot_assignments(None, 5).await.unwrap();
    assert!(items.iter().all(|item| item.bot_id != USER_ASSIGNMENTS));
}
