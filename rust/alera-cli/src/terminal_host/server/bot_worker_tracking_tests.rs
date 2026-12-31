#![cfg(test)]

use super::bot_work_requests_tests::tool;
use super::bot_worker_dispatch_tests::Fixture;
use crate::agent_status::AgentHookEvent;
use crate::terminal_host::session::Session;
use alera_core::runtime::{
    BotAssignment, BotAssignmentEvent, BotAssignmentState as State, BotQuotaPauseKind,
    NewBotAssignment, WorkspaceTabRecord,
};
use chrono::{Duration, Utc};
use serde_json::json;

const WORKER: &str = "assignment";

/// A worker that is already at work in the Terminal `recipient`.
pub(super) async fn working(agent: &str) -> Fixture {
    working_on(WORKER, agent).await
}

pub(super) async fn working_on(work: &str, agent: &str) -> Fixture {
    let mut fixture = Fixture::new(true).await;
    let session = Session::driver_test_stub("recipient", 80, 24);
    let now = Utc::now();
    let store = fixture.actor.runtime_store.clone();
    store
        .set_metadata(
            "settings.agents.agentStatusHooks",
            r#"{"claude":true,"codex":true,"copilot":true}"#,
        )
        .await
        .unwrap();
    store
        .upsert_workspace_tab(WorkspaceTabRecord {
            id: session.tab_id.clone(),
            workspace_id: "workspace".into(),
            kind: "terminal".into(),
            title: "Worker".into(),
            created_at: now,
            updated_at: now,
            payload: json!({"terminalSessionId":"recipient"}),
        })
        .await
        .unwrap();
    store
        .create_bot_assignment(
            NewBotAssignment {
                id: work.into(),
                bot_id: fixture.bot.clone(),
                chat_id: fixture.chat.clone(),
                title: None,
                task: "Fix CI".into(),
                project_id: "project".into(),
                workspace_id: "workspace".into(),
                workspace_instance_id: "workspace-instance".into(),
                workspace_name: "Main".into(),
                profile_id: "worker".into(),
                profile_name: "Worker".into(),
                agent_type: agent.into(),
            },
            now,
        )
        .await
        .unwrap();
    store
        .advance_bot_assignment(
            work,
            BotAssignmentEvent::Started {
                tab_id: session.tab_id.clone(),
                session_id: session.id.clone(),
                session_instance: session.instance_id(),
            },
            now,
        )
        .await
        .unwrap();
    fixture.actor.sessions.insert("recipient".into(), session);
    fixture
}

pub(super) async fn hook(
    fixture: &mut Fixture,
    agent: &str,
    conversation: &str,
    name: &str,
    report: &str,
) {
    let mut payload =
        json!({"hook_event_name":name,"session_id":conversation,"cwd":fixture.dir.path()});
    if name == "UserPromptSubmit" {
        payload["prompt"] = json!("Fix CI");
    }
    if !report.is_empty() {
        payload["lastAssistantMessage"] = json!(report);
    }
    fixture
        .actor
        .handle_agent_hook_event(AgentHookEvent {
            terminal_session_id: "recipient".into(),
            workspace_id: "workspace".into(),
            tab_id: "tab-recipient".into(),
            agent_type: agent.into(),
            event_name: Some(name.into()),
            payload,
        })
        .await;
}

async fn grok_child_hook(fixture: &mut Fixture, conversation: &str, name: &str, report: &str) {
    let mut payload = json!({
        "hook_event_name":name,
        "session_id":conversation,
        "cwd":fixture.dir.path(),
        "subagentType":"general-purpose",
        "agent_type":"general-purpose"
    });
    if name == "UserPromptSubmit" {
        payload["prompt"] = json!("Child task");
    }
    if !report.is_empty() {
        payload["lastAssistantMessage"] = json!(report);
    }
    fixture
        .actor
        .handle_agent_hook_event(AgentHookEvent {
            terminal_session_id: "recipient".into(),
            workspace_id: "workspace".into(),
            tab_id: "tab-recipient".into(),
            agent_type: "grok".into(),
            event_name: Some(name.into()),
            payload,
        })
        .await;
}

async fn item(fixture: &Fixture) -> BotAssignment {
    let store = &fixture.actor.runtime_store;
    store.bot_assignment(WORKER).await.unwrap().unwrap()
}

async fn wakes(fixture: &Fixture) -> usize {
    let store = &fixture.actor.runtime_store;
    store.queued_bot_wakes().await.unwrap().len()
}

