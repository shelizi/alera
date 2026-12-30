use super::{fresh, hook, id, target, tool};
use crate::agent_status::AgentHookEvent;
use crate::terminal_host::orchestration::agent_presence::AgentPresenceState;
use serde_json::{json, Value};

fn event(agent: &str, name: &str, native: &str, extra: Value) -> AgentHookEvent {
    let mut payload = json!({"hook_event_name":name, "session_id":native,"prompt":"Child task"});
    payload
        .as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    AgentHookEvent {
        terminal_session_id: "recipient".into(),
        workspace_id: "workspace".into(),
        tab_id: "tab-recipient".into(),
        agent_type: agent.into(),
        event_name: Some(name.into()),
        payload,
    }
}

#[tokio::test]
async fn child_lifecycle_does_not_replace_or_finish_the_main_turn() {
    for agent in ["grok", "claude", "codex"] {
        let mut fixture = fresh(agent).await;
        let parent = id();
        let child = id();
        hook(&mut fixture, agent, &parent, "UserPromptSubmit", "").await;
        let before = fixture
            .actor
            .agent_presence
            .get("recipient")
            .unwrap()
            .clone();
        for marker in [
            json!({"parentSessionId":parent}),
            json!({"parent_conversation_id":parent}),
            json!({"parent_thread_id":parent}),
            json!({"agent_id":"child"}),
            json!({"source":"subagent"}),
            json!({"isSubagent":true}),
        ] {
            for name in ["SessionStart", "UserPromptSubmit", "Stop", "SessionEnd"] {
                fixture
                    .actor
                    .handle_agent_hook_event(event(agent, name, &child, marker.clone()))
                    .await;
                let live = fixture.actor.agent_presence.get("recipient").unwrap();
                assert_eq!(
                    live.state,
                    AgentPresenceState::Working,
                    "{agent} {name} {marker}"
                );
                assert_eq!(live.conversation_id, before.conversation_id);
                assert_eq!(live.prompt, before.prompt);
                assert_eq!(live.state_started_at, before.state_started_at);
            }
        }
        hook(&mut fixture, agent, &parent, "Stop", "Parent finished").await;
        assert_eq!(
            fixture.actor.agent_presence.get("recipient").unwrap().state,
            AgentPresenceState::Done
        );
    }
}

#[tokio::test]
async fn grok_late_start_keeps_the_parent_reachable_until_a_real_switch() {
    let mut fixture = fresh("grok").await;
    let parent = id();
    let other = id();
    hook(&mut fixture, "grok", &parent, "SessionStart", "").await;
    assert_eq!(
        fixture.actor.sessions["recipient"].unreported_agent(),
        Some("grok")
    );
    hook(&mut fixture, "grok", &parent, "UserPromptSubmit", "").await;
    let before = fixture
        .actor
        .agent_presence
        .get("recipient")
        .unwrap()
        .conversation_id
        .clone();
    assert!(before.is_some());
    for native in [&parent, &other] {
        hook(&mut fixture, "grok", native, "SessionStart", "").await;
        let live = fixture.actor.agent_presence.get("recipient").unwrap();
        assert_eq!(live.state, AgentPresenceState::Working);
        assert_eq!(live.conversation_id, before);
    }
    tool(&mut fixture, "alera.follow_agent", target())
        .await
        .unwrap();
    let workspace = fixture
        .actor
        .management_workspace_target("workspace")
        .await
        .unwrap();
    fixture
        .actor
        .capture_management_agent_input(workspace, "tab-recipient", "recipient")
        .unwrap();
    fixture
        .actor
        .handle_agent_hook_event(event(
            "grok",
            "SessionStart",
            &other,
            json!({"source":"load"}),
        ))
        .await;
    hook(&mut fixture, "grok", &other, "UserPromptSubmit", "").await;
    let now = fixture.actor.agent_presence.get("recipient").unwrap();
    assert_ne!(now.conversation_id, before);
    hook(&mut fixture, "grok", &other, "SessionEnd", "").await;
    assert!(fixture.actor.agent_presence.get("recipient").is_none());
}

#[tokio::test]
async fn grok_subagent_work_updates_the_parent_without_replacing_or_finishing_it() {
    let mut fixture = fresh("grok").await;
    let parent = id();
    let child = id();
    hook(&mut fixture, "grok", &parent, "UserPromptSubmit", "").await;
    hook(&mut fixture, "grok", &parent, "Stop", "Parent done").await;
    let before = fixture
        .actor
        .agent_presence
        .get("recipient")
        .unwrap()
        .clone();
    assert_eq!(before.state, AgentPresenceState::Done);

    fixture
        .actor
        .handle_agent_hook_event(event(
            "grok",
            "SubagentStart",
            &child,
            json!({"subagentType":"context-explorer"}),
        ))
        .await;
    let live = fixture.actor.agent_presence.get("recipient").unwrap();
    assert_eq!(live.state, AgentPresenceState::Working);
    assert_eq!(live.conversation_id, before.conversation_id);

    fixture
        .actor
        .handle_agent_hook_event(event(
            "grok",
            "SubagentStop",
            &child,
            json!({"subagentType":"context-explorer","lastAssistantMessage":"Child done"}),
        ))
        .await;
    let live = fixture.actor.agent_presence.get("recipient").unwrap();
    assert_eq!(live.state, AgentPresenceState::Working);
    assert_eq!(live.conversation_id, before.conversation_id);

    hook(&mut fixture, "grok", &parent, "Stop", "Parent finished").await;
    assert_eq!(
        fixture.actor.agent_presence.get("recipient").unwrap().state,
        AgentPresenceState::Done
    );
}
