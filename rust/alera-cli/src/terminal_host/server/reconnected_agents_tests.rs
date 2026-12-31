use super::super::bot_worker_dispatch_tests::Fixture;
use super::super::bot_worker_tracking_tests::{hook, working};
use super::super::room_delivery_tests::{page, post, state};
use super::*;
use alera_core::runtime::RoomDelivery;

const NATIVE: &str = "9b5c2c1e-6f0b-4f1d-8f0a-3d0f6a0e7c11";
const WORKER: &str = "assignment";

/// What a new Host knows of the Terminal it took over.
fn take_over(fixture: &mut Fixture, detected: Option<&'static str>) {
    fixture.actor.agent_presence.remove("recipient");
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    session.agent_identity.unheard = true;
    session.agent_identity.examined = false;
    session.agent_identity.detected = detected;
}

async fn look(fixture: &mut Fixture) -> Vec<Reconnected> {
    let (inbox, mut commands) = tokio::sync::mpsc::unbounded_channel();
    let before = std::mem::replace(&mut fixture.actor.inbox, inbox);
    fixture.actor.look_at_reconnected_agents().await;
    fixture.actor.inbox = before;
    match commands.recv().await {
        Some(ServerCommand::ReconnectedAgents(idle)) => idle,
        _ => Vec::new(),
    }
}

async fn finished(agent: &str, event: &str, words: &str) -> Fixture {
    let mut fixture = working(agent).await;
    hook(&mut fixture, agent, NATIVE, "UserPromptSubmit", "").await;
    hook(&mut fixture, agent, NATIVE, event, words).await;
    fixture
}

async fn can_be_told(fixture: &Fixture) -> Result<(), String> {
    let actor = &fixture.actor;
    let workspace = actor
        .management_workspace_target("workspace")
        .await
        .unwrap();
    let target = actor.capture_management_agent_input(workspace, "tab-recipient", "recipient");
    target.map(|_| ()).map_err(|error| error.to_string())
}

#[tokio::test]
async fn an_idle_agent_takes_a_message_after_the_host_was_replaced() {
    let mut fixture = finished("claude", "Stop", "All fixed").await;
    fixture.actor.rooms.enabled = true;
    let store = fixture.actor.runtime_store.clone();
    let turns = store.agent_activity().await.unwrap();
    let was = fixture
        .actor
        .agent_presence
        .get("recipient")
        .unwrap()
        .clone();
    take_over(&mut fixture, Some("claude"));
    assert!(can_be_told(&fixture).await.is_err());

    let to = json!({"target":{"kind":"assignment","id":WORKER}});
    let message = post(&mut fixture, "Go on", to).await.unwrap();
    fixture.actor.handle_room_tick(Utc::now()).await;
    let shown = page(&mut fixture).await;
    let shown = shown["messages"].as_array().unwrap().last().unwrap();
    assert_eq!(shown["delivery"], "queued");
    let why = shown["problem"].as_str().unwrap_or_default();
    assert!(why.contains("no Agent has reported"), "{shown}");

    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    let mut typed = session.capture_test_input();
    let idle = look(&mut fixture).await;
    fixture.actor.restore_reconnected_agents(idle).await;
    let seen = fixture
        .actor
        .agent_presence
        .get("recipient")
        .unwrap()
        .clone();
    assert_eq!(seen.state, AgentPresenceState::Done);
    assert_eq!(seen.conversation_id, was.conversation_id);
    assert_eq!(
        seen.state_started_at.timestamp_micros(),
        was.state_started_at.timestamp_micros()
    );
    assert_eq!(seen.last_assistant_message.as_deref(), Some("All fixed"));
    can_be_told(&fixture).await.unwrap();
    // No turn ended, so nobody hears of one.
    assert_eq!(store.agent_activity().await.unwrap(), turns);
    fixture.actor.handle_room_tick(Utc::now()).await;
    let (text, _) = typed().unwrap();
    assert!(String::from_utf8(text).unwrap().contains("Go on"));
    assert_eq!(state(&fixture, &message).await, Some(RoomDelivery::Sending));
}