#[tokio::test]
async fn a_finished_turn_is_reported_once_and_new_work_continues_it() {
    for agent in ["claude", "codex", "copilot"] {
        let native = uuid::Uuid::new_v4().to_string();
        let mut fixture = working(agent).await;
        hook(&mut fixture, agent, &native, "UserPromptSubmit", "").await;
        assert_eq!(item(&fixture).await.state, State::Running, "{agent}");
        hook(&mut fixture, agent, &native, "SubagentStop", "Part").await;
        assert_eq!(item(&fixture).await.state, State::Running, "{agent}");
        hook(&mut fixture, agent, &native, "Stop", "All green").await;
        hook(&mut fixture, agent, &native, "Stop", "All green").await;
        let reported = item(&fixture).await;
        assert_eq!(reported.state, State::Reported, "{agent}");
        assert_eq!(reported.turn_sequence, 1, "{agent}");
        assert_eq!(reported.report.as_deref(), Some("All green"), "{agent}");
        assert_eq!(wakes(&fixture).await, 1, "{agent}");

        hook(&mut fixture, agent, &native, "UserPromptSubmit", "").await;
        assert_eq!(item(&fixture).await.state, State::Running, "{agent}");
        hook(&mut fixture, agent, &native, "Stop", "").await;
        assert_eq!(item(&fixture).await.turn_sequence, 2, "{agent}");
    }
}

