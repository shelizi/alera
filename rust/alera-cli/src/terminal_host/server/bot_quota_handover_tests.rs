use super::super::bot_wake_queue_tests::{sent, tick};
use super::super::bot_worker_dispatch_tests::Fixture;
use super::super::bot_worker_tracking_tests::{hook, working};
use super::{build_handover_prompt, quota_handover_should_trigger, quota_wake_detail};
use crate::terminal_host::orchestration::agent_presence::AgentPresenceState;
use alera_core::runtime::{
    BotAssignmentEvent, BotQuotaPause, BotQuotaPauseKind, BotWakeCause, NewQuotaHandover,
    QuotaHandoverMode, DEFAULT_QUOTA_HANDOVER_AFTER_MINUTES, MAX_CONSECUTIVE_AUTO_RESUMES,
    UNKNOWN_RESET_HANDOVER_AFTER_MINUTES,
};
use chrono::{DateTime, Duration, Utc};
use serde_json::json;

const NATIVE: &str = "550e8400-e29b-41d4-a716-446655440099";

async fn setup_worker(agent: &str) -> (Fixture, Box<dyn FnMut() -> Option<(Vec<u8>, Vec<u8>)>>) {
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
    let typed = fixture
        .actor
        .sessions
        .get_mut("recipient")
        .unwrap()
        .capture_test_input();
    (fixture, typed)
}

fn pause_fixture(
    kind: BotQuotaPauseKind,
    resets_at: Option<DateTime<Utc>>,
    stopped_at: DateTime<Utc>,
) -> BotQuotaPause {
    BotQuotaPause {
        assignment_id: "assignment".into(),
        bot_id: "bot".into(),
        chat_id: "chat".into(),
        kind,
        reason: "quota limit".into(),
        resets_at,
        reset_text: None,
        menu_open: false,
        pause_epoch: 1,
        menu_notified_at: None,
        resumed_at: None,
        resume_message_id: None,
        session_id: Some("recipient".into()),
        session_instance: Some(1),
        tab_id: None,
        conversation_id: None,
        account_key: Some("default".into()),
        consecutive_auto_resumes: 0,
        limit_reached_at: None,
        menu_dismiss_epoch: None,
        unverified_notified_at: None,
        handover_notified_at: None,
        stopped_at,
        updated_at: stopped_at,
    }
}

#[test]
fn handover_threshold_before_after_and_unknown_reset() {
    let now = Utc::now();
    let within = pause_fixture(
        BotQuotaPauseKind::QuotaExhausted,
        Some(now + Duration::minutes(DEFAULT_QUOTA_HANDOVER_AFTER_MINUTES)),
        now,
    );
    let beyond = pause_fixture(
        BotQuotaPauseKind::QuotaExhausted,
        Some(now + Duration::minutes(DEFAULT_QUOTA_HANDOVER_AFTER_MINUTES + 1)),
        now,
    );
    assert!(!quota_handover_should_trigger(
        &within,
        QuotaHandoverMode::Auto,
        DEFAULT_QUOTA_HANDOVER_AFTER_MINUTES,
        now
    ));
    assert!(quota_handover_should_trigger(
        &beyond,
        QuotaHandoverMode::Auto,
        DEFAULT_QUOTA_HANDOVER_AFTER_MINUTES,
        now
    ));
    assert!(!quota_handover_should_trigger(
        &beyond,
        QuotaHandoverMode::Off,
        DEFAULT_QUOTA_HANDOVER_AFTER_MINUTES,
        now
    ));

    let unknown_early = pause_fixture(
        BotQuotaPauseKind::QuotaExhausted,
        None,
        now - Duration::minutes(UNKNOWN_RESET_HANDOVER_AFTER_MINUTES - 1),
    );
    let unknown_due = pause_fixture(
        BotQuotaPauseKind::QuotaExhausted,
        None,
        now - Duration::minutes(UNKNOWN_RESET_HANDOVER_AFTER_MINUTES),
    );
    assert!(!quota_handover_should_trigger(
        &unknown_early,
        QuotaHandoverMode::Auto,
        DEFAULT_QUOTA_HANDOVER_AFTER_MINUTES,
        now
    ));
    assert!(quota_handover_should_trigger(
        &unknown_due,
        QuotaHandoverMode::Auto,
        DEFAULT_QUOTA_HANDOVER_AFTER_MINUTES,
        now
    ));
}

