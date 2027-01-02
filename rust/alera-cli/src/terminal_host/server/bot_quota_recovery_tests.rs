use super::super::actor_test_harness::{local_client, test_actor};
use super::super::agent_key_screen::{classify_screen, render_terminal_screen, ScreenDecision};
use super::super::bot_quota_recovery::{QUOTA_MENU_WORKER, QUOTA_WAIT_WORKER, RESUME_PROMPT};
use super::super::bot_wake_queue_tests::{sent, tick, waking};
use super::super::bot_worker_dispatch_tests::Fixture;
use super::super::bot_worker_tracking_tests::{hook, working};
use super::super::first_agent_message::{check_prompt_blockers, QUOTA_MENU};
use super::super::quota_screen::parse_reset_time;
use crate::terminal_host::buffer::ScrollbackBuffer;
use crate::terminal_host::client::ClientHandle;
use crate::terminal_host::orchestration::agent_presence::{AgentPresence, AgentPresenceState};
use crate::terminal_host::session::Session;
use alera_core::runtime::{
    BotAssignmentAccepter, BotAssignmentEvent, BotAssignmentState, BotQuotaPauseKind,
    ManagementBot, NewBotAssignment, Project, ProjectKind, RoomDelivery, Workspace, WorkspaceKind,
    WorkspaceStatus, WorkspaceTabRecord,
};
use chrono::{Duration, Utc};
use serde_json::json;
use std::collections::HashMap;
use std::time::Instant;

const NATIVE: &str = "550e8400-e29b-41d4-a716-446655440088";
const AGY_QUOTA_MENU: &str = "You've reached your Google AI Pro quota limit. Resets 6:58 AM\r\n\r\n> Upgrade to AI Ultra\r\n  Exit\r\n↑/↓ Navigate · enter Confirm";

async fn wake_ticks(fixture: &mut Fixture, at: chrono::DateTime<Utc>) {
    for seconds in [0, 11, 14] {
        tick(fixture, at + Duration::seconds(seconds)).await;
    }
}

fn told_messages(fixture: &Fixture) -> Vec<String> {
    sent(fixture)
        .into_iter()
        .filter_map(|event| event["text"].as_str().map(str::to_owned))
        .collect()
}

async fn setup_waking_worker(
    agent: &str,
) -> (Fixture, Box<dyn FnMut() -> Option<(Vec<u8>, Vec<u8>)>>) {
    let mut fixture = working(agent).await;
    fixture.actor.bot_wakes.enabled = true;
    fixture.actor.rooms.enabled = true;
    let chat = fixture.chat.clone();
    let store = fixture.actor.runtime_store.clone();
    store
        .set_metadata(
            "settings.agents.agentStatusHooks",
            r#"{"claude":true,"codex":true,"copilot":true,"agy":true,"devin":true}"#,
        )
        .await
        .unwrap();
    store
        .edit_management_bots(None, |all| {
            all.bots[0].own_session_ids = vec![chat];
            Ok(())
        })
        .await
        .unwrap();
    fixture
        .actor
        .management_agent
        .test_end_turn(&fixture.generation);
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    let typed = session.capture_test_input();
    (fixture, typed)
}

#[tokio::test]
async fn agy_quota_menu_notifies_reason_blocks_input_and_resumes_once_after_close() {
    let (mut fixture, mut typed) = setup_waking_worker("agy").await;
    let now = Utc::now();
    // Use a relative reset phrase so the test stays independent of local clock time.
    let menu = "You've reached your Google AI Pro quota limit. Try again in 2 minutes\r\n\r\n> Upgrade to AI Ultra\r\n  Exit\r\n↑/↓ Navigate · enter Confirm";
    hook(&mut fixture, "agy", NATIVE, "PreInvocation", "").await;
    fixture
        .actor
        .sessions
        .get_mut("recipient")
        .unwrap()
        .append_output(menu.as_bytes());
    hook(&mut fixture, "agy", NATIVE, "Stop", "").await;

    let store = fixture.actor.runtime_store.clone();
    let item = store.bot_assignment("assignment").await.unwrap().unwrap();
    assert_eq!(item.state, BotAssignmentState::Stopped);
    assert!(
        item.last_error
            .as_deref()
            .is_some_and(|e| e.contains("Quota exhausted") && e.contains("resets at")),
        "{:?}",
        item.last_error
    );
    let pause = store.bot_quota_pause("assignment").await.unwrap().unwrap();
    assert_eq!(pause.kind, BotQuotaPauseKind::QuotaExhausted);
    assert!(pause.menu_open);
    assert!(pause.resets_at.is_some());
    assert_eq!(check_prompt_blockers(menu, (80, 24)), Err(QUOTA_MENU));

    // Lead notification explains quota exhaustion, reset time, and menu warning
    // instead of "ended its turn without a readable report".
    wake_ticks(&mut fixture, now).await;
    let first_notice = told_messages(&fixture).pop().unwrap();
    assert!(first_notice.contains("quota exhausted"), "{first_notice}");
    assert!(
        first_notice.contains("Google AI Pro quota limit"),
        "{first_notice}"
    );
    assert!(first_notice.contains("Menu open: yes"), "{first_notice}");
    assert!(
        !first_notice.contains("without a readable report"),
        "{first_notice}"
    );
    fixture
        .actor
        .management_agent
        .test_end_turn(&fixture.generation);

    // Queued message stays queued and types ZERO bytes / Enter while menu is open.
    let message = store
        .post_bot_instruction("Lead", &item, "Continue now", None, now)
        .await
        .unwrap();
    fixture.actor.handle_room_tick(now).await;
    let stored_msg = store.room_message(&message.id).await.unwrap().unwrap();
    assert_eq!(stored_msg.delivery, Some(RoomDelivery::Queued));
    assert_eq!(stored_msg.problem.as_deref(), Some(QUOTA_MENU_WORKER));
    assert!(typed().is_none(), "must never type into quota menu");

    // Reset time arrives while menu is still open: notify once, still type nothing.
    let reset_at = pause.resets_at.unwrap();
    fixture.actor.process_quota_pauses(reset_at).await;
    fixture
        .actor
        .process_quota_pauses(reset_at + Duration::seconds(20))
        .await;
    wake_ticks(&mut fixture, reset_at + Duration::seconds(20)).await;
    let notices = told_messages(&fixture);
    assert_eq!(
        notices
            .iter()
            .filter(|text| text.contains("quota menu is still open"))
            .count(),
        1,
        "{notices:?}"
    );
    assert!(typed().is_none(), "must never press Enter on open menu");

    // User closes the menu; clear the queued manual test message so we verify
    // the single automatic resume prompt cleanly.
    store
        .move_room_message(
            &message.id,
            RoomDelivery::Queued,
            RoomDelivery::Failed,
            Some("test"),
        )
        .await
        .unwrap();
    fixture
        .actor
        .sessions
        .get_mut("recipient")
        .unwrap()
        .append_output(b"\x1b[2J\x1b[1;1H> ");
    fixture
        .actor
        .process_quota_pauses(reset_at + Duration::seconds(40))
        .await;
    fixture
        .actor
        .handle_room_tick(reset_at + Duration::seconds(40))
        .await;

    let (first_write, _) = typed().expect("resume prompt must be sent once menu closes");
    let first_text = String::from_utf8_lossy(&first_write);
    assert!(first_text.contains(RESUME_PROMPT), "{first_text}");
    // Drain deferred Enter if buffered separately; further ticks must never send again.
    let _ = typed();
    fixture
        .actor
        .process_quota_pauses(reset_at + Duration::minutes(5))
        .await;
    fixture
        .actor
        .handle_room_tick(reset_at + Duration::minutes(5))
        .await;
    assert!(typed().is_none(), "must resume only once for the same stop");
}