#[tokio::test]
async fn grok_child_activity_does_not_steal_or_finish_the_parent_assignment() {
    let parent = uuid::Uuid::new_v4().to_string();
    let child = uuid::Uuid::new_v4().to_string();
    let mut fixture = working("grok").await;
    let store = fixture.actor.runtime_store.clone();
    store
        .set_metadata("settings.agents.agentStatusHooks", r#"{"grok":true}"#)
        .await
        .unwrap();

    hook(&mut fixture, "grok", &parent, "UserPromptSubmit", "").await;
    assert_eq!(item(&fixture).await.state, State::Running);
    grok_child_hook(&mut fixture, &child, "UserPromptSubmit", "").await;
    grok_child_hook(&mut fixture, &child, "PreToolUse", "").await;
    grok_child_hook(&mut fixture, &child, "PostToolUse", "").await;
    grok_child_hook(&mut fixture, &child, "SubagentStop", "Child part").await;
    grok_child_hook(&mut fixture, &child, "SessionEnd", "").await;
    assert_eq!(item(&fixture).await.state, State::Running);
    assert_eq!(wakes(&fixture).await, 0);

    hook(&mut fixture, "grok", &parent, "Stop", "All green").await;
    hook(&mut fixture, "grok", &parent, "Stop", "All green").await;
    let reported = item(&fixture).await;
    assert_eq!(reported.state, State::Reported);
    assert_eq!(reported.report.as_deref(), Some("All green"));
    assert_eq!(wakes(&fixture).await, 1);

    hook(&mut fixture, "grok", &parent, "UserPromptSubmit", "").await;
    assert_eq!(item(&fixture).await.state, State::Running);
}

#[tokio::test]
async fn grok_end_turn_reports_once_from_the_snake_case_reply_and_can_be_told_again() {
    let parent = uuid::Uuid::new_v4().to_string();
    let mut fixture = working("grok").await;
    let store = fixture.actor.runtime_store.clone();
    store
        .set_metadata("settings.agents.agentStatusHooks", r#"{"grok":true}"#)
        .await
        .unwrap();
    hook(&mut fixture, "grok", &parent, "UserPromptSubmit", "").await;
    fixture
        .actor
        .handle_agent_hook_event(AgentHookEvent {
            terminal_session_id: "recipient".into(),
            workspace_id: "workspace".into(),
            tab_id: "tab-recipient".into(),
            agent_type: "grok".into(),
            event_name: Some("Stop".into()),
            payload: json!({
                "hook_event_name": "Stop",
                "session_id": parent,
                "cwd": fixture.dir.path(),
                "reason": "end_turn",
                "last_assistant_message": "Committed"
            }),
        })
        .await;
    let reported = item(&fixture).await;
    assert_eq!(reported.state, State::Reported);
    assert_eq!(reported.report.as_deref(), Some("Committed"));
    assert_eq!(wakes(&fixture).await, 1);
    fixture
        .actor
        .handle_agent_hook_event(AgentHookEvent {
            terminal_session_id: "recipient".into(),
            workspace_id: "workspace".into(),
            tab_id: "tab-recipient".into(),
            agent_type: "grok".into(),
            event_name: Some("Stop".into()),
            payload: json!({
                "hook_event_name": "Stop",
                "session_id": parent,
                "reason": "channel_closed"
            }),
        })
        .await;
    assert_eq!(item(&fixture).await.state, State::Reported);
    assert_eq!(item(&fixture).await.turn_sequence, 1);
    assert_eq!(wakes(&fixture).await, 1);
    let workspace = fixture
        .actor
        .management_workspace_target("workspace")
        .await
        .unwrap();
    fixture
        .actor
        .capture_management_agent_input(workspace, "tab-recipient", "recipient")
        .expect("a finished Grok still takes another message");
}

#[tokio::test]
async fn a_lead_can_stop_a_worker_that_never_reports() {
    let id = uuid::Uuid::new_v4().to_string();
    let mut fixture = working_on(&id, "grok").await;
    let stopped = tool(
        &mut fixture,
        "alera.stop_assignment",
        json!({"assignmentId": id}),
    )
    .await
    .unwrap();
    assert_eq!(stopped["assignment"]["state"], "stopped");
    assert!(stopped["note"]
        .as_str()
        .unwrap()
        .contains("Nothing was accepted"));
    let again = tool(
        &mut fixture,
        "alera.stop_assignment",
        json!({"assignmentId": id}),
    )
    .await
    .unwrap_err();
    assert!(again.contains("not active"), "{again}");
    assert_eq!(wakes(&fixture).await, 0);
}

#[tokio::test]
async fn an_agent_that_is_idle_before_its_task_has_not_reported() {
    let mut fixture = working("copilot").await;
    hook(&mut fixture, "copilot", "native", "Stop", "").await;
    assert_eq!(item(&fixture).await.state, State::Running);
}

#[tokio::test]
async fn another_conversation_in_the_terminal_is_not_this_work() {
    let (first, second) = (uuid::Uuid::new_v4(), uuid::Uuid::new_v4());
    let mut fixture = working("claude").await;
    hook(
        &mut fixture,
        "claude",
        &first.to_string(),
        "SessionStart",
        "",
    )
    .await;
    hook(
        &mut fixture,
        "claude",
        &first.to_string(),
        "UserPromptSubmit",
        "",
    )
    .await;
    assert!(item(&fixture).await.conversation_id.is_some());
    let second = second.to_string();
    hook(&mut fixture, "claude", &second, "SessionStart", "").await;
    hook(&mut fixture, "claude", &second, "UserPromptSubmit", "").await;
    hook(&mut fixture, "claude", &second, "Stop", "Something else").await;
    let item = item(&fixture).await;
    assert_eq!((item.state, item.report), (State::Running, None));
}

#[tokio::test]
async fn a_worker_that_never_begins_needs_input() {
    let native = uuid::Uuid::new_v4().to_string();
    let mut fixture = working("claude").await;
    let start = Utc::now();
    let actor = &fixture.actor;
    actor.expect_bot_worker(WORKER, start).await.unwrap();
    let later = start + Duration::seconds(61);
    actor.handle_bot_worker_still_waiting(WORKER, later).await;
    assert_eq!(item(&fixture).await.state, State::NeedsInput);
    assert_eq!(wakes(&fixture).await, 1);
    // The user answers the question before the first turn.
    hook(&mut fixture, "claude", &native, "UserPromptSubmit", "").await;
    assert_eq!(item(&fixture).await.state, State::Running);

    let mut fixture = working("claude").await;
    let start = Utc::now();
    let actor = &fixture.actor;
    actor.expect_bot_worker(WORKER, start).await.unwrap();
    hook(&mut fixture, "claude", &native, "UserPromptSubmit", "").await;
    let later = start + Duration::seconds(61);
    let actor = &fixture.actor;
    actor.handle_bot_worker_still_waiting(WORKER, later).await;
    assert_eq!(item(&fixture).await.state, State::Running);
}

#[tokio::test]
async fn only_a_long_wait_needs_input() {
    let native = uuid::Uuid::new_v4().to_string();
    let mut fixture = working("claude").await;
    hook(&mut fixture, "claude", &native, "UserPromptSubmit", "").await;
    hook(&mut fixture, "claude", &native, "PermissionRequest", "").await;
    let since = item(&fixture).await.waiting_since.unwrap();
    let after = |seconds| since + Duration::seconds(seconds);
    let actor = &fixture.actor;
    actor
        .handle_bot_worker_still_waiting(WORKER, after(58))
        .await;
    assert_eq!(item(&fixture).await.state, State::Running);

    hook(&mut fixture, "claude", &native, "PostToolUse", "").await;
    assert_eq!(item(&fixture).await.waiting_since, None);
    let actor = &fixture.actor;
    actor
        .handle_bot_worker_still_waiting(WORKER, after(61))
        .await;
    assert_eq!(item(&fixture).await.state, State::Running);

    hook(&mut fixture, "claude", &native, "PermissionRequest", "").await;
    let since = item(&fixture).await.waiting_since.unwrap();
    let actor = &fixture.actor;
    actor
        .handle_bot_worker_still_waiting(WORKER, since + Duration::seconds(61))
        .await;
    assert_eq!(item(&fixture).await.state, State::NeedsInput);
    assert_eq!(wakes(&fixture).await, 1);
    hook(&mut fixture, "claude", &native, "PostToolUse", "").await;
    assert_eq!(item(&fixture).await.state, State::Running);
}

#[tokio::test]
async fn a_closed_terminal_loses_only_work_that_was_not_reported() {
    for reported in [false, true] {
        let native = uuid::Uuid::new_v4().to_string();
        let mut fixture = working("claude").await;
        hook(&mut fixture, "claude", &native, "UserPromptSubmit", "").await;
        if reported {
            hook(&mut fixture, "claude", &native, "Stop", "Done").await;
        }
        fixture
            .actor
            .handle_session_exit("recipient".into(), 1)
            .await;
        let state = item(&fixture).await.state;
        assert_eq!(
            state,
            if reported {
                State::Reported
            } else {
                State::Lost
            }
        );
        assert_eq!(wakes(&fixture).await, 1);
    }
}

#[tokio::test]
async fn a_report_that_mentions_quota_is_still_a_report() {
    let native = uuid::Uuid::new_v4().to_string();
    let mut fixture = working("claude").await;
    hook(&mut fixture, "claude", &native, "UserPromptSubmit", "").await;
    // Scrollback keeps the limit wording: a stale banner and a usage reminder.
    fixture
        .actor
        .sessions
        .get_mut("recipient")
        .unwrap()
        .append_output(
            b"\r\nYou've hit your weekly limit earlier; it has since reset.\r\nYou've used 91% of your weekly limit  resets 11am (Asia/Taipei)  Run /usage",
        );
    let report = "All checks pass.\n\nThe flake was a race in the fixture, not the change.\n\n> The log once showed \"hit your weekly limit\" before the reset.\n\n```text\nquota limit reached; retry later\n```";
    hook(&mut fixture, "claude", &native, "Stop", report).await;
    let reported = item(&fixture).await;
    assert_eq!(reported.state, State::Reported);
    assert_eq!(reported.report.as_deref(), Some(report));
    assert!(fixture
        .actor
        .runtime_store
        .bot_quota_pause(WORKER)
        .await
        .unwrap()
        .is_none());
}

#[tokio::test]
async fn a_short_quota_error_as_the_whole_report_still_pauses() {
    for report in [
        "You've hit your weekly limit  resets 11am",
        "You've hit your weekly limit.\nIt resets at 11am.",
    ] {
        let native = uuid::Uuid::new_v4().to_string();
        let mut fixture = working("claude").await;
        hook(&mut fixture, "claude", &native, "UserPromptSubmit", "").await;
        hook(&mut fixture, "claude", &native, "Stop", report).await;
        assert_eq!(item(&fixture).await.state, State::Stopped, "{report}");
        let pause = fixture
            .actor
            .runtime_store
            .bot_quota_pause(WORKER)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(pause.kind, BotQuotaPauseKind::QuotaExhausted, "{report}");
        assert!(pause.resets_at.is_some(), "{report}");
    }
}

#[tokio::test]
async fn a_short_report_about_limits_is_still_a_report() {
    for report in [
        "已修好 weekly limit 的顯示。",
        "Fixed the usage limit label.",
        "已補上 Individual quota reached 和 out of extra usage 的辨識。",
        "Added a test for what happens when you run out of quota.",
    ] {
        let native = uuid::Uuid::new_v4().to_string();
        let mut fixture = working("claude").await;
        hook(&mut fixture, "claude", &native, "UserPromptSubmit", "").await;
        hook(&mut fixture, "claude", &native, "Stop", report).await;
        let reported = item(&fixture).await;
        assert_eq!(reported.state, State::Reported, "{report}");
        assert_eq!(reported.report.as_deref(), Some(report));
    }
}

#[tokio::test]
async fn an_empty_report_pauses_when_the_screen_tells_of_the_quota() {
    let native = uuid::Uuid::new_v4().to_string();
    let mut fixture = working("codex").await;
    hook(&mut fixture, "codex", &native, "UserPromptSubmit", "").await;
    fixture
        .actor
        .sessions
        .get_mut("recipient")
        .unwrap()
        .append_output(b"\r\nYou've reached your quota limit. Resets 11am\r\n");
    hook(&mut fixture, "codex", &native, "Stop", "").await;
    assert_eq!(item(&fixture).await.state, State::Stopped);
    let pause = fixture
        .actor
        .runtime_store
        .bot_quota_pause(WORKER)
        .await
        .unwrap()
        .unwrap();
    assert!(!pause.menu_open);
    assert!(pause.resets_at.is_some_and(|at| at > Utc::now()));
}

#[tokio::test]
async fn a_failed_turn_still_checks_the_whole_report() {
    let native = uuid::Uuid::new_v4().to_string();
    let mut fixture = working("claude").await;
    hook(&mut fixture, "claude", &native, "UserPromptSubmit", "").await;
    let report = "The turn failed partway.\n\nEarlier output mentioned \"hit your weekly limit\" in a retry hint.";
    hook(&mut fixture, "claude", &native, "StopFailure", report).await;
    assert_eq!(item(&fixture).await.state, State::Stopped);
    let pause = fixture
        .actor
        .runtime_store
        .bot_quota_pause(WORKER)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(pause.kind, BotQuotaPauseKind::QuotaExhausted);
}

#[tokio::test]
async fn an_open_quota_menu_still_pauses_despite_a_long_report() {
    let native = uuid::Uuid::new_v4().to_string();
    let mut fixture = working("claude").await;
    hook(&mut fixture, "claude", &native, "UserPromptSubmit", "").await;
    fixture
        .actor
        .sessions
        .get_mut("recipient")
        .unwrap()
        .append_output(
            b"\x1b[2J\x1b[HYou've reached your quota limit. Resets in 2 minutes\r\n> Switch model\r\n  Exit\r\n",
        );
    let report = "Everything is done. Fixed three tests and updated the changelog.";
    hook(&mut fixture, "claude", &native, "Stop", report).await;
    assert_eq!(item(&fixture).await.state, State::Stopped);
    let pause = fixture
        .actor
        .runtime_store
        .bot_quota_pause(WORKER)
        .await
        .unwrap()
        .unwrap();
    assert!(pause.menu_open);
}

#[tokio::test]
async fn an_ended_agent_with_an_open_terminal_is_not_lost() {
    let native = uuid::Uuid::new_v4().to_string();
    let mut fixture = working("claude").await;
    hook(&mut fixture, "claude", &native, "UserPromptSubmit", "").await;
    hook(&mut fixture, "claude", &native, "SessionEnd", "").await;
    assert_eq!(item(&fixture).await.state, State::Running);
}

#[tokio::test]
async fn a_reply_that_came_before_the_end_of_the_turn_is_the_report() {
    let native = uuid::Uuid::new_v4().to_string();
    let mut fixture = working("pi").await;
    let store = fixture.actor.runtime_store.clone();
    store
        .set_metadata("settings.agents.agentStatusHooks", r#"{"pi":true}"#)
        .await
        .unwrap();
    for reply in ["Looking", "Fixed", ""] {
        hook(&mut fixture, "pi", &native, "agent_start", "").await;
        if !reply.is_empty() {
            let event = crate::agent_status::AgentHookEvent {
                terminal_session_id: "recipient".into(),
                workspace_id: "workspace".into(),
                tab_id: "tab-recipient".into(),
                agent_type: "pi".into(),
                event_name: Some("message_end".into()),
                payload: json!({"hook_event_name":"message_end","session_id":native,
                    "role":"assistant","text":reply}),
            };
            fixture.actor.handle_agent_hook_event(event).await;
        }
        hook(&mut fixture, "pi", &native, "agent_settled", "").await;
        let item = store.bot_assignment("assignment").await.unwrap().unwrap();
        // A reply of an earlier turn is never told again.
        let told = item.report.unwrap_or_default();
        assert_eq!(told, reply);
    }
}
