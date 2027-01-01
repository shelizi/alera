use super::super::bot_worker_dispatch_tests::Fixture;
use alera_core::runtime::{
    BotAssignmentState, BotWakeCause, ExternalAgentChoice, ExternalCaller, ExternalProject,
    NewBotAssignment,
};
use chrono::{Duration, Utc};
use serde_json::json;

const WORK: &str = "external-work";

/// Work that waits for the external Agent `dot`.
async fn waiting() -> Fixture {
    let fixture = Fixture::new(true).await;
    let store = fixture.actor.runtime_store.clone();
    let now = Utc::now();
    let shared = ExternalProject {
        project_id: "project".into(),
        allow_write: true,
        allow_commands: false,
    };
    store
        .set_external_access(0, true, &[shared], &[], now)
        .await
        .unwrap()
        .unwrap();
    store
        .see_external_grant("grant", "Dot", true, now)
        .await
        .unwrap();
    let agent = ExternalAgentChoice::New {
        agent_id: "dot".into(),
        display_name: "Dot".into(),
    };
    store
        .confirm_external_grant("grant", agent, true, now)
        .await
        .unwrap();
    store
        .record_external_worktree("workspace-instance", "base", now)
        .await
        .unwrap();
    store
        .create_bot_assignment(
            NewBotAssignment {
                id: WORK.into(),
                bot_id: fixture.bot.clone(),
                chat_id: fixture.chat.clone(),
                title: None,
                task: "Fix CI".into(),
                project_id: "project".into(),
                workspace_id: "workspace".into(),
                workspace_instance_id: "workspace-instance".into(),
                workspace_name: "Main".into(),
                profile_id: "external:dot".into(),
                profile_name: "Dot".into(),
                agent_type: "external".into(),
            },
            now,
        )
        .await
        .unwrap();
    fixture
}

async fn state(fixture: &Fixture) -> BotAssignmentState {
    let item = fixture.actor.runtime_store.bot_assignment(WORK).await;
    item.unwrap().unwrap().state
}

#[tokio::test]
async fn a_new_host_and_a_closed_terminal_leave_external_work_alone() {
    let mut fixture = waiting().await;
    fixture.actor.recover_bot_work().await;
    assert_eq!(state(&fixture).await, BotAssignmentState::Preparing);
    fixture.actor.lose_bot_worker("recipient", "closed").await;
    assert_eq!(state(&fixture).await, BotAssignmentState::Preparing);
}

#[tokio::test]
async fn work_nobody_claims_is_told_once() {
    let fixture = waiting().await;
    let store = fixture.actor.runtime_store.clone();
    let after = |hours| Utc::now() + Duration::hours(hours);
    for hours in [1, 25, 26, 50] {
        fixture.actor.notice_stalled_workers(after(hours)).await;
        // A later message does not begin another wait.
        store
            .post_external_message(WORK, "lead", "Also this", after(hours))
            .await
            .unwrap();
    }
    let wakes = fixture.actor.runtime_store.queued_bot_wakes().await;
    let told = wakes
        .unwrap()
        .into_iter()
        .filter(|wake| wake.cause == BotWakeCause::Stalled)
        .count();
    assert_eq!(told, 1);
    assert_eq!(state(&fixture).await, BotAssignmentState::Preparing);
}

#[tokio::test]
async fn only_the_lead_proposes_it_and_the_user_can_send_it_by_hand() {
    let mut fixture = waiting().await;
    let refused = fixture
        .propose_with(json!({"profileId":"external:dot"}))
        .await
        .unwrap_err();
    assert!(refused.contains("Only the lead"), "{refused}");
    let sent = fixture
        .actor
        .dispatch_external_now(1, &json!({"assignmentId":WORK}))
        .await
        .unwrap();
    assert_eq!(sent["command"], "【開新 agent】去領工作 #1");
}

#[tokio::test]
async fn feedback_nobody_claims_is_told_once() {
    let fixture = waiting().await;
    let store = fixture.actor.runtime_store.clone();
    let now = Utc::now();
    let dot = ExternalCaller {
        agent_id: "dot",
        grant_id: "grant",
    };
    let claimed = store.claim_external_work(dot, 1, "hash", now).await;
    claimed.unwrap().unwrap();
    let reported = store
        .report_external_work(dot, "hash", "Done", "Done".into(), false, now)
        .await;
    reported.unwrap().unwrap();
    store
        .post_external_message(WORK, "lead", "One more test", now)
        .await
        .unwrap();
    for hours in [1, 25, 50] {
        let at = now + Duration::hours(hours);
        fixture.actor.notice_stalled_workers(at).await;
    }
    let wakes = store.queued_bot_wakes().await.unwrap();
    let told = wakes
        .iter()
        .filter(|wake| wake.cause == BotWakeCause::Stalled)
        .count();
    assert_eq!(told, 1);
}

/// The cards of the group chat and the board read the same list.
#[tokio::test]
async fn the_group_chat_says_what_it_knows_of_external_work() {
    let fixture = waiting().await;
    let store = fixture.actor.runtime_store.clone();
    let item = store.bot_assignment(WORK).await.unwrap().unwrap();
    let shown = fixture.actor.show_assignments(&[item]).await.unwrap();
    assert_eq!(shown[0]["external"]["number"], 1);
    assert_eq!(shown[0]["external"]["claimed"], false);
    assert_eq!(shown[0]["external"]["agentName"], "Dot");
}

#[test]
fn a_lease_that_ran_out_is_told_once() {
    let now = Utc::now();
    let mut work = alera_core::runtime::ExternalWork {
        number: 1,
        assignment_id: "lapsed-once".into(),
        agent_id: "dot".into(),
        claim_grant_id: None,
        claimed: true,
        claimed_at: Some(now),
        lease_expires_at: Some(now + Duration::minutes(1)),
        last_contact_at: Some(now),
        base_commit: "base".into(),
        branch: "work".into(),
        notified_unclaimed_at: None,
        notified_stalled_at: None,
    };
    assert!(!super::first_to_see_lapse(&work, now));
    work.lease_expires_at = Some(now - Duration::seconds(1));
    assert!(super::first_to_see_lapse(&work, now));
    assert!(!super::first_to_see_lapse(&work, now));
}

#[tokio::test]
async fn given_work_has_a_card_that_claiming_changes_and_does_not_repeat() {
    let fixture = waiting().await;
    let store = fixture.actor.runtime_store.clone();
    let card = || async {
        let id = store.last_room_event(WORK).await.unwrap().unwrap();
        store.room_message(&id).await.unwrap().unwrap()
    };
    let given = card().await;
    assert_eq!(given.event, Some(BotAssignmentState::Preparing));

    let caller = ExternalCaller {
        agent_id: "dot",
        grant_id: "grant",
    };
    store
        .claim_external_work(caller, 1, "claim", Utc::now())
        .await
        .unwrap()
        .unwrap();
    let claimed = card().await;
    assert_eq!(claimed.id, given.id);
    assert_eq!(claimed.event, Some(BotAssignmentState::Running));
}