#[tokio::test]
async fn nothing_is_typed_where_no_idle_agent_is_proven() {
    // Nobody but the shell is there, or another Agent.
    for detected in [None, Some("codex")] {
        let mut fixture = finished("claude", "Stop", "Done").await;
        take_over(&mut fixture, detected);
        assert!(look(&mut fixture).await.is_empty(), "{detected:?}");
        assert!(can_be_told(&fixture).await.is_err());
        // It is looked at as soon as an Agent is seen.
        let session = &fixture.actor.sessions["recipient"];
        assert_eq!(session.agent_identity.examined, detected.is_some());
    }
    // It worked, or asked something, when the last Host ended.
    for event in ["UserPromptSubmit", "PermissionRequest"] {
        let mut fixture = finished("claude", "Stop", "Done").await;
        hook(&mut fixture, "claude", NATIVE, event, "").await;
        take_over(&mut fixture, Some("claude"));
        assert!(look(&mut fixture).await.is_empty(), "{event}");
    }
    // A Host from before this was recorded cannot say it.
    let mut fixture = finished("claude", "Stop", "Done").await;
    let store = fixture.actor.runtime_store.clone();
    sqlx::query("UPDATE agentActivity SET turnOpen=NULL")
        .execute(store.pool())
        .await
        .unwrap();
    take_over(&mut fixture, Some("claude"));
    assert!(look(&mut fixture).await.is_empty());
}

#[tokio::test]
async fn what_changed_during_the_look_counts_more() {
    let mut fixture = finished("claude", "Stop", "Done").await;
    take_over(&mut fixture, Some("claude"));
    let idle = look(&mut fixture).await;
    assert_eq!(idle.len(), 1);
    hook(&mut fixture, "claude", NATIVE, "UserPromptSubmit", "").await;
    fixture.actor.restore_reconnected_agents(idle).await;
    let state = |fixture: &Fixture| {
        let seen = fixture.actor.agent_presence.get("recipient");
        seen.map(|seen| seen.state)
    };
    assert_eq!(state(&fixture), Some(AgentPresenceState::Working));

    // The Agent has ended and left the shell.
    hook(&mut fixture, "claude", NATIVE, "Stop", "Done").await;
    take_over(&mut fixture, Some("claude"));
    let idle = look(&mut fixture).await;
    assert_eq!(idle.len(), 1);
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    session.agent_identity.detected = None;
    fixture.actor.restore_reconnected_agents(idle).await;
    assert_eq!(state(&fixture), None);
}

#[test]
fn the_end_of_a_transcript_tells_whether_a_turn_is_open() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("t.jsonl");
    let user = |text: &str| {
        json!({"type":"user","timestamp":"2026-12-28T08:00:00Z",
        "message":{"content":text}})
    };
    let says = |reason: &str| {
        json!({"type":"assistant","timestamp":"2026-12-28T08:01:00Z",
        "message":{"stop_reason":reason,"content":[]}})
    };
    let codex = |kind: &str| json!({"type":"event_msg","payload":{"type":kind}});
    let side = json!({"type":"user","isSidechain":true,"message":{"content":"x"}});
    let note = json!({"type":"system","subtype":"turn_duration"});
    let summary = json!({"type":"user","isCompactSummary":true,
        "message":{"content":"This session is being continued"}});
    for (agent, lines, turn) in [
        (
            "claude",
            vec![user("Go"), says("end_turn"), note, side],
            Some(Turn::Finished),
        ),
        (
            "claude",
            vec![
                says("end_turn"),
                user("<command-name>/model</command-name>"),
            ],
            Some(Turn::Finished),
        ),
        (
            "claude",
            vec![says("end_turn"), summary.clone()],
            Some(Turn::Finished),
        ),
        (
            "claude",
            vec![says("tool_use"), summary],
            Some(Turn::Open),
        ),
        (
            "claude",
            vec![says("end_turn"), user("Go")],
            Some(Turn::Open),
        ),
        (
            "claude",
            vec![user("Go"), says("tool_use")],
            Some(Turn::Open),
        ),
        (
            "claude",
            vec![user("[Request interrupted by user]")],
            Some(Turn::Interrupted),
        ),
        (
            "codex",
            vec![
                codex("task_started"),
                codex("task_complete"),
                codex("token_count"),
            ],
            Some(Turn::Finished),
        ),
        (
            "codex",
            vec![codex("task_complete"), codex("task_started")],
            Some(Turn::Open),
        ),
        (
            "codex",
            vec![codex("turn_aborted")],
            Some(Turn::Interrupted),
        ),
        ("claude", vec![], None),
        ("grok", vec![says("end_turn")], None),
    ] {
        // The beginning of a long transcript is not read, and a line that is
        // cut off is no record.
        let long = "x".repeat(TAIL as usize);
        let lines: Vec<_> = lines.iter().map(Value::to_string).collect();
        std::fs::write(
            &path,
            format!("{long}\n{}\n{{\"type\":\"us", lines.join("\n")),
        )
        .unwrap();
        assert_eq!(
            last_turn(agent, &path).map(|(turn, _)| turn),
            turn,
            "{agent} {lines:?}"
        );
    }
}

