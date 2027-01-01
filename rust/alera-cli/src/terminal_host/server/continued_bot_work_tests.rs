#![cfg(test)]
//! Work that goes on after it was accepted, and work from before Alera kept the
//! conversation of a worker.
use super::bot_work_requests_tests::tool;
use super::bot_worker_dispatch_tests::Fixture;
use super::bot_worker_tracking_tests::{hook, working, working_on};
use super::resumed_bot_work_tests::{close, open_elsewhere, says};
use super::room_closing_tests::{resumable_tab, NATIVE};
use super::room_delivery_tests::{call, page};
use crate::terminal_host::session::Session;
use alera_core::runtime::{
    BotAssignment, BotAssignmentState as State, RoomDelivery, RuntimeClaudeQuotaProfile,
};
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
    let begun = all(&fixture).await;
    assert_eq!((begun.len(), begun[0].state), (2, State::Running));
    assert_eq!(begun[1], accepted, "what was accepted stays as it is");
    assert_eq!(wakes(&fixture).await, 0, "nothing was finished yet");
    let told = events(&mut fixture).await.len();
    let state = call(&mut fixture, "rooms", json!({})).await.unwrap();
    let worker = &state["room"]["workers"][0];
    assert_eq!(
        (&worker["id"], &worker["state"]),
        (&json!(begun[0].id), &json!("running"))
    );
    assert_eq!(worker["activity"]["state"], "working");
    hook(&mut fixture, "claude", &native, "Stop", "Second").await;
    hook(&mut fixture, "claude", &native, "Stop", "Second").await;
    let found = all(&fixture).await;
    assert_eq!(found.len(), 2);
    let next = found[0].clone();
    assert_eq!(next.id, begun[0].id, "one turn is one card");
    assert_eq!(events(&mut fixture).await.len(), told + 1);
    assert_eq!((next.state, next.turn_sequence), (State::Reported, 1));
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

/// The user asks for something in the Terminal, or background work ends.
async fn asks(fixture: &mut Fixture, native: &str, prompt: &str) {
    let tab_id = fixture.actor.sessions["recipient"].tab_id.clone();
    let event = crate::agent_status::AgentHookEvent {
        terminal_session_id: "recipient".into(),
        workspace_id: "workspace".into(),
        tab_id,
        agent_type: "claude".into(),
        event_name: Some("UserPromptSubmit".into()),
        payload: json!({"hook_event_name":"UserPromptSubmit","session_id":native,"prompt":prompt}),
    };
    fixture.actor.handle_agent_hook_event(event).await;
}

/// What the line above the composer and the board of every app are made of.
async fn in_progress(fixture: &mut Fixture) -> Vec<Value> {
    let rooms = call(fixture, "rooms", json!({})).await.unwrap();
    let board = call(fixture, "roomBoard", json!({})).await.unwrap();
    [&rooms["room"]["workers"], &board["assignments"]]
        .map(|list| {
            let mut all = list.as_array().unwrap().iter();
            all.find(|item| item["state"] == "running")
                .cloned()
                .unwrap_or_default()
        })
        .to_vec()
}

#[tokio::test]
async fn new_work_from_the_lead_is_in_progress_at_once_under_its_own_name() {
    const ASKED: &str = "使用者原話：「拖曳外部檔案時直接開啟」\n\n彙總：做這個。";
    for sent_with in ["alera.propose_agent_message", "alera.message_worker"] {
        let native = id();
        let mut fixture = accepted(&native).await;
        fixture.actor.rooms.enabled = true;
        // The tools take only an ID as Alera makes them.
        hook(&mut fixture, "claude", &native, "UserPromptSubmit", "").await;
        hook(&mut fixture, "claude", &native, "Stop", "Second").await;
        let before = all(&fixture).await.remove(0).id;
        accept(&mut fixture, &before).await;
        assert_eq!(in_progress(&mut fixture).await, vec![Value::Null; 2]);
        let session = fixture.actor.sessions.get_mut("recipient").unwrap();
        let mut typed = session.capture_test_input();
        let arguments = match sent_with {
            "alera.message_worker" => json!({"assignmentId":before,"text":ASKED}),
            _ => json!({"workspaceId":"workspace","tabId":"tab-recipient",
                "handle":"recipient","text":ASKED}),
        };
        tool(&mut fixture, sent_with, arguments).await.unwrap();
        let text = String::from_utf8(typed().expect(sent_with).0).unwrap();
        assert!(
            text.contains("拖曳外部檔案時直接開啟"),
            "{sent_with}: {text}"
        );
        // Its Agent takes it, and has not said a word yet.
        asks(&mut fixture, &native, ASKED).await;
        for item in in_progress(&mut fixture).await {
            assert_eq!(item["title"], "拖曳外部檔案時直接開啟", "{sent_with}");
            assert_eq!(item["activity"]["state"], "working", "{sent_with}");
            assert_eq!(item["continues"], json!(before), "{sent_with}");
        }
        let store = fixture.actor.runtime_store.clone();
        let next = all(&fixture).await.remove(0).id;
        let asked = store.bot_requirements(&next).await.unwrap();
        assert_eq!(asked.len(), 1, "{sent_with}: it was asked for once");
        assert_eq!(store.bot_requirements(&before).await.unwrap().len(), 1);
        assert_eq!(store.newest_continuation("assignment").await.unwrap(), next);
        hook(&mut fixture, "claude", &native, "Stop", "Done").await;
        assert_eq!(all(&fixture).await.len(), 3, "{sent_with}");
        assert_eq!(in_progress(&mut fixture).await, vec![Value::Null; 2]);
    }
}

