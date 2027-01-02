use super::super::bot_wake_queue_tests::{sent, tick, waking};
use super::super::idle_dispatch_reminder::{
    idle_dispatch_text, idle_reminder_due, settled_terminals, signals_are_idle, undispatched_todos,
    IdleSignals, NamedAgent, EVERY,
};
use crate::terminal_host::orchestration::agent_presence::AgentPresenceState;
use crate::terminal_host::session::Session;
use alera_core::runtime::{
    BotAssignment, BotAssignmentEvent, BotAssignmentState, BotReminderKind, LeadTodo,
    LeadTodoPatch, LeadTodoStatus, NewBotAssignment, WorkChain,
};
use chrono::{DateTime, Duration, Utc};
use std::collections::HashMap;

fn at(minutes: i64) -> DateTime<Utc> {
    DateTime::UNIX_EPOCH + Duration::minutes(minutes)
}

fn chain() -> WorkChain {
    WorkChain {
        origin_bot_id: None,
        root_id: None,
        parent_id: None,
        depth: 0,
        origin_host_id: None,
        host_id: None,
    }
}

fn work(
    id: &str,
    state: BotAssignmentState,
    session: Option<&str>,
    instance: Option<u64>,
    updated: DateTime<Utc>,
) -> BotAssignment {
    BotAssignment {
        id: id.to_owned(),
        bot_id: "bot".into(),
        chat_id: "chat".into(),
        title: "Task".into(),
        task: "Do the work".into(),
        project_id: "project".into(),
        workspace_id: "workspace".into(),
        workspace_instance_id: "instance".into(),
        workspace_name: "Main".into(),
        profile_id: "worker".into(),
        profile_name: "Worker".into(),
        agent_type: "codex".into(),
        tab_id: Some("tab".into()),
        session_id: session.map(str::to_owned),
        session_instance: instance,
        conversation_id: None,
        state,
        waiting_since: None,
        turn_sequence: 1,
        report: None,
        report_truncated: false,
        reported_at: Some(updated),
        accepted_by: None,
        accepted_evidence: None,
        last_error: None,
        created_at: updated,
        updated_at: updated,
        ended_at: None,
        background: Vec::new(),
        background_until: None,
        untold: false,
        worker_bot_id: None,
        chain: chain(),
    }
}

fn todo(
    id: &str,
    status: LeadTodoStatus,
    assignment: Option<&str>,
    wait: Option<&str>,
) -> LeadTodo {
    let now = at(0);
    LeadTodo {
        id: id.to_owned(),
        bot_id: "bot".into(),
        sort_order: 0,
        title: format!("Todo {id}"),
        content: format!("Todo {id}"),
        status,
        assignment_id: assignment.map(str::to_owned),
        wait_for_assignment_id: wait.map(str::to_owned),
        keep_open_on_acceptance: false,
        version: 1,
        reminded_key: None,
        last_reminded_at: None,
        stale_reminded_at: None,
        created_at: now,
        updated_at: now,
    }
}

fn idle_signals() -> IdleSignals {
    IdleSignals {
        running: true,
        same_instance: true,
        presence_done: true,
        interrupted: false,
        asks_user: false,
        quota_menu: false,
        quota_pause: false,
    }
}

#[test]
fn only_pending_todos_that_can_start_are_listed() {
    let running = work(
        "run",
        BotAssignmentState::Running,
        Some("s"),
        Some(1),
        at(1),
    );
    let reported = work(
        "done",
        BotAssignmentState::Reported,
        Some("s"),
        Some(1),
        at(2),
    );
    let mut assignments = HashMap::new();
    assignments.insert(running.id.clone(), running);
    assignments.insert(reported.id.clone(), reported);
    let todos = [
        todo("wait", LeadTodoStatus::Pending, None, Some("run")),
        todo("handed", LeadTodoStatus::Pending, Some("run"), None),
        todo("open", LeadTodoStatus::Pending, None, None),
        todo("started", LeadTodoStatus::InProgress, Some("done"), None),
        todo("finished", LeadTodoStatus::Completed, None, None),
        todo("unblocked", LeadTodoStatus::Pending, None, Some("done")),
    ];
    let ids: Vec<_> = undispatched_todos(&todos, &assignments)
        .into_iter()
        .map(|item| item.id.as_str())
        .collect();
    assert_eq!(ids, ["open", "unblocked"]);
}