#[tokio::test]
async fn unknown_reset_time_only_notifies_and_never_retries() {
    let (mut fixture, mut typed) = setup_waking_worker("agy").await;
    let now = Utc::now();
    hook(&mut fixture, "agy", NATIVE, "PreInvocation", "").await;
    fixture
        .actor
        .sessions
        .get_mut("recipient")
        .unwrap()
        .append_output(b"Rate limit exceeded. Please wait before retrying.");
    hook(&mut fixture, "agy", NATIVE, "Stop", "").await;

    let store = fixture.actor.runtime_store.clone();
    let pause = store.bot_quota_pause("assignment").await.unwrap().unwrap();
    assert_eq!(pause.kind, BotQuotaPauseKind::RateLimited);
    assert!(pause.resets_at.is_none());

    wake_ticks(&mut fixture, now).await;
    let notice = told_messages(&fixture).pop().unwrap();
    assert!(notice.contains("rate limited"), "{notice}");
    assert!(notice.contains("Reset time: unknown"), "{notice}");
    assert!(notice.contains("will NOT auto-retry"), "{notice}");

    fixture
        .actor
        .process_quota_pauses(now + Duration::hours(6))
        .await;
    fixture
        .actor
        .handle_room_tick(now + Duration::hours(6))
        .await;
    assert!(typed().is_none(), "must not auto-retry without reset time");
}

#[tokio::test]
async fn devin_osc_7501_error_stops_working_records_rate_limit_and_ignores_later_backslashes() {
    let (mut fixture, mut typed) = setup_waking_worker("devin").await;
    hook(&mut fixture, "devin", NATIVE, "UserPromptSubmit", "").await;
    assert_eq!(
        fixture.actor.agent_presence.get("recipient").unwrap().state,
        AgentPresenceState::Working
    );

    let err_seq = b"\x1b]7501;state=error:kind=rate_limit:reason=429 too many requests, try again in 5 minutes\x07";
    fixture
        .actor
        .handle_pty_output("recipient".into(), err_seq.to_vec())
        .await;

    let seen = fixture.actor.agent_presence.get("recipient").unwrap();
    assert_eq!(seen.state, AgentPresenceState::Done);
    assert_eq!(seen.interrupted, Some(true));

    let store = fixture.actor.runtime_store.clone();
    let item = store.bot_assignment("assignment").await.unwrap().unwrap();
    assert_eq!(item.state, BotAssignmentState::Stopped);
    let pause = store.bot_quota_pause("assignment").await.unwrap().unwrap();
    assert_eq!(pause.kind, BotQuotaPauseKind::RateLimited);
    assert!(pause.resets_at.is_some());

    // Simulate a new turn starting manually, then ordinary Windows paths containing `\`.
    hook(&mut fixture, "devin", NATIVE, "UserPromptSubmit", "").await;
    assert!(store.bot_quota_pause("assignment").await.unwrap().is_none());
    fixture
        .actor
        .handle_pty_output("recipient".into(), br"Reading C:\repo\src\main.rs".to_vec())
        .await;
    assert_eq!(
        fixture.actor.agent_presence.get("recipient").unwrap().state,
        AgentPresenceState::Working,
        "stale OSC error must not re-fire on unrelated backslash output"
    );
    assert!(typed().is_none());
}

#[tokio::test]
async fn queued_message_waits_while_paused_for_quota_without_menu() {
    let (mut fixture, mut typed) = setup_waking_worker("agy").await;
    let now = Utc::now();
    hook(&mut fixture, "agy", NATIVE, "PreInvocation", "").await;
    fixture
        .actor
        .sessions
        .get_mut("recipient")
        .unwrap()
        .append_output(b"You've reached your quota limit. Try again in 30 minutes");
    hook(&mut fixture, "agy", NATIVE, "Stop", "").await;

    let store = fixture.actor.runtime_store.clone();
    let item = store.bot_assignment("assignment").await.unwrap().unwrap();
    let message = store
        .post_bot_instruction("Lead", &item, "Try next step", None, now)
        .await
        .unwrap();
    fixture.actor.handle_room_tick(now).await;
    let stored_msg = store.room_message(&message.id).await.unwrap().unwrap();
    assert_eq!(stored_msg.delivery, Some(RoomDelivery::Queued));
    assert_eq!(stored_msg.problem.as_deref(), Some(QUOTA_WAIT_WORKER));
    assert!(typed().is_none());
}

#[tokio::test]
async fn accepted_reassigned_and_user_stopped_assignments_never_auto_resume() {
    // Case 1: reassigned to another worker in the same workspace.
    let (mut fixture, mut typed) = setup_waking_worker("agy").await;
    let now = Utc::now();
    hook(&mut fixture, "agy", NATIVE, "PreInvocation", "").await;
    fixture
        .actor
        .sessions
        .get_mut("recipient")
        .unwrap()
        .append_output(b"Quota limit reached. Try again in 1 minute");
    hook(&mut fixture, "agy", NATIVE, "Stop", "").await;
    let store = fixture.actor.runtime_store.clone();
    let item = store.bot_assignment("assignment").await.unwrap().unwrap();
    store
        .create_bot_assignment(
            NewBotAssignment {
                id: "replacement".into(),
                bot_id: item.bot_id.clone(),
                chat_id: item.chat_id.clone(),
                title: Some("Replacement".into()),
                task: "Take over work".into(),
                project_id: item.project_id.clone(),
                workspace_id: item.workspace_id.clone(),
                workspace_instance_id: item.workspace_instance_id.clone(),
                workspace_name: item.workspace_name.clone(),
                profile_id: "codex".into(),
                profile_name: "Codex".into(),
                agent_type: "codex".into(),
            },
            now + Duration::seconds(10),
        )
        .await
        .unwrap();
    fixture
        .actor
        .process_quota_pauses(now + Duration::minutes(5))
        .await;
    fixture
        .actor
        .handle_room_tick(now + Duration::minutes(5))
        .await;
    assert!(typed().is_none());
    assert!(store.bot_quota_pause("assignment").await.unwrap().is_none());

    // Case 2: user explicitly cancels the paused assignment via stopAssignment.
    let (mut fixture2, mut typed2) = setup_waking_worker("agy").await;
    hook(&mut fixture2, "agy", NATIVE, "PreInvocation", "").await;
    fixture2
        .actor
        .sessions
        .get_mut("recipient")
        .unwrap()
        .append_output(b"Quota limit reached. Try again in 1 minute");
    hook(&mut fixture2, "agy", NATIVE, "Stop", "").await;
    fixture2
        .actor
        .handle_bot_work_request(
            "managementAgent.stopAssignment",
            &json!({"assignmentId": "assignment"}),
        )
        .await
        .unwrap();
    fixture2
        .actor
        .process_quota_pauses(Utc::now() + Duration::minutes(5))
        .await;
    assert!(typed2().is_none());
    assert!(fixture2
        .actor
        .runtime_store
        .bot_quota_pause("assignment")
        .await
        .unwrap()
        .is_none());

    // Case 3: accepted assignment never auto-resumes.
    let (mut fixture3, mut typed3) = setup_waking_worker("agy").await;
    hook(&mut fixture3, "agy", NATIVE, "PreInvocation", "").await;
    fixture3
        .actor
        .sessions
        .get_mut("recipient")
        .unwrap()
        .append_output(b"Quota limit reached. Try again in 1 minute");
    hook(&mut fixture3, "agy", NATIVE, "Stop", "").await;
    let store3 = fixture3.actor.runtime_store.clone();
    store3
        .advance_bot_assignment("assignment", BotAssignmentEvent::Resumed, Utc::now())
        .await
        .unwrap();
    store3
        .advance_bot_assignment(
            "assignment",
            BotAssignmentEvent::Reported {
                report: Some("Done".into()),
            },
            Utc::now(),
        )
        .await
        .unwrap();
    store3
        .advance_bot_assignment(
            "assignment",
            BotAssignmentEvent::Accepted {
                by: BotAssignmentAccepter::User,
                evidence: "verified".into(),
            },
            Utc::now(),
        )
        .await
        .unwrap();
    fixture3
        .actor
        .process_quota_pauses(Utc::now() + Duration::minutes(5))
        .await;
    assert!(typed3().is_none());
    assert!(store3
        .bot_quota_pause("assignment")
        .await
        .unwrap()
        .is_none());
}

