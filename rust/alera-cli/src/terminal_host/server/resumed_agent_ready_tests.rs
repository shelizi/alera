use std::collections::HashMap;

use alera_core::runtime::{BotAssignmentState as State, WorkspaceTabRecord};

use super::super::actor_test_harness::test_actor;
use super::super::bot_worker_dispatch_tests::Fixture;
use super::super::bot_worker_tracking_tests::{hook, working};
use super::*;
use crate::terminal_host::orchestration::agent_presence::AgentPresenceState;

const NATIVE: &str = "550e8400-e29b-41d4-a716-446655440062";

async fn start(fixture: &mut Fixture, agent: &str, source: &str) {
    let event = AgentHookEvent {
        terminal_session_id: "recipient".into(),
        workspace_id: "workspace".into(),
        tab_id: "tab-recipient".into(),
        agent_type: agent.into(),
        event_name: Some("SessionStart".into()),
        payload: json!({"session_id":NATIVE,"source":source}),
    };
    fixture.actor.handle_agent_hook_event(event).await;
}

async fn can_be_told(actor: &ServerActor) -> Result<(), String> {
    let workspace = actor
        .management_workspace_target("workspace")
        .await
        .unwrap();
    actor
        .capture_management_agent_input(workspace, "tab-recipient", "recipient")
        .map(|_| ())
        .map_err(|error| error.to_string())
}

fn state(actor: &ServerActor) -> Option<AgentPresenceState> {
    actor.agent_presence.get("recipient").map(|seen| seen.state)
}

#[tokio::test]
async fn a_resumed_claude_takes_a_message_before_the_user_typed_anything() {
    let mut fixture = working("claude").await;
    hook(&mut fixture, "claude", NATIVE, "UserPromptSubmit", "").await;
    hook(&mut fixture, "claude", NATIVE, "Stop", "Done").await;
    hook(&mut fixture, "claude", NATIVE, "SessionEnd", "").await;
    let refused = can_be_told(&fixture.actor).await.unwrap_err();
    assert!(refused.contains("Nothing was sent"), "{refused}");

    let store = fixture.actor.runtime_store.clone();
    let finished = store.agent_activity().await.unwrap();
    start(&mut fixture, "claude", "resume").await;
    can_be_told(&fixture.actor).await.unwrap();
    // No turn ended, so nobody hears of one.
    assert_eq!(store.agent_activity().await.unwrap(), finished);

    // A session that starts can already have its first prompt.
    fixture.actor.agent_presence.remove("recipient");
    start(&mut fixture, "claude", "startup").await;
    assert_eq!(state(&fixture.actor), None);
}

#[tokio::test]
async fn compacting_in_the_middle_of_a_turn_does_not_look_idle() {
    let mut fixture = working("claude").await;
    hook(&mut fixture, "claude", NATIVE, "UserPromptSubmit", "").await;
    start(&mut fixture, "claude", "compact").await;
    assert_eq!(state(&fixture.actor), Some(AgentPresenceState::Working));
    let item = fixture.actor.bot_worker("recipient").await.unwrap();
    assert_eq!(item.unwrap().state, State::Running);
}

#[test]
fn the_title_of_an_open_codex_chat_is_told_from_everything_before_it() {
    for (title, idle) in [
        ("proj", true),
        ("PROJ", true),
        ("Fix CI | proj", true),
        ("[Bug] Fix CI | proj", true),
        ("#42 Fix | proj", true),
        ("\"Fix\" | proj", true),
        ("proj | Fix CI", true),
        ("fix/login | proj", true),
        ("修復問題 | proj", true),
        ("\u{280b} proj", false),
        ("\u{280b} [Bug] | proj", false),
        ("proj | \u{280b} Fix CI", false),
        ("proj | cmd.exe", false),
        ("C:\\WINDOWS\\system32\\cmd.exe", false),
        ("C:\\work\\proj", false),
        ("Administrator: C:\\work\\proj", false),
        ("user@host: ~/proj", false),
        ("powershell.exe", false),
        ("pwsh", false),
        ("bash", false),
        ("cmd.exe - codex resume", false),
        ("codex resume 1234", false),
        ("", false),
    ] {
        assert_eq!(is_idle_codex_title(title, "proj"), idle, "{title}");
    }
    assert!(!is_idle_codex_title("", ""));
}

