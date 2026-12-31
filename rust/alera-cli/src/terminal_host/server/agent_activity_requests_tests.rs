use super::super::actor_test_harness::test_actor;
use super::super::*;
use crate::agent_status::AgentHookEvent;
use crate::terminal_host::session::Session;
use alera_core::runtime::WorkspaceTabRecord;
use serde_json::{json, Value};
use std::collections::HashMap;

fn hook(name: &str, extra: Value) -> AgentHookEvent {
    let mut payload = json!({"hook_event_name": name, "session_id": "native"});
    for (key, value) in extra.as_object().unwrap() {
        payload[key] = value.clone();
    }
    AgentHookEvent {
        terminal_session_id: "recipient".into(),
        workspace_id: "workspace".into(),
        tab_id: "tab-recipient".into(),
        agent_type: "claude".into(),
        event_name: Some(name.into()),
        payload,
    }
}

async fn list(actor: &ServerActor) -> Vec<Value> {
    json!(actor.runtime_store.agent_activity().await.unwrap())
        .as_array()
        .unwrap()
        .clone()
}

#[tokio::test]
async fn an_agent_opened_by_hand_is_listed_but_not_posted_to_the_group_chat() {
    let dir = tempfile::tempdir().unwrap();
    let mut actor = test_actor(
        &dir,
        HashMap::new(),
        HashMap::from([(
            "recipient".into(),
            Session::driver_test_stub("recipient", 80, 24),
        )]),
    )
    .await;
    let store = actor.runtime_store.clone();
    store
        .set_metadata("settings.agents.agentStatusHooks", r#"{"claude":true}"#)
        .await
        .unwrap();
    store
        .upsert_workspace_tab(WorkspaceTabRecord {
            id: "tab-recipient".into(),
            workspace_id: "workspace".into(),
            kind: "terminal".into(),
            title: "Claude".into(),
            created_at: chrono::Utc::now(),
            updated_at: chrono::Utc::now(),
            payload: json!({"terminalSessionId": "recipient"}),
        })
        .await
        .unwrap();

    actor
        .handle_agent_hook_event(hook("UserPromptSubmit", json!({"prompt": "Fix it"})))
        .await;
    assert!(list(&actor).await.is_empty(), "a running turn is live only");
    let report = format!("Fixed\n  {}", "字".repeat(300));
    actor
        .handle_agent_hook_event(hook("Stop", json!({"last_assistant_message": report})))
        .await;
    let first = list(&actor).await.remove(0);
    assert_eq!(first["sessionId"], "recipient");
    assert_eq!(first["assigned"], false);
    assert_eq!(first["workspaceId"], "workspace");
    assert_eq!(first["title"], "Claude");
    assert_eq!(first["readAt"], 0);
    let preview = first["preview"].as_str().unwrap();
    assert!(preview.starts_with("Fixed 字"));
    assert_eq!(preview.chars().count(), 200);
    assert_eq!(
        first["finishedAt"].as_i64().unwrap(),
        actor
            .agent_presence
            .get("recipient")
            .unwrap()
            .state_started_at
            .timestamp_micros()
    );

    // The unseen result stays while the Agent goes on, and after it is gone.
    actor
        .handle_agent_hook_event(hook("UserPromptSubmit", json!({"prompt": "Next"})))
        .await;
    assert_eq!(list(&actor).await, std::slice::from_ref(&first));
    actor.agent_presence.remove("recipient");
    assert_eq!(list(&actor).await, [first]);

    let posted: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM roomMessages")
        .fetch_one(store.pool())
        .await
        .unwrap();
    assert_eq!(posted, 0);
}

#[test]
fn a_phone_may_use_the_feed_and_is_told_so() {
    use crate::terminal_host::protocol::RUNTIME_HOST_MOBILE_AGENT_ACTIVITY_CAPABILITY;
    assert!(mobile_gateway_surface::MOBILE_HELLO_CAPABILITIES
        .contains(&RUNTIME_HOST_MOBILE_AGENT_ACTIVITY_CAPABILITY));
    for method in ["list", "markRead", "markUnread", "clear"] {
        let policy = request_route_policy::request_route_policy(&format!("agentActivity.{method}"));
        assert!(policy.mobile_allowed);
    }
}