#[tokio::test]
async fn quota_pause_survives_host_restart_and_resumes_only_once() {
    let dir = tempfile::tempdir().unwrap();
    let now = Utc::now();
    let (app1, _) = ClientHandle::test_channels();
    let mut session1 = Session::driver_test_stub("worker", 80, 24);
    session1.append_output(AGY_QUOTA_MENU.as_bytes());
    let instance1 = session1.instance_id();
    let tab_id = session1.tab_id.clone();
    let actor1 = test_actor(
        &dir,
        HashMap::from([(1, local_client(app1))]),
        HashMap::from([("worker".into(), session1)]),
    )
    .await;
    let path = dir.path().to_string_lossy().into_owned();
    let store1 = actor1.runtime_store.clone();
    store1
        .upsert_project(Project {
            id: "project".into(),
            name: "Demo".into(),
            repo_path: path.clone(),
            created_at: now,
            updated_at: now,
            kind: ProjectKind::GitRepository,
        })
        .await
        .unwrap();
    store1
        .upsert_workspace(Workspace {
            id: "workspace".into(),
            instance_id: "ws-i".into(),
            host_id: "local".into(),
            project_id: "project".into(),
            name: "Main".into(),
            branch: None,
            path,
            created_at: now,
            updated_at: now,
            kind: WorkspaceKind::Main,
            status: WorkspaceStatus::Active,
            source_branch: None,
            reuses_existing_branch: false,
            is_pinned: false,
            tag_ids: vec![],
            tag_names: vec![],
            section_id: None,
            parent_workspace_id: None,
            child_count: 0,
            archived_at: None,
        })
        .await
        .unwrap();
    store1
        .upsert_workspace_tab(WorkspaceTabRecord {
            id: tab_id.clone(),
            workspace_id: "workspace".into(),
            kind: "terminal".into(),
            title: "AGY".into(),
            created_at: now,
            updated_at: now,
            payload: json!({"terminalSessionId":"worker","agentType":"agy"}),
        })
        .await
        .unwrap();
    let bot_id = uuid::Uuid::new_v4().to_string();
    let chat_id = uuid::Uuid::new_v4().to_string();
    store1
        .create_management_session(
            &chat_id,
            alera_core::management_acp::ManagementProvider::Codex,
            "Chat",
            true,
        )
        .await
        .unwrap();
    store1
        .edit_management_bots(None, |all| {
            all.bots.push(ManagementBot {
                id: bot_id.clone(),
                name: "Lead".into(),
                session_ids: vec![chat_id.clone()],
                ..Default::default()
            });
            Ok(())
        })
        .await
        .unwrap();
    store1
        .create_bot_assignment(
            NewBotAssignment {
                id: "work-restart".into(),
                bot_id,
                chat_id,
                title: Some("Restart work".into()),
                task: "Keep going".into(),
                project_id: "project".into(),
                workspace_id: "workspace".into(),
                workspace_instance_id: "ws-i".into(),
                workspace_name: "Main".into(),
                profile_id: "agy".into(),
                profile_name: "Antigravity".into(),
                agent_type: "agy".into(),
            },
            now,
        )
        .await
        .unwrap();
    store1
        .advance_bot_assignment(
            "work-restart",
            BotAssignmentEvent::Started {
                tab_id: tab_id.clone(),
                session_id: "worker".into(),
                session_instance: instance1,
            },
            now,
        )
        .await
        .unwrap();
    let item = store1
        .bot_assignment("work-restart")
        .await
        .unwrap()
        .unwrap();
    let reset_time = parse_reset_time("Resets in 2 minutes", now).unwrap().0;
    assert!(actor1
        .detect_and_record_quota_pause(
            &item,
            Some("You've reached your Google AI Pro quota limit. Resets in 2 minutes"),
            now,
        )
        .await
        .unwrap());
    drop(actor1);

    // Simulated Host restart opening the same SQLite database with a recovered
    // Terminal whose quota menu has been closed.
    let (app2, _) = ClientHandle::test_channels();
    let mut session2 = Session::driver_test_stub("worker", 80, 24);
    session2.recovered = true;
    session2.append_output(b"> ");
    let mut typed2 = session2.capture_test_input();
    let mut actor2 = test_actor(
        &dir,
        HashMap::from([(1, local_client(app2))]),
        HashMap::from([("worker".into(), session2)]),
    )
    .await;
    actor2.rooms.enabled = true;
    actor2.rebind_recovered_quota_pauses(now).await.unwrap();
    let pause = actor2
        .runtime_store
        .bot_quota_pause("work-restart")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        pause.resets_at.map(|dt| dt.timestamp_millis()),
        Some(reset_time.timestamp_millis())
    );
    assert_eq!(
        pause.session_instance,
        Some(actor2.sessions["worker"].instance_id())
    );

    // Before reset time: does nothing.
    actor2
        .process_quota_pauses(now + Duration::seconds(30))
        .await;
    assert!(typed2().is_none());

    // After reset time: sends resume prompt once (even with no Agent hook yet).
    actor2
        .process_quota_pauses(reset_time + Duration::seconds(5))
        .await;
    actor2
        .handle_room_tick(reset_time + Duration::seconds(5))
        .await;
    let (first, _) = typed2().expect("resume must fire after restart");
    assert!(String::from_utf8_lossy(&first).contains(RESUME_PROMPT));
    let _ = typed2();

    // Even if Host restarts again after resuming, it does not send a second time.
    drop(actor2);
    let (app3, _) = ClientHandle::test_channels();
    let mut session3 = Session::driver_test_stub("worker", 80, 24);
    session3.recovered = true;
    let mut typed3 = session3.capture_test_input();
    let mut actor3 = test_actor(
        &dir,
        HashMap::from([(1, local_client(app3))]),
        HashMap::from([("worker".into(), session3)]),
    )
    .await;
    actor3.rooms.enabled = true;
    actor3.rebind_recovered_quota_pauses(now).await.unwrap();
    actor3
        .process_quota_pauses(reset_time + Duration::minutes(10))
        .await;
    actor3
        .handle_room_tick(reset_time + Duration::minutes(10))
        .await;
    assert!(typed3().is_none(), "second restart must not re-send resume");
}