const NOTICE: &str = "<task-notification>\n<status>completed</status>\n</task-notification>";

async fn accepted(native: &str) -> Fixture {
    accepted_on("assignment", native).await
}

/// The tools of the lead only take a canonical ID for `work`.
async fn accepted_on(work: &str, native: &str) -> Fixture {
    let mut fixture = working_on(work, "claude").await;
    hook(&mut fixture, "claude", native, "UserPromptSubmit", "").await;
    hook(&mut fixture, "claude", native, "Stop", "First").await;
    accept(&mut fixture, work).await;
    fixture
}

#[tokio::test]
async fn a_remark_about_background_work_is_no_new_work() {
    let native = id();
    let mut fixture = accepted(&native).await;
    asks(&mut fixture, &native, NOTICE).await;
    hook(&mut fixture, "claude", &native, "PostToolUse", "").await;
    assert_eq!(all(&fixture).await.len(), 1);
    hook(
        &mut fixture,
        "claude",
        &native,
        "Stop",
        "The build has ended",
    )
    .await;
    let found = all(&fixture).await;
    assert_eq!((found.len(), found[0].state), (1, State::Accepted));
    assert_eq!(wakes(&fixture).await, 0);
    let shown = page(&mut fixture).await;
    let last = shown["messages"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()
        .clone();
    assert_eq!(
        (&last["text"], &last["event"]),
        (&json!("The build has ended"), &Value::Null)
    );

    // What the user asks for next is work again, also within such a turn.
    asks(&mut fixture, &native, NOTICE).await;
    asks(&mut fixture, &native, "Now add the docs").await;
    let found = all(&fixture).await;
    assert_eq!((found.len(), found[0].state), (2, State::Running));
    assert_eq!(found[0].task, "Now add the docs");
    hook(&mut fixture, "claude", &native, "Stop", "Docs added").await;
    let found = all(&fixture).await;
    assert_eq!((found.len(), found[0].state), (2, State::Reported));
    assert_eq!(wakes(&fixture).await, 1);
}

#[tokio::test]
async fn an_agent_that_works_on_for_long_after_background_work_is_told() {
    for shown_before in [true, false] {
        let native = id();
        let mut fixture = accepted(&native).await;
        asks(&mut fixture, &native, NOTICE).await;
        let long_ago = chrono::Utc::now() - Duration::minutes(5);
        fixture
            .actor
            .agent_presence
            .test_began("recipient", long_ago);
        if shown_before {
            hook(&mut fixture, "claude", &native, "PostToolUse", "").await;
            let found = all(&fixture).await;
            assert_eq!((found.len(), found[0].state), (2, State::Running));
        }
        hook(
            &mut fixture,
            "claude",
            &native,
            "Stop",
            "Fixed what it found",
        )
        .await;
        let found = all(&fixture).await;
        assert_eq!((found.len(), found[0].state), (2, State::Reported));
        assert_eq!(found[0].title, found[1].title);
        assert_eq!(wakes(&fixture).await, 1);
    }
}

#[tokio::test]
async fn a_turn_whose_beginning_was_not_seen_is_told_at_its_end() {
    let native = id();
    let mut fixture = accepted(&native).await;
    hook(&mut fixture, "claude", &native, "UserPromptSubmit", "").await;
    let store = fixture.actor.runtime_store.clone();
    sqlx::query("DELETE FROM botAssignments WHERE id<>'assignment'")
        .execute(store.pool())
        .await
        .unwrap();
    hook(&mut fixture, "claude", &native, "Stop", "Second").await;
    let found = all(&fixture).await;
    assert_eq!((found.len(), found[0].state), (2, State::Reported));
    assert_eq!(wakes(&fixture).await, 1);
}

#[tokio::test]
async fn a_subagent_that_speaks_later_begins_no_new_work() {
    let native = id();
    let mut fixture = accepted(&native).await;
    let tab_id = fixture.actor.sessions["recipient"].tab_id.clone();
    let event = crate::agent_status::AgentHookEvent {
        terminal_session_id: "recipient".into(),
        workspace_id: "workspace".into(),
        tab_id,
        agent_type: "claude".into(),
        event_name: Some("PostToolUse".into()),
        payload: json!({"hook_event_name":"PostToolUse","session_id":native,"agent_id":"sub"}),
    };
    fixture.actor.handle_agent_hook_event(event).await;
    assert_eq!(all(&fixture).await.len(), 1);
}

/// The Agent went on under a new conversation ID, and a subagent handed back
/// while it worked on the message.
#[tokio::test]
async fn a_message_answered_under_a_new_conversation_id_is_told() {
    const ASKED: &str = "Now the docs";
    const HAND_BACK: &str = "<agent-message from=\"helper\">[Subagent hand-back]</agent-message>";
    let native = id();
    let mut fixture = accepted_on(WORK, &native).await;
    fixture.actor.rooms.enabled = true;
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    let _typed = session.capture_test_input();
    let before = all(&fixture).await.remove(0).id;
    let request = json!({"assignmentId":before,"text":ASKED});
    tool(&mut fixture, "alera.message_worker", request)
        .await
        .unwrap();
    let wakes_before = wakes(&fixture).await;
    let forked = id();
    asks(&mut fixture, &forked, ASKED).await;
    asks(&mut fixture, &forked, HAND_BACK).await;
    hook(&mut fixture, "claude", &forked, "Stop", "Docs done").await;
    let found = all(&fixture).await;
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].state, State::Reported);
    assert_eq!(found[0].conversation_id, found[1].conversation_id.clone());
    assert_eq!(wakes(&fixture).await, wakes_before + 1);
}