#[tokio::test]
async fn a_resumed_codex_takes_a_message_once_its_chat_is_open() {
    let dir = tempfile::tempdir().unwrap();
    let rollouts = dir.path().join("sessions/2026/12/28");
    std::fs::create_dir_all(&rollouts).unwrap();
    let rollout = rollouts.join(format!("rollout-2026-12-28T10-00-00-{NATIVE}.jsonl"));
    let meta = json!({"type":"session_meta","payload":{"id":NATIVE,"cwd":dir.path()}});
    std::fs::write(&rollout, format!("{meta}\n")).unwrap();
    let mut session = Session::driver_test_stub("recipient", 80, 24);
    session.working_directory = "/work/proj".into();
    session.agent_identity.resumed = Some("codex");
    let mut actor = test_actor(
        &dir,
        HashMap::new(),
        HashMap::from([("recipient".into(), session)]),
    )
    .await;
    let store = actor.runtime_store.clone();
    store
        .set_metadata("settings.agents.agentStatusHooks", r#"{"codex":true}"#)
        .await
        .unwrap();
    let now = chrono::Utc::now();
    let mut tab = WorkspaceTabRecord {
        id: "tab-recipient".into(),
        workspace_id: "workspace".into(),
        kind: "terminal".into(),
        title: "Codex".into(),
        created_at: now,
        updated_at: now,
        payload: json!({"agentType":"codex","terminalSessionId":"recipient"}),
    };
    let mut title = AgentTitleState::new(false);
    title.observe("codex", Some(NATIVE), "", 0);
    title.codex_transcript_path = Some(rollout.to_string_lossy().into_owned());
    title.closed = true;
    title.write(&mut tab);
    store.upsert_workspace_tab(tab).await.unwrap();

    let look = |actor: &mut ServerActor, title: &str, agent: Option<&'static str>| {
        let session = actor.sessions.get_mut("recipient").unwrap();
        session.append_output(format!("\x1b]0;{title}\x07").as_bytes());
        session.agent_identity.detected = agent;
    };
    for (title, agent) in [
        // It asks whether to update, and Enter would say yes.
        ("cmd.exe - codex resume", Some("codex")),
        ("\u{280b} proj", Some("codex")),
        // The shell, after Codex did not start.
        ("proj", None),
    ] {
        look(&mut actor, title, agent);
        actor.report_resumed_agents().await;
        assert_eq!(state(&actor), None, "{title}");
    }
    look(&mut actor, "proj", Some("codex"));
    actor.report_resumed_agents().await;
    assert!(actor.agent_presence.takes_message("recipient"));
    let conversation = actor.agent_presence.get("recipient").unwrap();
    let conversation = conversation.conversation_id.clone();
    assert!(store.agent_activity().await.unwrap().is_empty());

    // Its own start, which comes with the first prompt, is the same conversation.
    for name in ["SessionStart", "UserPromptSubmit"] {
        let payload = json!({"session_id":NATIVE,"transcript_path":rollout,"source":"resume"});
        actor
            .handle_agent_hook_event(AgentHookEvent {
                terminal_session_id: "recipient".into(),
                workspace_id: "workspace".into(),
                tab_id: "tab-recipient".into(),
                agent_type: "codex".into(),
                event_name: Some(name.into()),
                payload,
            })
            .await;
    }
    assert_eq!(state(&actor), Some(AgentPresenceState::Working));
    let after = actor.agent_presence.get("recipient").unwrap();
    assert_eq!(after.conversation_id, conversation);
}