#[test]
fn the_newest_copy_of_a_transcript_is_read() {
    let dir = tempfile::tempdir().unwrap();
    let root = |account: &str| ProviderHistoryRoot {
        provider: "claude",
        account_id: account.into(),
        path: dir.path().join(account),
    };
    let roots = [root("missing"), root("old"), root("new")];
    let now = std::time::SystemTime::now();
    for (account, age) in [("old", 60), ("new", 0)] {
        let project = dir.path().join(account).join("some-project");
        std::fs::create_dir_all(&project).unwrap();
        let file = File::create(project.join(format!("{NATIVE}.jsonl"))).unwrap();
        file.set_modified(now - std::time::Duration::from_secs(age))
            .unwrap();
    }
    let found = claude_transcript(NATIVE, &roots).unwrap();
    assert!(found.starts_with(dir.path().join("new")));
    assert_eq!(claude_transcript("../other", &roots), None);
}

#[tokio::test]
async fn a_waiting_message_names_what_it_waits_for() {
    for (event, reason) in [
        ("PermissionRequest", "shows a question or an approval"),
        ("Interrupt", "was interrupted"),
    ] {
        let mut fixture = working("codex").await;
        hook(&mut fixture, "codex", NATIVE, "UserPromptSubmit", "").await;
        hook(&mut fixture, "codex", NATIVE, event, "").await;
        let why = fixture.actor.why_worker_waits("recipient");
        assert!(why.contains(reason), "{event}: {why}");
    }
}

/// A message to stopped work is typed without asking what the Agent does.
#[tokio::test]
async fn stopped_work_gets_nothing_typed_into_a_plain_shell() {
    let mut fixture = finished("claude", "Stop", "Done").await;
    fixture.actor.rooms.enabled = true;
    let store = fixture.actor.runtime_store.clone();
    let long_ago = Utc::now() - chrono::Duration::minutes(5);
    sqlx::query("UPDATE botAssignments SET state='stopped',updatedAt=?")
        .bind(long_ago.to_rfc3339())
        .execute(store.pool())
        .await
        .unwrap();
    take_over(&mut fixture, None);
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    let mut typed = session.capture_test_input();
    let to = json!({"target":{"kind":"assignment","id":WORKER}});
    let message = post(&mut fixture, "Go on", to).await.unwrap();
    fixture.actor.handle_room_tick(Utc::now()).await;
    assert!(typed().is_none());
    assert_eq!(state(&fixture, &message).await, Some(RoomDelivery::Queued));
    let now = json!({"messageId":message["id"]});
    let refused = super::super::room_delivery_tests::call(&mut fixture, "sendRoomMessageNow", now)
        .await
        .unwrap_err();
    assert!(
        refused.to_string().contains("no Agent has reported"),
        "{refused}"
    );
    assert!(typed().is_none());
    assert_eq!(state(&fixture, &message).await, Some(RoomDelivery::Queued));
}

/// A screen that looks idle cannot replace a report from the Agent.
#[tokio::test]
async fn send_now_refuses_an_agent_whose_status_is_unknown() {
    let mut fixture = finished("codex", "Stop", "Done").await;
    take_over(&mut fixture, Some("codex"));
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    session.agent_identity.declared = Some("codex".into());
    session.agent_identity.first_message_sent = false;
    let mut typed = session.capture_test_input();
    let to = json!({"target":{"kind":"assignment","id":WORKER}});
    let message = post(&mut fixture, "Go on", to).await.unwrap();
    assert_eq!(state(&fixture, &message).await, Some(RoomDelivery::Queued));
    assert!(typed().is_none());
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    session.append_output(include_bytes!("first_message_samples/codex-3.ansi"));
    let now = json!({"messageId":message["id"]});
    let refused = super::super::room_delivery_tests::call(
        &mut fixture,
        "sendRoomMessageNow",
        now,
    )
    .await
    .unwrap_err();
    assert!(refused.contains("no Agent has reported"), "{refused}");
    assert!(typed().is_none());
    assert_eq!(state(&fixture, &message).await, Some(RoomDelivery::Queued));
}