#[tokio::test]
async fn a_message_no_turn_was_recorded_for_is_told_after_a_while() {
    let native = id();
    let mut fixture = accepted_on(WORK, &native).await;
    fixture.actor.rooms.enabled = true;
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    let _typed = session.capture_test_input();
    let before = all(&fixture).await.remove(0).id;
    let request = json!({"assignmentId":before,"text":"Now the docs"});
    tool(&mut fixture, "alera.message_worker", request)
        .await
        .unwrap();
    let store = fixture.actor.runtime_store.clone();
    let sent = store.open_room_messages().await.unwrap().remove(0).id;
    let (from, to) = (RoomDelivery::Sending, RoomDelivery::Delivered);
    assert!(store
        .move_room_message(&sent, from, to, None)
        .await
        .unwrap());
    let tab_id = fixture.actor.sessions["recipient"].tab_id.clone();
    let finished = chrono::Utc::now() + Duration::seconds(1);
    let turn = alera_core::runtime::FinishedAgentTurn {
        tab_id,
        session_id: "recipient".into(),
        agent_type: "claude".into(),
        finished_at: finished.timestamp_micros(),
        interrupted: false,
        preview: "Docs done".into(),
    };
    store.record_finished_agent_turn(&turn).await.unwrap();
    fixture.actor.agent_presence.remove("recipient");
    let early = fixture.actor.report_missed_followups(finished).await;
    assert!(early.is_some());
    assert_eq!(all(&fixture).await.len(), 1);
    let later = finished + Duration::minutes(3);
    fixture.actor.report_missed_followups(later).await;
    fixture.actor.report_missed_followups(later).await;
    let found = all(&fixture).await;
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].state, State::Reported);
    assert!(found[0].report.as_deref().unwrap().contains("Docs done"));
    assert!(store
        .delivered_assignment_messages(&found[0].id)
        .await
        .unwrap()
        .is_empty());
}