#[tokio::test]
async fn a_resumed_codex_with_mismatched_folder_name_uses_verified_idle_screen_and_refuses_blockers(
) {
    let dir = tempfile::tempdir().unwrap();
    let rollouts = dir.path().join("sessions/2026/12/30");
    std::fs::create_dir_all(&rollouts).unwrap();
    let rollout = rollouts.join(format!("rollout-2026-12-30T10-00-00-{NATIVE}.jsonl"));
    let meta = json!({"type":"session_meta","payload":{"id":NATIVE,"cwd":dir.path()}});
    std::fs::write(&rollout, format!("{meta}\n")).unwrap();
    let mut session = Session::driver_test_stub("recipient", 80, 24);
    session.working_directory = "/work/wt-1".into();
    session.agent_identity.resumed = Some("codex");
    let mut actor = test_actor(
        &dir,
        HashMap::new(),
        HashMap::from([("recipient".into(), session)]),
    )
    .await;
    let store = actor.runtime_store.clone();
    store
        .set_metadata("settings.agents.agentStatusHooks", r#"{"codex":true}"#)
        .await
        .unwrap();
    let now = chrono::Utc::now();
    let mut tab = WorkspaceTabRecord {
        id: "tab-recipient".into(),
        workspace_id: "workspace".into(),
        kind: "terminal".into(),
        title: "Codex".into(),
        created_at: now,
        updated_at: now,
        payload: json!({"agentType":"codex","terminalSessionId":"recipient"}),
    };
    let mut title = AgentTitleState::new(false);
    title.observe("codex", Some(NATIVE), "", 0);
    title.codex_transcript_path = Some(rollout.to_string_lossy().into_owned());
    title.closed = true;
    title.write(&mut tab);
    store.upsert_workspace_tab(tab).await.unwrap();

    let reset =
        |actor: &mut ServerActor, tab_title: &str, screen: &[u8], agent: Option<&'static str>| {
            let session = actor.sessions.get_mut("recipient").unwrap();
            session.buffer = crate::terminal_host::buffer::ScrollbackBuffer::new(65536, &[]);
            session.append_output(format!("\x1b]0;{tab_title}\x07").as_bytes());
            session.append_output(screen);
            session.agent_identity.detected = agent;
        };

    let idle = include_bytes!("first_message_samples/codex-3.ansi");
    let review = include_bytes!("first_message_samples/codex-1.ansi");
    let trust = include_bytes!("first_message_samples/agy-1.ansi");
    for (label, tab_title, screen, agent) in [
        (
            "mismatched title loading",
            "my-repo",
            &b"\x1b[2J"[..],
            Some("codex"),
        ),
        (
            "mismatched title review",
            "my-repo",
            &review[..],
            Some("codex"),
        ),
        (
            "mismatched title trust",
            "my-repo",
            &trust[..],
            Some("codex"),
        ),
        (
            "mismatched title login",
            "my-repo",
            &b"Please sign in"[..],
            Some("codex"),
        ),
        (
            "mismatched title quota",
            "my-repo",
            &b"Rate limit exceeded\r\n> 1. Upgrade to Pro\r\n2. Switch model"[..],
            Some("codex"),
        ),
        (
            "mismatched title confirm",
            "my-repo",
            &b"Do you want to proceed?"[..],
            Some("codex"),
        ),
        (
            "shell title with idle bytes",
            "cmd.exe - codex resume",
            &idle[..],
            Some("codex"),
        ),
        ("plain shell no codex", "my-repo", &idle[..], None),
        // Even a matching project title must fail closed on a screen blocker.
        ("matching title review", "wt-1", &review[..], Some("codex")),
        (
            "matching title trust",
            "wt-1",
            &b"Trust this folder?"[..],
            Some("codex"),
        ),
        (
            "matching title login",
            "wt-1",
            &b"Sign in to continue"[..],
            Some("codex"),
        ),
        (
            "matching title quota",
            "wt-1",
            &b"Upgrade to AI Ultra"[..],
            Some("codex"),
        ),
        (
            "matching title confirm",
            "wt-1",
            &b"Do you want to proceed?"[..],
            Some("codex"),
        ),
    ] {
        reset(&mut actor, tab_title, screen, agent);
        actor.report_resumed_agents().await;
        assert_eq!(state(&actor), None, "{label}");
        assert_eq!(
            actor.sessions["recipient"].agent_identity.resumed,
            Some("codex"),
            "{label} should stay pending"
        );
    }

    // Mismatched folder basename (`wt-1`) vs title (`my-repo`) succeeds with verified idle screen.
    reset(&mut actor, "my-repo", &idle[..], Some("codex"));
    actor.report_resumed_agents().await;
    assert!(actor.agent_presence.takes_message("recipient"));
    assert!(actor.sessions["recipient"].agent_identity.resumed.is_none());
}
