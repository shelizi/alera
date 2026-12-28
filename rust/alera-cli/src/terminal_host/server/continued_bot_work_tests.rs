//! Work that goes on after it was accepted, and work from before Alera kept the
//! conversation of a worker.
use super::bot_worker_dispatch_tests::Fixture;
use super::bot_worker_tracking_tests::{hook, working};
use super::resumed_bot_work_tests::{close, open_elsewhere, says};
use super::room_delivery_tests::{call, page};
use crate::terminal_host::session::Session;
use alera_core::runtime::{BotAssignment, BotAssignmentState as State, RuntimeClaudeQuotaProfile};
use chrono::Duration;
use serde_json::{json, Value};

fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// Newest first.
async fn all(fixture: &Fixture) -> Vec<BotAssignment> {
    let store = &fixture.actor.runtime_store;
    let mut found = store.latest_bot_assignments(None, 20).await.unwrap();
    found.sort_by_key(|item| std::cmp::Reverse(item.created_at));
    found
}

async fn wakes(fixture: &Fixture) -> usize {
    let store = &fixture.actor.runtime_store;
    store.queued_bot_wakes().await.unwrap().len()
}

async fn accept(fixture: &mut Fixture, id: &str) {
    let request = json!({"assignmentId":id,"evidence":"Looks good"});
    call(fixture, "acceptAssignment", request).await.unwrap();
}

async fn events(fixture: &mut Fixture) -> Vec<(Value, Value)> {
    let page = page(fixture).await;
    let messages = page["messages"].as_array().unwrap().iter();
    messages
        .map(|message| (message["event"].clone(), message["assignmentId"].clone()))
        .collect()
}

#[tokio::test]
async fn work_that_goes_on_after_it_was_accepted_is_told_once_and_accepted_again() {
    let native = id();
    let mut fixture = working("claude").await;
    hook(&mut fixture, "claude", &native, "UserPromptSubmit", "").await;
    hook(&mut fixture, "claude", &native, "Stop", "First").await;
    accept(&mut fixture, "assignment").await;
    let accepted = all(&fixture).await.remove(0);
    assert_eq!(wakes(&fixture).await, 0);
    // The same end told again is no progress.
    hook(&mut fixture, "claude", &native, "Stop", "First").await;
    assert_eq!(all(&fixture).await.len(), 1);

    hook(&mut fixture, "claude", &native, "UserPromptSubmit", "").await;
    assert_eq!(all(&fixture).await.len(), 1, "it has not finished anything");
    hook(&mut fixture, "claude", &native, "Stop", "Second").await;
    hook(&mut fixture, "claude", &native, "Stop", "Second").await;
    let found = all(&fixture).await;
    assert_eq!(found.len(), 2);
    let next = found[0].clone();
    assert_eq!(next.state, State::Reported);
    assert_eq!(next.report.as_deref(), Some("Second"));
    assert_eq!(
        (&next.bot_id, &next.title),
        (&accepted.bot_id, &accepted.title)
    );
    assert_eq!(found[1], accepted, "what was accepted stays as it is");
    assert_eq!(wakes(&fixture).await, 1);
    assert!(fixture.actor.can_reach(&next));
    assert_eq!(
        events(&mut fixture).await.last().unwrap(),
        &(json!("reported"), json!(next.id))
    );
    let board = call(&mut fixture, "roomBoard", json!({})).await.unwrap();
    let shown = board["assignments"].as_array().unwrap().iter();
    let shown = shown.clone().find(|item| item["id"] == next.id).unwrap();
    assert_eq!(shown["continues"], "assignment");

    accept(&mut fixture, &next.id).await;
    hook(&mut fixture, "claude", &native, "UserPromptSubmit", "").await;
    hook(&mut fixture, "claude", &native, "Stop", "Third").await;
    let found = all(&fixture).await;
    assert_eq!((found.len(), found[0].state), (3, State::Reported));
}

#[tokio::test]
async fn an_interrupted_turn_after_the_acceptance_is_no_progress() {
    let native = id();
    let mut fixture = working("claude").await;
    hook(&mut fixture, "claude", &native, "UserPromptSubmit", "").await;
    hook(&mut fixture, "claude", &native, "Stop", "First").await;
    accept(&mut fixture, "assignment").await;
    let other = id();
    // Another conversation in the same Terminal is other work.
    hook(&mut fixture, "claude", &other, "UserPromptSubmit", "").await;
    hook(&mut fixture, "claude", &other, "Stop", "Elsewhere").await;
    assert_eq!(all(&fixture).await.len(), 1);
}