#[tokio::test]
async fn another_conversation_in_the_same_terminal_is_no_progress() {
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
        let begun = all(&fixture).await;
        // Codex names its conversation only once it has written it down.
        let known = if agent == "codex" {
            (1, State::Accepted)
        } else {
            (2, State::Running)
        };
        assert_eq!((begun.len(), begun[0].state), known, "{agent}");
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

/// Bots name work only by a UUID.
const WORK: &str = "7d1f3f0e-4c0b-4a55-9a4e-2f6f3f0c9b11";

/// Accepted work whose tab can go on in its conversation, and no Terminal.
async fn accepted_and_ended() -> Fixture {
    let mut fixture = working_on(WORK, "claude").await;
    let store = fixture.actor.runtime_store.clone();
    let mut tab = resumable_tab("claude");
    tab.payload["spawnOnCreate"] = json!(true);
    store.upsert_workspace_tab(tab).await.unwrap();
    hook(&mut fixture, "claude", NATIVE, "UserPromptSubmit", "").await;
    hook(&mut fixture, "claude", NATIVE, "Stop", "First").await;
    accept(&mut fixture, WORK).await;
    fixture.actor.lose_bot_worker("recipient", "closed").await;
    close(&mut fixture);
    fixture
}

/// Opens a real Terminal, but only looks at what would be typed into it.
#[cfg(feature = "isolated-host-conformance")]
#[tokio::test]
async fn accepted_work_goes_on_after_its_tab_was_closed_or_alera_was_started_again() {
    use crate::terminal_host::server::ServerCommand;
    let _environment = crate::test_environment::set(&[("ALERA_TEST_ISOLATED_HOST", "1")]);
    for closed in [false, true] {
        let mut fixture = accepted_and_ended().await;
        let store = fixture.actor.runtime_store.clone();
        let before = all(&fixture).await.remove(0);
        if closed {
            store.remove_workspace_tab("tab-recipient").await.unwrap();
        }
        let (inbox, mut commands) = tokio::sync::mpsc::unbounded_channel();
        fixture.actor.inbox = inbox;
        let request = json!({"assignmentId":WORK,"text":"Build the image too"});
        let sent = tool(&mut fixture, "alera.message_worker", request)
            .await
            .unwrap();
        assert_eq!(sent["kind"], "messageQueued", "{sent}");
        assert!(sent["note"].as_str().unwrap().contains("stays accepted"));
        let typed = loop {
            match commands.recv().await.unwrap() {
                ServerCommand::TerminalStartupInput { command, .. } => break command,
                _ => continue,
            }
        };
        assert!(
            typed.contains("--resume") && typed.contains(NATIVE),
            "{typed}"
        );
        assert!(!typed.contains("Fix CI"));
        assert!(store
            .find_workspace_tab("tab-recipient")
            .await
            .unwrap()
            .is_some());

        let live = fixture.actor.sessions.get_mut("recipient").unwrap();
        let mut written = live.capture_test_input();
        says(&mut fixture, "recipient", "claude", NATIVE, "SessionStart").await;
        tokio::time::sleep(std::time::Duration::from_millis(1600)).await;
        let message = store.open_room_messages().await.unwrap().remove(0);
        fixture
            .actor
            .tell_room_worker(&message, WORK)
            .await
            .unwrap();
        let (text, _) = written().unwrap();
        assert!(String::from_utf8(text)
            .unwrap()
            .contains("Build the image too"));
        let still = all(&fixture).await;
        assert_eq!(still.len(), 1, "nothing began yet");
        assert_eq!(still[0].state, State::Accepted);

        says(
            &mut fixture,
            "recipient",
            "claude",
            NATIVE,
            "UserPromptSubmit",
        )
        .await;
        says(&mut fixture, "recipient", "claude", NATIVE, "Stop").await;
        let found = all(&fixture).await;
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].state, State::Reported);
        let next = store.newest_continuation(WORK).await.unwrap();
        assert_eq!(next, found[0].id);
        let after = &found[1];
        assert_eq!(
            (
                after.state,
                after.updated_at,
                after.ended_at,
                &after.accepted_evidence
            ),
            (
                before.state,
                before.updated_at,
                before.ended_at,
                &before.accepted_evidence
            )
        );
        for (_, mut session) in fixture.actor.sessions.drain() {
            session.terminate(true, &fixture.actor.history, 1024).await;
        }
    }
}