#[test]
fn rate_limited_waits_until_three_retry_cap_hit() {
    let now = Utc::now();
    let mut pause = pause_fixture(
        BotQuotaPauseKind::RateLimited,
        Some(now + Duration::hours(5)),
        now - Duration::hours(2),
    );
    assert!(!quota_handover_should_trigger(
        &pause,
        QuotaHandoverMode::Auto,
        DEFAULT_QUOTA_HANDOVER_AFTER_MINUTES,
        now
    ));

    pause.consecutive_auto_resumes = MAX_CONSECUTIVE_AUTO_RESUMES;
    assert!(quota_handover_should_trigger(
        &pause,
        QuotaHandoverMode::Auto,
        DEFAULT_QUOTA_HANDOVER_AFTER_MINUTES,
        now
    ));

    pause.consecutive_auto_resumes = 0;
    pause.limit_reached_at = Some(now);
    assert!(quota_handover_should_trigger(
        &pause,
        QuotaHandoverMode::Auto,
        DEFAULT_QUOTA_HANDOVER_AFTER_MINUTES,
        now
    ));
}

#[tokio::test]
async fn handover_prompt_preserves_uncommitted_files_and_context() {
    let (fixture, _typed) = setup_worker("codex").await;
    let item = fixture
        .actor
        .runtime_store
        .bot_assignment("assignment")
        .await
        .unwrap()
        .unwrap();
    let prompt = build_handover_prompt(
        &item,
        &["Keep API additive".into()],
        Some("Finished store layer"),
        "Branch: feat/quota-resume-1.40\nUncommitted files:\n- [modified] src/main.rs\n",
    );
    assert!(prompt.contains("without reverting, committing, or discarding any uncommitted changes"));
    assert!(prompt.contains(&item.task));
    assert!(prompt.contains("Keep API additive"));
    assert!(prompt.contains("UNVERIFIED"));
    assert!(prompt.contains("Finished store layer"));
    assert!(prompt.contains("- [modified] src/main.rs"));
}

#[tokio::test]
async fn no_candidate_notifies_once_and_waits_for_original() {
    let (mut fixture, mut typed) = setup_worker("agy").await;
    let now = Utc::now();
    hook(&mut fixture, "agy", NATIVE, "PreInvocation", "").await;
    fixture
        .actor
        .sessions
        .get_mut("recipient")
        .unwrap()
        .append_output(b"You've reached your quota limit. Try again in 3 hours");
    hook(&mut fixture, "agy", NATIVE, "Stop", "").await;

    let store = fixture.actor.runtime_store.clone();
    // Empty dispatchOrder leaves no replacement candidate.
    fixture.actor.process_quota_pauses(now).await;
    let pause = store.bot_quota_pause("assignment").await.unwrap().unwrap();
    assert!(pause.resumed_at.is_none());
    assert!(store
        .quota_handover_of("assignment")
        .await
        .unwrap()
        .is_none());
    assert!(pause.handover_notified_at.is_some());
    assert!(typed().is_none());

    let detail = quota_wake_detail(&pause, false, true, None);
    assert!(detail.contains("did not auto-hand over"), "{detail}");

    // Second tick must not re-notify or spawn a replacement.
    let notified_at = pause.handover_notified_at;
    fixture
        .actor
        .process_quota_pauses(now + Duration::minutes(1))
        .await;
    let after = store.bot_quota_pause("assignment").await.unwrap().unwrap();
    assert_eq!(after.handover_notified_at, notified_at);
    assert!(typed().is_none());
}