#[tokio::test]
async fn cached_agent_quota_supplies_reset_time_when_screen_omits_it() {
    let mut fixture = waking().await;
    let now = Utc::now();
    let reset_ms = (now + Duration::minutes(40)).timestamp_millis();
    fixture.actor.agent_quota_cache = Some((
        Instant::now(),
        0,
        json!({
            "snapshots": [{
                "provider": "codex",
                "accountId": "default",
                "status": "ok",
                "updatedAt": now.timestamp_millis(),
                "windows": [{"label": "Session", "usedPercent": 100.0, "resetsAt": reset_ms}]
            }]
        }),
    ));
    let session = Session::driver_test_stub("codex-q", 80, 24);
    let instance = session.instance_id();
    let tab_id = session.tab_id.clone();
    fixture.actor.sessions.insert("codex-q".into(), session);
    fixture.actor.agent_presence.update_full(
        "codex-q",
        AgentPresence {
            agent_type: "codex".into(),
            state: AgentPresenceState::Working,
            state_started_at: now,
            updated_at: now,
            prompt: String::new(),
            tool_name: None,
            tool_input: None,
            last_assistant_message: None,
            interrupted: None,
            context: Default::default(),
            conversation_id: Some("c".into()),
        },
    );
    let store = fixture.actor.runtime_store.clone();
    store
        .create_bot_assignment(
            NewBotAssignment {
                id: "q-work".into(),
                bot_id: fixture.bot.clone(),
                chat_id: fixture.chat.clone(),
                title: Some("Quota test".into()),
                task: "Run".into(),
                project_id: "project".into(),
                workspace_id: "ws-q".into(),
                workspace_instance_id: "i".into(),
                workspace_name: "Main".into(),
                profile_id: "codex".into(),
                profile_name: "Codex".into(),
                agent_type: "codex".into(),
            },
            now,
        )
        .await
        .unwrap();
    store
        .advance_bot_assignment(
            "q-work",
            BotAssignmentEvent::Started {
                tab_id,
                session_id: "codex-q".into(),
                session_instance: instance,
            },
            now,
        )
        .await
        .unwrap();
    let item = store.bot_assignment("q-work").await.unwrap().unwrap();
    assert!(fixture
        .actor
        .detect_and_record_quota_pause(&item, Some("You've reached your quota limit."), now)
        .await
        .unwrap());
    let pause = store.bot_quota_pause("q-work").await.unwrap().unwrap();
    assert_eq!(pause.resets_at.unwrap().timestamp_millis(), reset_ms);
    assert_eq!(pause.reset_text.as_deref(), Some("from agent quota"));
}

#[tokio::test]
async fn quota_menu_on_row_one_is_detected_and_never_receives_enter() {
    let (mut fixture, mut typed) = setup_waking_worker("agy").await;
    let now = Utc::now();
    // Put the quota limit banner on row 1 and avoid "Upgrade to AI Ultra" below
    // so dropping row 1 would make the screen look like an ordinary menu.
    let menu = b"\x1b[2J\x1b[HYou've reached your quota limit. Resets in 2 minutes\r\n> Switch model\r\n  Exit\r\n";
    let mut raw = vec![b'x'; 20];
    raw.extend_from_slice(menu);

    hook(&mut fixture, "agy", NATIVE, "PreInvocation", "").await;
    {
        let session = fixture.actor.sessions.get_mut("recipient").unwrap();
        session.buffer = ScrollbackBuffer::new(menu.len() + 5, &raw);
    }
    assert!(fixture.actor.session_has_quota_menu("recipient"));
    assert!(!fixture.actor.session_screen_safe_to_resume("recipient"));

    let tail = fixture
        .actor
        .sessions
        .get("recipient")
        .unwrap()
        .exact_tail_bytes(65536);
    let rendered = render_terminal_screen(1, &tail, (80, 24)).unwrap();
    assert!(matches!(
        classify_screen(&rendered, &[]),
        ScreenDecision::DismissOnly { .. }
    ));

    hook(&mut fixture, "agy", NATIVE, "Stop", "").await;
    let store = fixture.actor.runtime_store.clone();
    let item = store.bot_assignment("assignment").await.unwrap().unwrap();
    let pause = store.bot_quota_pause("assignment").await.unwrap().unwrap();
    assert!(pause.menu_open);

    let message = store
        .post_bot_instruction("Lead", &item, "Continue now", None, now)
        .await
        .unwrap();
    fixture.actor.handle_room_tick(now).await;
    let stored_msg = store.room_message(&message.id).await.unwrap().unwrap();
    assert_eq!(stored_msg.delivery, Some(RoomDelivery::Queued));
    assert_eq!(stored_msg.problem.as_deref(), Some(QUOTA_MENU_WORKER));
    assert!(
        typed().is_none(),
        "must never send Enter into a row-one quota menu"
    );
}

fn cache_snapshot(
    provider: &str,
    used_percent: f64,
    updated_at: chrono::DateTime<Utc>,
) -> serde_json::Value {
    json!({
        "snapshots": [{
            "provider": provider,
            "accountId": "default",
            "status": "ok",
            "updatedAt": updated_at.timestamp_millis(),
            "windows": [{
                "label": "5 Hour",
                "usedPercent": used_percent,
                "resetsAt": (updated_at + Duration::hours(2)).timestamp_millis()
            }]
        }]
    })
}