const WORKS: &str = "\x1b[2J\x1b[H\u{273d} Compacting conversation\u{2026} (4s)\r\n\r\n\u{276f}\r\n\r\n  auto mode on (shift+tab to cycle) \u{b7} esc to interrupt";
const IDLE: &str = "\x1b[2J\x1b[H\u{276f}\r\n\r\n  auto mode on (shift+tab to cycle)";

fn show(fixture: &mut Fixture, screen: &str) {
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    session.append_output(screen.as_bytes());
}

fn seen(fixture: &Fixture) -> Option<AgentPresenceState> {
    let seen = fixture.actor.agent_presence.get("recipient");
    seen.map(|seen| seen.state)
}

/// Shortening a conversation runs no Hook for minutes.
#[tokio::test]
async fn an_agent_whose_screen_shows_work_is_known_to_work() {
    let mut fixture = finished("claude", "Stop", "Done").await;
    hook(&mut fixture, "claude", NATIVE, "UserPromptSubmit", "").await;
    take_over(&mut fixture, Some("claude"));
    assert!(look(&mut fixture).await.is_empty());
    assert_eq!(seen(&fixture), None);

    // The size of the Terminal, and so its screen, can be known later.
    show(&mut fixture, WORKS);
    let found = look(&mut fixture).await;
    assert_eq!(found.len(), 1);
    fixture.actor.restore_reconnected_agents(found).await;
    assert_eq!(seen(&fixture), Some(AgentPresenceState::Working));
    can_be_told(&fixture).await.unwrap();

    // The status is not always on the screen, and nothing proves an end.
    show(&mut fixture, IDLE);
    assert!(look(&mut fixture).await.is_empty());
    assert_eq!(seen(&fixture), Some(AgentPresenceState::Working));

    hook(&mut fixture, "claude", NATIVE, "Stop", "Really done").await;
    let store = fixture.actor.runtime_store.clone();
    let item = store.bot_assignment(WORKER).await.unwrap().unwrap();
    assert_eq!(item.report.as_deref(), Some("Really done"));
    // From here on its Hooks tell everything.
    show(&mut fixture, WORKS);
    assert!(look(&mut fixture).await.is_empty());
    assert_eq!(seen(&fixture), Some(AgentPresenceState::Done));
}

/// A command of the user can shorten the conversation of an idle Agent.
#[tokio::test]
async fn work_without_a_turn_ends_with_the_screen() {
    let mut fixture = finished("claude", "Stop", "Done").await;
    let store = fixture.actor.runtime_store.clone();
    let account = fixture.dir.path().join("account");
    let folder = account.join("projects").join("-project");
    std::fs::create_dir_all(&folder).unwrap();
    let mut settings = store.agent_quota_settings().await.unwrap();
    settings.claude_profiles = vec![alera_core::runtime::RuntimeClaudeQuotaProfile {
        alias: "Test".into(),
        profile: account.to_string_lossy().into_owned(),
        show_in_usage: true,
        usage_display_name: None,
    }];
    store.set_agent_quota_settings(settings).await.unwrap();
    let ends = |ago: i64| {
        let at = (Utc::now() - chrono::Duration::seconds(ago)).to_rfc3339();
        let line = json!({"type":"assistant","timestamp":at,
            "message":{"stop_reason":"end_turn","content":[]}});
        std::fs::write(folder.join(format!("{NATIVE}.jsonl")), format!("{line}\n")).unwrap();
    };
    ends(300);
    take_over(&mut fixture, Some("claude"));
    show(&mut fixture, WORKS);
    let found = look(&mut fixture).await;
    fixture.actor.restore_reconnected_agents(found).await;
    assert_eq!(seen(&fixture), Some(AgentPresenceState::Working));

    // A Hook that tells the end may still come.
    show(&mut fixture, IDLE);
    ends(0);
    assert!(look(&mut fixture).await.is_empty());
    ends(300);
    let found = look(&mut fixture).await;
    assert_eq!(found.len(), 1);
    fixture.actor.restore_reconnected_agents(found).await;
    assert_eq!(seen(&fixture), Some(AgentPresenceState::Done));
}