#[tokio::test]
async fn original_agent_busy_defers_handover() {
    let (mut fixture, _typed) = setup_worker("agy").await;
    let now = Utc::now();
    hook(&mut fixture, "agy", NATIVE, "PreInvocation", "").await;
    fixture
        .actor
        .sessions
        .get_mut("recipient")
        .unwrap()
        .append_output(b"You've reached your quota limit. Try again in 3 hours");
    hook(&mut fixture, "agy", NATIVE, "Stop", "").await;

    let store = fixture.actor.runtime_store.clone();
    let item = store.bot_assignment("assignment").await.unwrap().unwrap();
    let pause = store.bot_quota_pause("assignment").await.unwrap().unwrap();
    // Simulate original Agent still working in its live session.
    let mut presence = fixture
        .actor
        .agent_presence
        .get("recipient")
        .unwrap()
        .clone();
    presence.state = AgentPresenceState::Working;
    fixture
        .actor
        .agent_presence
        .update_full("recipient", presence);

    let moved = fixture
        .actor
        .try_quota_handover(&item, &pause, QuotaHandoverMode::Auto, now)
        .await
        .unwrap();
    assert!(!moved);
    let after = store.bot_quota_pause("assignment").await.unwrap().unwrap();
    assert!(after.handover_notified_at.is_none());

    // Busy for too long is the lead's to look at.
    let moved = fixture
        .actor
        .try_quota_handover(
            &item,
            &after,
            QuotaHandoverMode::Auto,
            now + Duration::minutes(31),
        )
        .await
        .unwrap();
    assert!(!moved);
    let after = store.bot_quota_pause("assignment").await.unwrap().unwrap();
    assert!(after.handover_notified_at.is_some());
}

#[tokio::test]
async fn user_named_and_ask_lead_notify_once_without_auto_handover() {
    for (mode, user_named) in [
        (QuotaHandoverMode::AskLead, false),
        (QuotaHandoverMode::Auto, true),
    ] {
        let (mut fixture, mut typed) = setup_worker("agy").await;
        let now = Utc::now();
        let store = fixture.actor.runtime_store.clone();
        store
            .set_bot_assignment_dispatch_meta("assignment", user_named, None)
            .await
            .unwrap();
        hook(&mut fixture, "agy", NATIVE, "PreInvocation", "").await;
        fixture
            .actor
            .sessions
            .get_mut("recipient")
            .unwrap()
            .append_output(b"You've reached your quota limit. Try again in 3 hours");
        hook(&mut fixture, "agy", NATIVE, "Stop", "").await;

        let item = store.bot_assignment("assignment").await.unwrap().unwrap();
        let pause = store.bot_quota_pause("assignment").await.unwrap().unwrap();
        let moved = fixture
            .actor
            .try_quota_handover(&item, &pause, mode, now)
            .await
            .unwrap();
        assert!(!moved);
        let after = store.bot_quota_pause("assignment").await.unwrap().unwrap();
        assert!(after.handover_notified_at.is_some());
        assert!(typed().is_none());
    }
}