#[test]
fn a_later_run_hides_an_older_accepted_row_on_the_same_terminal() {
    let older = work(
        "old",
        BotAssignmentState::Accepted,
        Some("s"),
        Some(1),
        at(1),
    );
    let newer = work(
        "new",
        BotAssignmentState::Running,
        Some("s"),
        Some(1),
        at(3),
    );
    let other = work(
        "other",
        BotAssignmentState::Reported,
        Some("s"),
        Some(2),
        at(2),
    );
    let closed = work(
        "closed",
        BotAssignmentState::Accepted,
        Some("gone"),
        Some(1),
        at(4),
    );
    let stopped = work(
        "stopped",
        BotAssignmentState::Stopped,
        Some("gone"),
        Some(1),
        at(5),
    );
    let no_session = work("none", BotAssignmentState::Reported, None, None, at(6));
    let rows = [newer, older, stopped, closed, other, no_session];
    let ids: Vec<_> = settled_terminals(&rows)
        .into_iter()
        .map(|item| item.id.as_str())
        .collect();
    assert_eq!(ids, ["other"]);
}

#[test]
fn unknown_confirmation_quota_and_a_closed_terminal_are_not_idle() {
    assert!(signals_are_idle(idle_signals()));
    let mut unknown = idle_signals();
    unknown.presence_done = false;
    assert!(!signals_are_idle(unknown));
    let mut asking = idle_signals();
    asking.asks_user = true;
    asking.presence_done = false;
    assert!(!signals_are_idle(asking));
    let mut paused = idle_signals();
    paused.quota_pause = true;
    assert!(!signals_are_idle(paused));
    let mut menu = idle_signals();
    menu.quota_menu = true;
    assert!(!signals_are_idle(menu));
    let mut interrupted = idle_signals();
    interrupted.interrupted = true;
    assert!(!signals_are_idle(interrupted));
    let mut closed = idle_signals();
    closed.running = false;
    assert!(!signals_are_idle(closed));
    let mut replaced = idle_signals();
    replaced.same_instance = false;
    assert!(!signals_are_idle(replaced));
}

#[test]
fn the_note_keeps_todo_details_and_does_not_dispatch() {
    let mut long = todo("long", LeadTodoStatus::Pending, None, None);
    long.title = "Ship".into();
    long.content = "x".repeat(90);
    let rest = ["b", "c", "d", "e", "f"].map(|id| todo(id, LeadTodoStatus::Pending, None, None));
    let todos = [&long, &rest[0], &rest[1], &rest[2], &rest[3], &rest[4]];
    let agents = vec![NamedAgent {
        name: "Worker".into(),
        agent_type: "codex".into(),
        project: "Fixture".into(),
        workspace: "Main".into(),
    }];
    let (title, body) = idle_dispatch_text(&todos, &agents);
    assert_eq!(title, "Open todos, idle agents");
    assert!(body.contains("- Ship\n"), "{body}");
    assert!(body.contains(&"x".repeat(90)), "{body}");
    assert!(body.contains("And 1 more. alera.list_todos"), "{body}");
    assert!(
        body.contains("- Worker (codex) in Fixture / Main"),
        "{body}"
    );
    assert!(body.contains("alera.message_worker"), "{body}");
    assert!(body.contains("alera.upsert_todo"), "{body}");
    assert!(body.contains("does not start the work"), "{body}");
    assert!(body.contains("waitForAssignmentId on a todo"), "{body}");
    assert!(body.contains("waits for the user to inProgress"), "{body}");
    assert!(!body.contains("alera.propose_worker"), "{body}");
}

#[test]
fn the_first_reminder_is_immediate_and_the_next_waits_ten_minutes() {
    let now = at(100);
    assert!(idle_reminder_due(None, now));
    assert!(!idle_reminder_due(
        Some(now - EVERY + Duration::seconds(1)),
        now
    ));
    assert!(idle_reminder_due(Some(now - EVERY), now));
    assert_eq!(EVERY, Duration::minutes(10));
}