#[tokio::test]
async fn accepted_work_goes_on_in_another_tab_and_after_the_host_was_started_again() {
    for agent in ["claude", "codex", "copilot"] {
        let native = id();
        let mut fixture = working(agent).await;
        says(
            &mut fixture,
            "recipient",
            agent,
            &native,
            "UserPromptSubmit",
        )
        .await;
        says(&mut fixture, "recipient", agent, &native, "Stop").await;
        accept(&mut fixture, "assignment").await;
        let before = all(&fixture).await.remove(0);
        fixture.actor.lose_bot_worker("recipient", "closed").await;
        close(&mut fixture);
        open_elsewhere(&mut fixture).await;
        if agent == "claude" {
            says(&mut fixture, "later", agent, &native, "SessionStart").await;
            let opened = all(&fixture).await;
            assert_eq!(opened.len(), 1, "opening it is no progress");
            assert_eq!(opened[0].state, State::Accepted);
            assert_eq!(opened[0].updated_at, before.updated_at);
        }
        says(&mut fixture, "later", agent, &native, "UserPromptSubmit").await;
        says(&mut fixture, "later", agent, &native, "Stop").await;
        let found = all(&fixture).await;
        assert_eq!(found.len(), 2, "{agent}");
        assert_eq!(found[0].state, State::Reported, "{agent}");
        assert_eq!(found[0].session_id.as_deref(), Some("later"), "{agent}");
        assert_eq!(wakes(&fixture).await, 1, "{agent}");
    }

    let native = id();
    let mut fixture = working("claude").await;
    hook(&mut fixture, "claude", &native, "UserPromptSubmit", "").await;
    hook(&mut fixture, "claude", &native, "Stop", "First").await;
    accept(&mut fixture, "assignment").await;
    close(&mut fixture);
    let mut session = Session::driver_test_stub("recipient", 80, 24);
    session.agent_identity.resumed = Some("claude");
    fixture.actor.sessions.insert("recipient".into(), session);
    fixture.actor.recover_bot_work().await;
    hook(&mut fixture, "claude", &native, "SessionStart", "").await;
    assert_eq!(all(&fixture).await.len(), 1);
    hook(&mut fixture, "claude", &native, "UserPromptSubmit", "").await;
    hook(&mut fixture, "claude", &native, "Stop", "Second").await;
    assert_eq!(all(&fixture).await.len(), 2);
}

/// Work as an earlier version left it, and a conversation that began with
/// `first` this long after it was given.
async fn legacy(first: &str, after: Duration, twice: bool) -> (Fixture, BotAssignment) {
    let native = id();
    let mut fixture = working("claude").await;
    let store = fixture.actor.runtime_store.clone();
    fixture.actor.lose_bot_worker("recipient", "closed").await;
    close(&mut fixture);
    let old = all(&fixture).await.remove(0);
    if twice {
        let columns = "botId,chatId,title,task,projectId,workspaceId,workspaceInstanceId,workspaceName,profileId,profileName,agentType,state,createdAt,updatedAt";
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "INSERT INTO botAssignments(id,{columns}) SELECT 'second',{columns} FROM botAssignments"
        )))
        .execute(store.pool())
        .await
        .unwrap();
    }
    let account = fixture.dir.path().join("account");
    let transcripts = account.join("projects/-project");
    std::fs::create_dir_all(&transcripts).unwrap();
    let mut settings = store.agent_quota_settings().await.unwrap();
    settings.claude_profiles.push(RuntimeClaudeQuotaProfile {
        alias: "test".into(),
        profile: account.to_string_lossy().into_owned(),
        show_in_usage: true,
        usage_display_name: None,
    });
    store.set_agent_quota_settings(settings).await.unwrap();
    let file = transcripts.join(format!("{native}.jsonl"));
    let cwd = fixture.dir.path().join("project");
    let line = |role: &str, text: &str| {
        json!({"type":role,"sessionId":native,"cwd":cwd,"timestamp":old.created_at + after,
            "message":{"role":role,"content":text}})
        .to_string()
    };
    let lines = [
        line("user", first),
        line("assistant", "Done"),
        line("user", "Fix CI"),
    ];
    std::fs::write(&file, lines.join("\n") + "\n").unwrap();
    open_elsewhere(&mut fixture).await;
    let tab = fixture.actor.sessions["later"].tab_id.clone();
    fixture
        .actor
        .handle_agent_hook_event(crate::agent_status::AgentHookEvent {
            terminal_session_id: "later".into(),
            workspace_id: "workspace".into(),
            tab_id: tab,
            agent_type: "claude".into(),
            event_name: Some("SessionStart".into()),
            payload: json!({"hook_event_name":"SessionStart","session_id":native,
                "source":"resume","transcript_path":file,"cwd":cwd}),
        })
        .await;
    let item = store.bot_assignment("assignment").await.unwrap().unwrap();
    (fixture, item)
}

#[tokio::test]
async fn older_work_is_found_by_its_task_only_when_that_is_certain() {
    let given = super::bot_worker_dispatch::worker_prompt("Fix CI");
    let soon = Duration::seconds(5);
    for first in ["Fix CI", given.as_str()] {
        let (_fixture, item) = legacy(first, soon, false).await;
        assert_eq!(item.state, State::Stopped, "{first}");
        assert_eq!(item.session_id.as_deref(), Some("later"), "{first}");
    }
    for (first, after, twice) in [
        ("Fix CI please", soon, false),
        ("Something else", soon, false),
        ("Fix CI", Duration::hours(3), false),
        ("Fix CI", Duration::seconds(-60), false),
        // Which of the two it was cannot be told.
        ("Fix CI", soon, true),
    ] {
        let (_fixture, item) = legacy(first, after, twice).await;
        assert_eq!(item.state, State::Lost, "{first} {after} {twice}");
    }
}