#[tokio::test]
async fn interrupted_handover_on_restart_notifies_once_and_never_resumes_old_agent() {
    let (mut fixture, mut typed) = setup_worker("agy").await;
    let now = Utc::now();
    hook(&mut fixture, "agy", NATIVE, "PreInvocation", "").await;
    fixture
        .actor
        .sessions
        .get_mut("recipient")
        .unwrap()
        .append_output(b"You've reached your quota limit. Try again in 3 hours");
    hook(&mut fixture, "agy", NATIVE, "Stop", "").await;

    let store = fixture.actor.runtime_store.clone();
    store
        .begin_quota_handover(
            NewQuotaHandover {
                old_assignment_id: "assignment".into(),
                new_assignment_id: "replacement".into(),
                new_task: "Continue".into(),
                profile_id: "claude".into(),
                profile_name: "Claude".into(),
                agent_type: "claude".into(),
                work_type: None,
            },
            now,
        )
        .await
        .unwrap()
        .unwrap();

    // Repeated restarts must settle safely without spawning another worker or resuming old.
    fixture
        .actor
        .settle_interrupted_quota_handovers(now + Duration::minutes(1))
        .await
        .unwrap();
    fixture
        .actor
        .settle_interrupted_quota_handovers(now + Duration::minutes(2))
        .await
        .unwrap();
    fixture
        .actor
        .process_quota_pauses(now + Duration::hours(5))
        .await;
    fixture
        .actor
        .handle_room_tick(now + Duration::hours(5))
        .await;
    assert!(typed().is_none());
    assert!(store.open_bot_quota_pauses().await.unwrap().is_empty());

    for seconds in [0, 11, 14] {
        tick(
            &mut fixture,
            now + Duration::minutes(3) + Duration::seconds(seconds),
        )
        .await;
    }
    let notices: Vec<String> = sent(&fixture)
        .into_iter()
        .filter_map(|e| e["text"].as_str().map(str::to_owned))
        .collect();
    assert!(
        notices.iter().any(|n| n.contains("handed over to Claude")),
        "{notices:?}"
    );
    assert_eq!(
        notices
            .iter()
            .filter(|n| n.contains("handed over to Claude"))
            .count(),
        1,
        "{notices:?}"
    );
    let handover = store
        .quota_handover_of("assignment")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(handover.state, "done");
    let _ = BotWakeCause::QuotaPaused;
}

#[tokio::test]
async fn handover_settings_rpc_validates_persists_and_exposes_room_fields() {
    let (mut fixture, _typed) = setup_worker("agy").await;
    assert!(fixture
        .actor
        .handle_room_request("managementAgent.setBotQuotaHandover", &json!({}))
        .await
        .is_err());
    assert!(fixture
        .actor
        .handle_room_request(
            "managementAgent.setBotQuotaHandover",
            &json!({"afterMinutes": 0})
        )
        .await
        .is_err());
    assert!(fixture
        .actor
        .handle_room_request(
            "managementAgent.setBotQuotaHandover",
            &json!({"afterMinutes": 1441})
        )
        .await
        .is_err());

    let saved = fixture
        .actor
        .handle_room_request(
            "managementAgent.setBotQuotaHandover",
            &json!({"mode": "askLead", "afterMinutes": 90}),
        )
        .await
        .unwrap();
    assert_eq!(saved["saved"], true);

    let room = fixture
        .actor
        .handle_room_request("managementAgent.rooms", &json!({}))
        .await
        .unwrap();
    assert_eq!(room["room"]["quotaHandover"], "askLead");
    assert_eq!(room["room"]["quotaHandoverAfterMinutes"], 90);
    assert!(room["room"]["features"]
        .as_array()
        .unwrap()
        .iter()
        .any(|f| f == "quotaHandover"));
}

#[tokio::test]
async fn old_agent_quota_recovery_after_handover_never_auto_resumes() {
    let (mut fixture, mut typed) = setup_worker("agy").await;
    let now = Utc::now();
    hook(&mut fixture, "agy", NATIVE, "PreInvocation", "").await;
    fixture
        .actor
        .sessions
        .get_mut("recipient")
        .unwrap()
        .append_output(b"You've reached your quota limit. Try again in 3 hours");
    hook(&mut fixture, "agy", NATIVE, "Stop", "").await;

    let store = fixture.actor.runtime_store.clone();
    store
        .begin_quota_handover(
            NewQuotaHandover {
                old_assignment_id: "assignment".into(),
                new_assignment_id: "replacement".into(),
                new_task: "Continue".into(),
                profile_id: "claude".into(),
                profile_name: "Claude".into(),
                agent_type: "claude".into(),
                work_type: None,
            },
            now,
        )
        .await
        .unwrap()
        .unwrap();
    store
        .complete_quota_handover("assignment", "replacement", now)
        .await
        .unwrap();

    // Clear screen & advance past reset time; old Agent must never resume.
    fixture
        .actor
        .sessions
        .get_mut("recipient")
        .unwrap()
        .append_output(b"\x1b[2J\x1b[1;1H> ");
    fixture
        .actor
        .process_quota_pauses(now + Duration::hours(6))
        .await;
    fixture
        .actor
        .handle_room_tick(now + Duration::hours(6))
        .await;
    assert!(typed().is_none());
    assert!(store.open_bot_quota_pauses().await.unwrap().is_empty());
}