#[tokio::test]
async fn a_worker_that_cannot_go_on_is_refused_with_the_reason_and_the_next_step() {
    let mut fixture = accepted_and_ended().await;
    let store = fixture.actor.runtime_store.clone();
    let request = || json!({"assignmentId":WORK,"text":"Go on"});
    let mut tab = store
        .find_workspace_tab("tab-recipient")
        .await
        .unwrap()
        .unwrap();
    crate::terminal_host::server::agent_title_state::AgentTitleState::new(false).write(&mut tab);
    store.upsert_workspace_tab(tab).await.unwrap();
    for closed in [false, true] {
        if closed {
            store.remove_workspace_tab("tab-recipient").await.unwrap();
        }
        let refused = tool(&mut fixture, "alera.message_worker", request())
            .await
            .unwrap_err();
        assert!(refused.contains("cannot be opened again"), "{refused}");
        assert!(
            refused.contains("alera.propose_resume_session"),
            "{refused}"
        );
    }
    sqlx::query("UPDATE workspaces SET archivedAt=updatedAt WHERE id='workspace'")
        .execute(store.pool())
        .await
        .unwrap();
    let refused = tool(&mut fixture, "alera.message_worker", request())
        .await
        .unwrap_err();
    assert!(
        refused.contains("archived") && refused.contains("restore"),
        "{refused}"
    );
    assert!(fixture.actor.sessions.is_empty());
    assert_eq!(all(&fixture).await.len(), 1);
    assert!(store.open_room_messages().await.unwrap().is_empty());
}

#[cfg(feature = "isolated-host-conformance")]
#[tokio::test]
async fn the_user_opens_an_accepted_agent_again_and_it_stays_accepted() {
    let _environment = crate::test_environment::set(&[("ALERA_TEST_ISOLATED_HOST", "1")]);
    let mut fixture = accepted_and_ended().await;
    let store = fixture.actor.runtime_store.clone();
    let before = all(&fixture).await.remove(0);
    store.remove_workspace_tab("tab-recipient").await.unwrap();
    let request = json!({"assignmentId":WORK});
    let opened = call(&mut fixture, "reopenRoomWorker", request)
        .await
        .unwrap();
    assert_eq!(opened["assignment"]["state"], "accepted");
    says(
        &mut fixture,
        "recipient",
        "claude",
        NATIVE,
        "UserPromptSubmit",
    )
    .await;
    let found = all(&fixture).await;
    assert_eq!((found.len(), found[0].state), (2, State::Running));
    assert_eq!(
        (found[1].state, found[1].updated_at),
        (State::Accepted, before.updated_at)
    );
    for (_, mut session) in fixture.actor.sessions.drain() {
        session.terminate(true, &fixture.actor.history, 1024).await;
    }
}

#[tokio::test]
async fn accepted_devin_work_shows_in_progress_immediately_on_terminal_resume() {
    let native = id();
    let mut fixture = working("devin").await;
    fixture
        .actor
        .runtime_store
        .set_metadata(
            "settings.agents.agentStatusHooks",
            r#"{"claude":true,"codex":true,"copilot":true,"devin":true}"#,
        )
        .await
        .unwrap();
    hook(&mut fixture, "devin", &native, "UserPromptSubmit", "").await;
    hook(&mut fixture, "devin", &native, "Stop", "First").await;
    accept(&mut fixture, "assignment").await;
    assert_eq!(in_progress(&mut fixture).await, vec![Value::Null; 2]);

    // Simulate a working state where the next hook has no idle-to-working edge
    // and carries no prompt field (for example after SessionStart or Waiting).
    let tab_id = fixture.actor.sessions["recipient"].tab_id.clone();
    fixture
        .actor
        .handle_agent_hook_event(crate::agent_status::AgentHookEvent {
            terminal_session_id: "recipient".into(),
            workspace_id: "workspace".into(),
            tab_id: tab_id.clone(),
            agent_type: "devin".into(),
            event_name: Some("PermissionRequest".into()),
            payload: json!({"hook_event_name":"PermissionRequest","session_id":native}),
        })
        .await;
    fixture
        .actor
        .handle_agent_hook_event(crate::agent_status::AgentHookEvent {
            terminal_session_id: "recipient".into(),
            workspace_id: "workspace".into(),
            tab_id,
            agent_type: "devin".into(),
            event_name: Some("PreToolUse".into()),
            payload: json!({"hook_event_name":"PreToolUse","session_id":native}),
        })
        .await;

    let begun = all(&fixture).await;
    assert_eq!((begun.len(), begun[0].state), (2, State::Running));
    assert_eq!(begun[1].state, State::Accepted);
    for item in in_progress(&mut fixture).await {
        assert_eq!(item["id"], begun[0].id);
        assert_eq!(item["activity"]["state"], "working");
        assert_eq!(item["continues"], "assignment");
    }

    // Ending the turn updates the same continuation instead of making a third item.
    hook(&mut fixture, "devin", &native, "Stop", "Second").await;
    let ended = all(&fixture).await;
    assert_eq!(
        (ended.len(), ended[0].id.as_str(), ended[0].state),
        (2, begun[0].id.as_str(), State::Reported)
    );
    assert_eq!(wakes(&fixture).await, 1);
}