async fn add_extra_worker(
    fixture: &mut Fixture,
    id: &str,
    session_id: &str,
    agent: &str,
    now: chrono::DateTime<Utc>,
) -> Box<dyn FnMut() -> Option<(Vec<u8>, Vec<u8>)>> {
    let mut session = Session::driver_test_stub(session_id, 80, 24);
    session.workspace_id = format!("ws-{id}");
    session.append_output(b"> ");
    let typed = session.capture_test_input();
    let instance = session.instance_id();
    let tab_id = session.tab_id.clone();
    fixture.actor.sessions.insert(session_id.into(), session);
    fixture.actor.agent_presence.update_full(
        session_id,
        AgentPresence {
            agent_type: agent.into(),
            state: AgentPresenceState::Done,
            state_started_at: now,
            updated_at: now,
            prompt: String::new(),
            tool_name: None,
            tool_input: None,
            last_assistant_message: None,
            interrupted: None,
            context: Default::default(),
            conversation_id: Some(format!("conv-{id}")),
        },
    );
    let store = fixture.actor.runtime_store.clone();
    let base_ws = store.find_workspace("workspace").await.unwrap().unwrap();
    store
        .upsert_workspace(Workspace {
            id: format!("ws-{id}"),
            instance_id: format!("wsi-{id}"),
            name: id.into(),
            path: base_ws.path,
            created_at: now,
            updated_at: now,
            ..base_ws
        })
        .await
        .unwrap();
    store
        .upsert_workspace_tab(WorkspaceTabRecord {
            id: tab_id.clone(),
            workspace_id: format!("ws-{id}"),
            kind: "terminal".into(),
            title: id.into(),
            created_at: now,
            updated_at: now,
            payload: json!({"terminalSessionId": session_id, "agentType": agent}),
        })
        .await
        .unwrap();
    store
        .create_bot_assignment(
            NewBotAssignment {
                id: id.into(),
                bot_id: fixture.bot.clone(),
                chat_id: fixture.chat.clone(),
                title: Some(id.into()),
                task: "Keep working".into(),
                project_id: "project".into(),
                workspace_id: format!("ws-{id}"),
                workspace_instance_id: format!("wsi-{id}"),
                workspace_name: "Main".into(),
                profile_id: agent.into(),
                profile_name: agent.into(),
                agent_type: agent.into(),
            },
            now,
        )
        .await
        .unwrap();
    store
        .advance_bot_assignment(
            id,
            BotAssignmentEvent::Started {
                tab_id,
                session_id: session_id.into(),
                session_instance: instance,
            },
            now,
        )
        .await
        .unwrap();
    typed
}

#[tokio::test]
async fn unknown_reset_time_resumes_when_actual_quota_recovers() {
    let (mut fixture, mut typed) = setup_waking_worker("codex").await;
    let now = Utc::now();
    hook(&mut fixture, "codex", NATIVE, "UserPromptSubmit", "").await;
    fixture
        .actor
        .sessions
        .get_mut("recipient")
        .unwrap()
        .append_output(b"You've reached your quota limit.");
    hook(&mut fixture, "codex", NATIVE, "Stop", "").await;
    let pause = fixture
        .actor
        .runtime_store
        .bot_quota_pause("assignment")
        .await
        .unwrap()
        .unwrap();
    assert!(pause.resets_at.is_none());

    // Newer quota reading shows available -> resumes without waiting for a reset timestamp.
    fixture.actor.agent_quota_cache = Some((
        Instant::now(),
        0,
        cache_snapshot("codex", 10.0, now + Duration::seconds(30)),
    ));
    fixture
        .actor
        .process_quota_pauses(now + Duration::seconds(35))
        .await;
    fixture
        .actor
        .handle_room_tick(now + Duration::seconds(35))
        .await;
    let (written, _) = typed().expect("must resume once quota reading recovers");
    assert!(String::from_utf8_lossy(&written).contains(RESUME_PROMPT));
}

#[tokio::test]
async fn early_quota_recovery_resumes_before_stated_reset_time() {
    let (mut fixture, mut typed) = setup_waking_worker("codex").await;
    let now = Utc::now();
    hook(&mut fixture, "codex", NATIVE, "UserPromptSubmit", "").await;
    fixture
        .actor
        .sessions
        .get_mut("recipient")
        .unwrap()
        .append_output(b"You've reached your quota limit. Try again in 2 hours");
    hook(&mut fixture, "codex", NATIVE, "Stop", "").await;
    let pause = fixture
        .actor
        .runtime_store
        .bot_quota_pause("assignment")
        .await
        .unwrap()
        .unwrap();
    assert!(pause.resets_at.unwrap() > now + Duration::hours(1));

    fixture.actor.agent_quota_cache = Some((
        Instant::now(),
        0,
        cache_snapshot("codex", 5.0, now + Duration::minutes(5)),
    ));
    fixture
        .actor
        .process_quota_pauses(now + Duration::minutes(6))
        .await;
    fixture
        .actor
        .handle_room_tick(now + Duration::minutes(6))
        .await;
    let (written, _) = typed().expect("must resume early when actual quota recovers");
    assert!(String::from_utf8_lossy(&written).contains(RESUME_PROMPT));
}

#[tokio::test]
async fn reset_time_reached_while_quota_still_exhausted_waits() {
    let (mut fixture, mut typed) = setup_waking_worker("codex").await;
    let now = Utc::now();
    hook(&mut fixture, "codex", NATIVE, "UserPromptSubmit", "").await;
    fixture
        .actor
        .sessions
        .get_mut("recipient")
        .unwrap()
        .append_output(b"You've reached your quota limit. Try again in 2 minutes");
    hook(&mut fixture, "codex", NATIVE, "Stop", "").await;
    let reset_at = fixture
        .actor
        .runtime_store
        .bot_quota_pause("assignment")
        .await
        .unwrap()
        .unwrap()
        .resets_at
        .unwrap();

    // Even after reset time arrives, reading still reports 100% used -> must NOT send.
    fixture.actor.agent_quota_cache = Some((
        Instant::now(),
        0,
        cache_snapshot("codex", 100.0, reset_at + Duration::seconds(10)),
    ));
    fixture
        .actor
        .process_quota_pauses(reset_at + Duration::seconds(15))
        .await;
    fixture
        .actor
        .handle_room_tick(reset_at + Duration::seconds(15))
        .await;
    assert!(
        typed().is_none(),
        "must wait while quota is still exhausted"
    );
}

#[tokio::test]
async fn unverified_reopened_terminal_notifies_without_sending() {
    let (mut fixture, _old_typed) = setup_waking_worker("codex").await;
    let now = Utc::now();
    hook(&mut fixture, "codex", NATIVE, "UserPromptSubmit", "").await;
    fixture
        .actor
        .sessions
        .get_mut("recipient")
        .unwrap()
        .append_output(b"You've reached your quota limit. Try again in 1 minute");
    hook(&mut fixture, "codex", NATIVE, "Stop", "").await;

    // Replace the live session with a different conversation on a new instance.
    let mut replacement = Session::driver_test_stub("recipient", 80, 24);
    let mut new_typed = replacement.capture_test_input();
    fixture
        .actor
        .sessions
        .insert("recipient".into(), replacement);
    fixture.actor.agent_presence.update_full(
        "recipient",
        AgentPresence {
            agent_type: "codex".into(),
            state: AgentPresenceState::Done,
            state_started_at: now,
            updated_at: now,
            prompt: String::new(),
            tool_name: None,
            tool_input: None,
            last_assistant_message: None,
            interrupted: None,
            context: Default::default(),
            conversation_id: Some("different-conversation".into()),
        },
    );
    fixture
        .actor
        .process_quota_pauses(now + Duration::minutes(5))
        .await;
    fixture
        .actor
        .handle_room_tick(now + Duration::minutes(5))
        .await;
    assert!(
        new_typed().is_none(),
        "must never send into an unverified/different conversation"
    );
    let pause = fixture
        .actor
        .runtime_store
        .bot_quota_pause("assignment")
        .await
        .unwrap()
        .unwrap();
    assert!(pause.unverified_notified_at.is_some());
}