#[tokio::test]
async fn a_reopened_handed_over_conversation_is_told_once_and_stays_ended() {
    let (mut fixture, _typed) = setup_worker("agy").await;
    let now = Utc::now();
    hook(&mut fixture, "agy", NATIVE, "PreInvocation", "").await;
    fixture
        .actor
        .sessions
        .get_mut("recipient")
        .unwrap()
        .append_output(b"You've reached your quota limit. Try again in 3 hours");
    hook(&mut fixture, "agy", NATIVE, "Stop", "").await;

    let store = fixture.actor.runtime_store.clone();
    store
        .begin_quota_handover(
            NewQuotaHandover {
                old_assignment_id: "assignment".into(),
                new_assignment_id: "replacement".into(),
                new_task: "Continue".into(),
                profile_id: "claude".into(),
                profile_name: "Claude".into(),
                agent_type: "claude".into(),
                work_type: None,
            },
            now,
        )
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        store.latest_successor("assignment").await.unwrap(),
        "replacement"
    );

    for _ in 0..2 {
        hook(&mut fixture, "agy", NATIVE, "PreInvocation", "").await;
        hook(&mut fixture, "agy", NATIVE, "Stop", "").await;
    }
    let item = store.bot_assignment("assignment").await.unwrap().unwrap();
    assert_eq!(item.state, alera_core::runtime::BotAssignmentState::Stopped);
    let told = store
        .queued_bot_wakes()
        .await
        .unwrap()
        .into_iter()
        .filter(|wake| wake.cause == BotWakeCause::HandedOverResumed)
        .count();
    assert_eq!(told, 1);
}

#[tokio::test]
async fn a_long_handover_prompt_keeps_the_task_limit_and_its_ending() {
    let (fixture, _typed) = setup_worker("agy").await;
    let store = fixture.actor.runtime_store.clone();
    let mut item = store.bot_assignment("assignment").await.unwrap().unwrap();
    item.task = "x".repeat(alera_core::runtime::MAX_TASK_BYTES);
    let prompt = build_handover_prompt(&item, &[], None, "");
    assert!(prompt.len() <= alera_core::runtime::MAX_TASK_BYTES);
    assert!(prompt.ends_with("continue from where it stopped.\n"));
}

/// An Agent that stopped for quota, with `codex` first in the dispatch order.
async fn paused_with_a_replacement() -> (Fixture, DateTime<Utc>) {
    let (mut fixture, _typed) = setup_worker("agy").await;
    hook(&mut fixture, "agy", NATIVE, "PreInvocation", "").await;
    fixture
        .actor
        .sessions
        .get_mut("recipient")
        .unwrap()
        .append_output(b"You've reached your quota limit. Try again in 3 hours");
    hook(&mut fixture, "agy", NATIVE, "Stop", "").await;
    fixture
        .actor
        .runtime_store
        .set_bot_dispatch_order(serde_json::from_value(json!([{"agent": "codex"}])).unwrap())
        .await
        .unwrap();
    (fixture, Utc::now())
}