async fn lead_with_agent(
    state: AgentPresenceState,
) -> (
    super::super::bot_worker_dispatch_tests::Fixture,
    DateTime<Utc>,
) {
    let mut fixture = waking().await;
    let start = Utc::now();
    let store = fixture.actor.runtime_store.clone();
    store.set_room_lead(Some(&fixture.bot)).await.unwrap();
    store
        .set_room_chat(&fixture.bot, &fixture.chat)
        .await
        .unwrap();
    store
        .upsert_lead_todo(
            &fixture.bot,
            LeadTodoPatch {
                content: Some("Ship the note".into()),
                ..Default::default()
            },
            start,
        )
        .await
        .unwrap();
    let session_id = "idle-1";
    let session = Session::driver_test_stub(session_id, 80, 24);
    let instance = session.instance_id();
    fixture
        .actor
        .sessions
        .insert(session_id.to_owned(), session);
    fixture
        .actor
        .agent_presence
        .update(session_id, "codex".into(), state);
    let id = "idle-work";
    store
        .create_bot_assignment(
            NewBotAssignment {
                id: id.into(),
                bot_id: fixture.bot.clone(),
                chat_id: fixture.chat.clone(),
                title: Some("Task".into()),
                task: "Fix CI".into(),
                project_id: "project".into(),
                workspace_id: "workspace".into(),
                workspace_instance_id: "instance".into(),
                workspace_name: "Main".into(),
                profile_id: "worker".into(),
                profile_name: "Worker".into(),
                agent_type: "codex".into(),
            },
            start,
        )
        .await
        .unwrap();
    for event in [
        BotAssignmentEvent::Started {
            tab_id: "tab".into(),
            session_id: session_id.into(),
            session_instance: instance,
        },
        BotAssignmentEvent::Reported {
            report: Some("Done.".into()),
        },
    ] {
        store
            .advance_bot_assignment(id, event, start)
            .await
            .unwrap();
    }
    (fixture, start)
}

#[tokio::test]
async fn a_free_lead_is_reminded_once_and_again_after_ten_minutes() {
    let (mut fixture, start) = lead_with_agent(AgentPresenceState::Done).await;
    tick(&mut fixture, start).await;
    tick(&mut fixture, start).await;
    let queued = fixture
        .actor
        .runtime_store
        .queued_bot_reminders()
        .await
        .unwrap();
    assert_eq!(queued.len(), 1);
    assert_eq!(queued[0].kind, BotReminderKind::IdleDispatch);

    // The chat has to be free for a moment before the report and reminder go.
    tick(&mut fixture, start + Duration::seconds(14)).await;
    assert!(sent(&fixture).is_empty());
    tick(&mut fixture, start + Duration::minutes(5)).await;
    tick(
        &mut fixture,
        start + Duration::minutes(5) + Duration::seconds(3),
    )
    .await;
    let messages = sent(&fixture);
    assert_eq!(messages.len(), 1, "{messages:?}");
    let text = messages[0]["text"].as_str().unwrap();
    assert!(text.contains("Ship the note"), "{text}");
    assert!(text.contains("Worker (codex) in Fixture / Main"), "{text}");
    assert!(text.contains("does not start the work"), "{text}");
    assert!(fixture
        .actor
        .runtime_store
        .queued_bot_reminders()
        .await
        .unwrap()
        .is_empty());
    // The reminder began a turn, and a busy lead is not reminded.
    fixture
        .actor
        .management_agent
        .test_end_turn(&fixture.generation);

    tick(&mut fixture, start + EVERY - Duration::seconds(1)).await;
    assert!(fixture
        .actor
        .runtime_store
        .queued_bot_reminders()
        .await
        .unwrap()
        .is_empty());
    tick(&mut fixture, start + EVERY).await;
    let again = fixture
        .actor
        .runtime_store
        .queued_bot_reminders()
        .await
        .unwrap();
    assert_eq!(again.len(), 1);
    assert_eq!(again[0].kind, BotReminderKind::IdleDispatch);
    assert_ne!(again[0].dedupe_key, queued[0].dedupe_key);
}

#[tokio::test]
async fn a_working_agent_does_not_remind_the_lead() {
    let (mut fixture, start) = lead_with_agent(AgentPresenceState::Working).await;
    tick(&mut fixture, start).await;
    tick(&mut fixture, start + Duration::seconds(14)).await;
    assert!(fixture
        .actor
        .runtime_store
        .queued_bot_reminders()
        .await
        .unwrap()
        .is_empty());
    let text = sent(&fixture)
        .into_iter()
        .filter_map(|message| message["text"].as_str().map(str::to_owned))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(!text.contains("have not been dispatched"), "{text}");
}