#[tokio::test]
async fn closed_tab_reopens_same_conversation_or_notifies_when_unavailable() {
    let (mut fixture, _) = setup_waking_worker("codex").await;
    let now = Utc::now();
    hook(&mut fixture, "codex", NATIVE, "UserPromptSubmit", "").await;
    fixture
        .actor
        .sessions
        .get_mut("recipient")
        .unwrap()
        .append_output(b"You've reached your quota limit. Try again in 1 minute");
    hook(&mut fixture, "codex", NATIVE, "Stop", "").await;

    // Remove the live session without a recoverable closed tab snapshot -> notifies lead once.
    fixture.actor.sessions.remove("recipient");
    fixture
        .actor
        .process_quota_pauses(now + Duration::minutes(5))
        .await;
    let pause = fixture
        .actor
        .runtime_store
        .bot_quota_pause("assignment")
        .await
        .unwrap()
        .unwrap();
    assert!(pause.unverified_notified_at.is_some());
    assert!(pause.resumed_at.is_none());
}

#[tokio::test]
async fn staggers_same_account_resumes_by_30s_and_halts_on_repause() {
    let (mut fixture, _) = setup_waking_worker("codex").await;
    let now = Utc::now();
    let mut typed_a = add_extra_worker(&mut fixture, "worker-a", "sess-a", "codex", now).await;
    let mut typed_b = add_extra_worker(&mut fixture, "worker-b", "sess-b", "codex", now).await;
    let store = fixture.actor.runtime_store.clone();
    let item_a = store.bot_assignment("worker-a").await.unwrap().unwrap();
    let item_b = store.bot_assignment("worker-b").await.unwrap().unwrap();
    fixture
        .actor
        .detect_and_record_quota_pause(
            &item_a,
            Some("You've reached your quota limit. Try again in 1 minute"),
            now,
        )
        .await
        .unwrap();
    fixture
        .actor
        .detect_and_record_quota_pause(
            &item_b,
            Some("You've reached your quota limit. Try again in 1 minute"),
            now + Duration::seconds(5),
        )
        .await
        .unwrap();

    let t_due = now + Duration::minutes(2);
    fixture.actor.agent_quota_cache = Some((
        Instant::now(),
        0,
        cache_snapshot("codex", 10.0, t_due - Duration::seconds(1)),
    ));
    fixture.actor.process_quota_pauses(t_due).await;
    fixture.actor.handle_room_tick(t_due).await;
    assert!(typed_a().is_some(), "earlier worker must resume first");
    assert!(typed_b().is_none(), "second worker must wait >= 30s");

    // Before 30s elapses, second worker still waits.
    fixture
        .actor
        .process_quota_pauses(t_due + Duration::seconds(20))
        .await;
    fixture
        .actor
        .handle_room_tick(t_due + Duration::seconds(20))
        .await;
    assert!(typed_b().is_none());

    // Worker A pauses again for quota -> halts worker B even after 30s.
    let item_a = store.bot_assignment("worker-a").await.unwrap().unwrap();
    fixture
        .actor
        .detect_and_record_quota_pause(
            &item_a,
            Some("You've reached your quota limit. Try again in 10 minutes"),
            t_due + Duration::seconds(25),
        )
        .await
        .unwrap();
    fixture
        .actor
        .process_quota_pauses(t_due + Duration::seconds(40))
        .await;
    fixture
        .actor
        .handle_room_tick(t_due + Duration::seconds(40))
        .await;
    assert!(
        typed_b().is_none(),
        "second worker must stay halted after first pauses again"
    );
}

#[tokio::test]
async fn three_consecutive_auto_resumes_then_repause_notifies_instead_of_retrying() {
    let (mut fixture, mut typed) = setup_waking_worker("codex").await;
    let now = Utc::now();
    let store = fixture.actor.runtime_store.clone();
    hook(&mut fixture, "codex", NATIVE, "UserPromptSubmit", "").await;
    fixture
        .actor
        .sessions
        .get_mut("recipient")
        .unwrap()
        .append_output(b"You've reached your quota limit. Try again in 1 minute");
    hook(&mut fixture, "codex", NATIVE, "Stop", "").await;

    for attempt in 1..=3 {
        let t = now + Duration::minutes(attempt * 5);
        fixture.actor.agent_quota_cache = Some((
            Instant::now(),
            0,
            cache_snapshot("codex", 10.0, t - Duration::seconds(1)),
        ));
        fixture.actor.process_quota_pauses(t).await;
        fixture.actor.handle_room_tick(t).await;
        assert!(typed().is_some(), "attempt {attempt} should resume");
        let _ = typed();
        // Stub PTY does not emit async write-completion; settle the delivery
        // permit and message row before simulating the next pause.
        fixture
            .actor
            .agent_presence
            .revoke_management_input("recipient");
        fixture
            .actor
            .orchestration_delivery_in_flight
            .remove("recipient");
        sqlx::query("UPDATE roomMessages SET delivery='sent' WHERE delivery='sending'")
            .execute(store.pool())
            .await
            .unwrap();
        let item = store.bot_assignment("assignment").await.unwrap().unwrap();
        fixture
            .actor
            .detect_and_record_quota_pause(
                &item,
                Some("You've reached your quota limit. Try again in 1 minute"),
                t + Duration::seconds(10),
            )
            .await
            .unwrap();
    }

    let pause = store.bot_quota_pause("assignment").await.unwrap().unwrap();
    assert_eq!(pause.consecutive_auto_resumes, 3);
    assert!(pause.limit_reached_at.is_some());

    let t4 = now + Duration::minutes(30);
    fixture.actor.agent_quota_cache = Some((
        Instant::now(),
        0,
        cache_snapshot("codex", 0.0, t4 - Duration::seconds(1)),
    ));
    fixture.actor.process_quota_pauses(t4).await;
    fixture.actor.handle_room_tick(t4).await;
    assert!(typed().is_none(), "must not auto-resume a fourth time");
    wake_ticks(&mut fixture, t4).await;
    let notices = told_messages(&fixture);
    assert!(
        notices.iter().any(|text| text.contains("3 times in a row")),
        "notices={notices:?}"
    );
}

#[tokio::test]
async fn paid_menu_with_explicit_esc_sends_only_esc_once() {
    let (mut fixture, mut typed) = setup_waking_worker("agy").await;
    let menu = "You've reached your Google AI Pro quota limit. Try again in 1 minute\r\n\r\n> Upgrade to AI Ultra\r\n  Wait for reset\r\nEsc to dismiss";
    hook(&mut fixture, "agy", NATIVE, "PreInvocation", "").await;
    fixture
        .actor
        .sessions
        .get_mut("recipient")
        .unwrap()
        .append_output(menu.as_bytes());
    hook(&mut fixture, "agy", NATIVE, "Stop", "").await;

    let reset_at = fixture
        .actor
        .runtime_store
        .bot_quota_pause("assignment")
        .await
        .unwrap()
        .unwrap()
        .resets_at
        .unwrap();
    fixture.actor.process_quota_pauses(reset_at).await;
    let (bytes, _) = typed().expect("explicit Esc menu should receive Esc");
    assert_eq!(bytes, b"\x1b", "must send only Esc, never Enter or arrows");

    // Second tick while menu is still open must NOT send Esc again; it notifies lead.
    fixture
        .actor
        .process_quota_pauses(reset_at + Duration::seconds(20))
        .await;
    assert!(typed().is_none(), "must attempt Esc at most once");
    wake_ticks(&mut fixture, reset_at + Duration::seconds(20)).await;
    assert!(told_messages(&fixture)
        .iter()
        .any(|text| text.contains("quota menu is still open")));
}