async fn hand_over(fixture: &mut Fixture, now: DateTime<Utc>) -> bool {
    let store = fixture.actor.runtime_store.clone();
    let item = store.bot_assignment("assignment").await.unwrap().unwrap();
    let pause = store.bot_quota_pause("assignment").await.unwrap().unwrap();
    fixture
        .actor
        .try_quota_handover(&item, &pause, QuotaHandoverMode::Auto, now)
        .await
        .unwrap()
}

#[tokio::test]
async fn a_handover_ends_the_old_agent_and_starts_the_new_one_once() {
    let (mut fixture, now) = paused_with_a_replacement().await;
    assert!(hand_over(&mut fixture, now).await);
    assert!(!fixture.actor.sessions.contains_key("recipient"));

    let store = fixture.actor.runtime_store.clone();
    let handover = store
        .quota_handover_of("assignment")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(handover.state, "done");
    let new = store
        .bot_assignment(&handover.new_assignment_id)
        .await
        .unwrap()
        .unwrap();
    assert!(new.tab_id.is_some(), "{:?}", new.state);

    // A restart finds nothing left to start.
    let tabs = store.list_workspace_tabs("workspace").await.unwrap().len();
    fixture
        .actor
        .settle_interrupted_quota_handovers(now + Duration::minutes(1))
        .await
        .unwrap();
    assert!(!hand_over(&mut fixture, now + Duration::minutes(2)).await);
    assert_eq!(
        store.list_workspace_tabs("workspace").await.unwrap().len(),
        tabs
    );
}

#[tokio::test]
async fn a_replacement_that_cannot_start_leaves_the_old_agent_running() {
    let (mut fixture, now) = paused_with_a_replacement().await;
    // Chosen for the order, but not a profile the launch can find.
    let gone = serde_json::from_value(json!({"id":"gone","name":"Gone","agentType":"codex",
        "command":"echo","createdAt":now,"updatedAt":now}))
    .unwrap();
    let gone: alera_core::runtime::AgentProfile = gone;
    fixture.actor.rooms.dispatch_profile_lookup =
        Some(std::sync::Arc::new(move |_| Some(gone.clone())));
    assert!(!hand_over(&mut fixture, now).await);
    assert!(fixture.actor.sessions.contains_key("recipient"));
    let store = fixture.actor.runtime_store.clone();
    assert!(store
        .quota_handover_of("assignment")
        .await
        .unwrap()
        .is_none());
}

#[tokio::test]
async fn a_failed_start_says_that_the_old_agent_ended_and_not_that_work_moved() {
    let (mut fixture, now) = paused_with_a_replacement().await;
    let store = fixture.actor.runtime_store.clone();
    store
        .begin_quota_handover(
            NewQuotaHandover {
                old_assignment_id: "assignment".into(),
                new_assignment_id: "replacement".into(),
                new_task: "Continue".into(),
                profile_id: "worker".into(),
                profile_name: "Worker".into(),
                agent_type: "codex".into(),
                work_type: None,
            },
            now,
        )
        .await
        .unwrap()
        .unwrap();
    store
        .advance_bot_assignment(
            "replacement",
            BotAssignmentEvent::Failed { error: "no".into() },
            now,
        )
        .await
        .unwrap();
    fixture
        .actor
        .settle_interrupted_quota_handovers(now + Duration::minutes(1))
        .await
        .unwrap();

    let old = store.bot_assignment("assignment").await.unwrap().unwrap();
    let error = old.last_error.unwrap_or_default();
    assert!(error.contains("did not start"), "{error}");
    assert!(!error.contains("handed over to"), "{error}");
    for seconds in [0, 11, 14] {
        tick(
            &mut fixture,
            now + Duration::minutes(3) + Duration::seconds(seconds),
        )
        .await;
    }
    let notices = sent(&fixture)
        .into_iter()
        .filter_map(|e| e["text"].as_str().map(str::to_owned))
        .collect::<Vec<_>>();
    assert!(
        notices
            .iter()
            .any(|n| n.contains("ended the original Agent") && n.contains("alera.message_worker")),
        "{notices:?}"
    );
}