#[tokio::test]
async fn user_continuing_in_terminal_clears_pause_and_resets_streak() {
    let (mut fixture, mut typed) = setup_waking_worker("codex").await;
    let now = Utc::now();
    hook(&mut fixture, "codex", NATIVE, "UserPromptSubmit", "").await;
    fixture
        .actor
        .sessions
        .get_mut("recipient")
        .unwrap()
        .append_output(b"You've reached your quota limit. Try again in 1 minute");
    hook(&mut fixture, "codex", NATIVE, "Stop", "").await;

    // User continues directly in the Terminal.
    hook(&mut fixture, "codex", NATIVE, "UserPromptSubmit", "").await;
    assert!(fixture
        .actor
        .runtime_store
        .bot_quota_pause("assignment")
        .await
        .unwrap()
        .is_none());
    fixture
        .actor
        .process_quota_pauses(now + Duration::minutes(10))
        .await;
    assert!(typed().is_none());
}

#[tokio::test]
async fn auto_resume_setting_off_only_notifies_and_never_sends() {
    let (mut fixture, mut typed) = setup_waking_worker("codex").await;
    let now = Utc::now();
    fixture
        .actor
        .runtime_store
        .set_bot_quota_auto_resume(false)
        .await
        .unwrap();
    hook(&mut fixture, "codex", NATIVE, "UserPromptSubmit", "").await;
    fixture
        .actor
        .sessions
        .get_mut("recipient")
        .unwrap()
        .append_output(b"You've reached your quota limit. Try again in 1 minute");
    hook(&mut fixture, "codex", NATIVE, "Stop", "").await;
    fixture.actor.agent_quota_cache = Some((
        Instant::now(),
        0,
        cache_snapshot("codex", 0.0, now + Duration::minutes(2)),
    ));
    fixture
        .actor
        .process_quota_pauses(now + Duration::minutes(5))
        .await;
    fixture
        .actor
        .handle_room_tick(now + Duration::minutes(5))
        .await;
    assert!(typed().is_none(), "setting off must never auto-resume");
    wake_ticks(&mut fixture, now + Duration::minutes(5)).await;
    assert!(told_messages(&fixture)
        .iter()
        .any(|text| text.contains("turned off in settings")));
}

#[tokio::test]
async fn a_queued_room_message_does_not_block_auto_resume() {
    let (mut fixture, mut typed) = setup_waking_worker("codex").await;
    let now = Utc::now();
    hook(&mut fixture, "codex", NATIVE, "UserPromptSubmit", "").await;
    fixture
        .actor
        .sessions
        .get_mut("recipient")
        .unwrap()
        .append_output(b"You've reached your quota limit. Try again in 1 minute");
    hook(&mut fixture, "codex", NATIVE, "Stop", "").await;

    let store = fixture.actor.runtime_store.clone();
    let item = store.bot_assignment("assignment").await.unwrap().unwrap();
    store
        .post_bot_instruction("Lead", &item, "Queued manual message", None, now)
        .await
        .unwrap();
    fixture.actor.agent_quota_cache = Some((
        Instant::now(),
        0,
        cache_snapshot("codex", 0.0, now + Duration::minutes(2)),
    ));
    fixture
        .actor
        .process_quota_pauses(now + Duration::minutes(5))
        .await;
    let pause = store.bot_quota_pause("assignment").await.unwrap().unwrap();
    assert!(pause.resumed_at.is_some());
    assert!(pause.resume_message_id.is_some());
}

#[tokio::test]
async fn overview_board_and_room_agents_expose_open_quota_pause() {
    let (mut fixture, _) = setup_waking_worker("codex").await;
    hook(&mut fixture, "codex", NATIVE, "UserPromptSubmit", "").await;
    fixture
        .actor
        .sessions
        .get_mut("recipient")
        .unwrap()
        .append_output(b"You've reached your quota limit. Try again in 15 minutes");
    hook(&mut fixture, "codex", NATIVE, "Stop", "").await;

    let board = fixture.actor.room_board(None).await.unwrap();
    let card = board["assignments"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == "assignment")
        .unwrap();
    assert_eq!(card["quotaPause"]["kind"], "quotaExhausted");
    assert!(card["quotaPause"]["resetsAt"].is_string());

    let agents = fixture.actor.room_agents().await.unwrap();
    let agent = agents["agents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["assignmentId"] == "assignment")
        .unwrap();
    assert_eq!(agent["quotaPause"]["kind"], "quotaExhausted");
    assert!(agent["quotaPause"]["resetsAt"].is_string());
}

#[tokio::test]
async fn readable_provider_with_unreadable_quota_resumes_at_reset_and_waits_without_reset() {
    // Case 1: agy supports quota lookup, lookup failed (cache missing/error),
    // haltedAt is set from a previous wave, resetsAt is known and has passed -> sends once.
    let (mut fixture, mut typed) = setup_waking_worker("agy").await;
    let now = Utc::now();
    let store = fixture.actor.runtime_store.clone();
    store
        .record_quota_account_resume("agy", "default", "earlier", now - Duration::minutes(5))
        .await
        .unwrap();
    hook(&mut fixture, "agy", NATIVE, "PreInvocation", "").await;
    fixture
        .actor
        .sessions
        .get_mut("recipient")
        .unwrap()
        .append_output(b"You've reached your quota limit. Try again in 2 minutes");
    hook(&mut fixture, "agy", NATIVE, "Stop", "").await;
    let reset_at = store
        .bot_quota_pause("assignment")
        .await
        .unwrap()
        .unwrap()
        .resets_at
        .unwrap();
    fixture.actor.agent_quota_cache = Some((
        Instant::now(),
        0,
        json!({
            "snapshots": [{
                "provider": "agy",
                "accountId": "default",
                "status": "error",
                "error": "login expired",
                "updatedAt": (reset_at + Duration::seconds(5)).timestamp_millis()
            }]
        }),
    ));
    fixture
        .actor
        .process_quota_pauses(reset_at + Duration::seconds(10))
        .await;
    fixture
        .actor
        .handle_room_tick(reset_at + Duration::seconds(10))
        .await;
    let (written, _) = typed().expect("must clear halt and resume once resetsAt passes");
    assert!(String::from_utf8_lossy(&written).contains(RESUME_PROMPT));
    let _ = typed();
    assert!(store
        .bot_quota_account_state("agy", "default")
        .await
        .unwrap()
        .unwrap()
        .halted_at
        .is_none());

    // Case 2: same unreadable quota on a readable provider, but NO resetsAt -> stays halted.
    let (mut fixture2, mut typed2) = setup_waking_worker("agy").await;
    let store2 = fixture2.actor.runtime_store.clone();
    store2
        .record_quota_account_resume("agy", "default", "earlier", now - Duration::minutes(5))
        .await
        .unwrap();
    hook(&mut fixture2, "agy", NATIVE, "PreInvocation", "").await;
    fixture2
        .actor
        .sessions
        .get_mut("recipient")
        .unwrap()
        .append_output(b"You've reached your quota limit.");
    hook(&mut fixture2, "agy", NATIVE, "Stop", "").await;
    fixture2.actor.agent_quota_cache = Some((
        Instant::now(),
        0,
        json!({
            "snapshots": [{
                "provider": "agy",
                "accountId": "default",
                "status": "error",
                "error": "login expired",
                "updatedAt": (now + Duration::hours(1)).timestamp_millis()
            }]
        }),
    ));
    fixture2
        .actor
        .process_quota_pauses(now + Duration::hours(2))
        .await;
    fixture2
        .actor
        .handle_room_tick(now + Duration::hours(2))
        .await;
    assert!(
        typed2().is_none(),
        "must not resume when quota is unreadable and resetsAt is unknown"
    );
    assert!(store2
        .bot_quota_account_state("agy", "default")
        .await
        .unwrap()
        .unwrap()
        .halted_at
        .is_some());
}

#[tokio::test]
async fn pre_reset_exhausted_reading_does_not_block_forever_after_reset_time() {
    let (mut fixture, mut typed) = setup_waking_worker("codex").await;
    hook(&mut fixture, "codex", NATIVE, "UserPromptSubmit", "").await;
    fixture
        .actor
        .sessions
        .get_mut("recipient")
        .unwrap()
        .append_output(b"You've reached your quota limit. Try again in 2 minutes");
    hook(&mut fixture, "codex", NATIVE, "Stop", "").await;
    let reset_at = fixture
        .actor
        .runtime_store
        .bot_quota_pause("assignment")
        .await
        .unwrap()
        .unwrap()
        .resets_at
        .unwrap();

    // Cached snapshot is still 100% used, but fetched BEFORE resetsAt.
    fixture.actor.agent_quota_cache = Some((
        Instant::now(),
        0,
        cache_snapshot("codex", 100.0, reset_at - Duration::seconds(30)),
    ));
    fixture
        .actor
        .process_quota_pauses(reset_at + Duration::seconds(10))
        .await;
    fixture
        .actor
        .handle_room_tick(reset_at + Duration::seconds(10))
        .await;
    let (written, _) = typed().expect("pre-reset exhausted reading must expire after resetsAt");
    assert!(String::from_utf8_lossy(&written).contains(RESUME_PROMPT));
}

#[tokio::test]
async fn a_halt_left_by_a_closed_pause_does_not_hold_the_others() {
    let (mut fixture, mut typed) = setup_waking_worker("codex").await;
    let now = Utc::now();
    hook(&mut fixture, "codex", NATIVE, "UserPromptSubmit", "").await;
    fixture
        .actor
        .sessions
        .get_mut("recipient")
        .unwrap()
        .append_output(b"You've reached your quota limit. Try again in 1 minute");
    hook(&mut fixture, "codex", NATIVE, "Stop", "").await;
    let store = fixture.actor.runtime_store.clone();
    store
        .halt_quota_account_resumes("codex", "default", "gone", now + Duration::hours(1))
        .await
        .unwrap();

    fixture
        .actor
        .process_quota_pauses(now + Duration::hours(2))
        .await;
    fixture
        .actor
        .handle_room_tick(now + Duration::hours(2))
        .await;
    let (written, _) = typed().expect("must resume once the halting pause is gone");
    assert!(String::from_utf8_lossy(&written).contains(RESUME_PROMPT));
}

#[tokio::test]
async fn recovered_quota_resumes_the_original_agent_instead_of_handing_over() {
    let (mut fixture, mut typed) = setup_waking_worker("codex").await;
    let now = Utc::now();
    hook(&mut fixture, "codex", NATIVE, "UserPromptSubmit", "").await;
    fixture
        .actor
        .sessions
        .get_mut("recipient")
        .unwrap()
        .append_output(b"You've reached your quota limit. Try again in 5 hours");
    hook(&mut fixture, "codex", NATIVE, "Stop", "").await;
    fixture.actor.agent_quota_cache = Some((
        Instant::now(),
        0,
        cache_snapshot("codex", 5.0, now + Duration::minutes(5)),
    ));
    fixture
        .actor
        .process_quota_pauses(now + Duration::minutes(6))
        .await;
    fixture
        .actor
        .handle_room_tick(now + Duration::minutes(6))
        .await;
    let (written, _) = typed().expect("must resume the original Agent");
    assert!(String::from_utf8_lossy(&written).contains(RESUME_PROMPT));
    assert!(fixture
        .actor
        .runtime_store
        .quota_handover_of("assignment")
        .await
        .unwrap()
        .is_none());
}

/// A worker stopped by quota, whose reset is `wait` away.
async fn stopped_for(wait: &str) -> (Fixture, Box<dyn FnMut() -> Option<(Vec<u8>, Vec<u8>)>>) {
    let (mut fixture, typed) = setup_waking_worker("codex").await;
    hook(&mut fixture, "codex", NATIVE, "UserPromptSubmit", "").await;
    let screen = format!("You've reached your quota limit. Try again in {wait}");
    fixture
        .actor
        .sessions
        .get_mut("recipient")
        .unwrap()
        .append_output(screen.as_bytes());
    hook(&mut fixture, "codex", NATIVE, "Stop", "").await;
    (fixture, typed)
}

#[tokio::test]
async fn the_paused_process_needs_no_conversation_proof() {
    let (mut fixture, mut typed) = stopped_for("1 minute").await;
    let mut presence = fixture
        .actor
        .agent_presence
        .get("recipient")
        .unwrap()
        .clone();
    presence.conversation_id = None;
    fixture
        .actor
        .agent_presence
        .update_full("recipient", presence);
    let later = Utc::now() + Duration::minutes(5);
    fixture.actor.process_quota_pauses(later).await;
    fixture.actor.handle_room_tick(later).await;
    assert!(typed().is_some());
}

#[tokio::test]
async fn a_terminal_that_never_takes_the_resume_is_told_to_the_lead() {
    let (mut fixture, mut typed) = stopped_for("1 minute").await;
    let mut presence = fixture
        .actor
        .agent_presence
        .get("recipient")
        .unwrap()
        .clone();
    presence.state = AgentPresenceState::Waiting;
    fixture
        .actor
        .agent_presence
        .update_full("recipient", presence);
    fixture
        .actor
        .process_quota_pauses(Utc::now() + Duration::hours(2))
        .await;
    let pause = fixture
        .actor
        .runtime_store
        .bot_quota_pause("assignment")
        .await
        .unwrap()
        .unwrap();
    assert!(pause.unverified_notified_at.is_some());
    assert!(typed().is_none());
}

#[tokio::test]
async fn work_that_cannot_be_handed_over_still_resumes_after_the_reset() {
    let (mut fixture, mut typed) = stopped_for("5 hours").await;
    let now = Utc::now();
    fixture.actor.process_quota_pauses(now).await;
    let store = fixture.actor.runtime_store.clone();
    let pause = store.bot_quota_pause("assignment").await.unwrap().unwrap();
    assert!(pause.handover_notified_at.is_some());
    let later = now + Duration::hours(6);
    fixture.actor.process_quota_pauses(later).await;
    fixture.actor.handle_room_tick(later).await;
    assert!(typed().is_some());
}
