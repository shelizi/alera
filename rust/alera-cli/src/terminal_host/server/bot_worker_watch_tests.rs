use super::super::bot_work_requests_tests::tool;
use super::super::bot_worker_dispatch_tests::Fixture;
use super::super::bot_worker_tracking_tests::{hook, working};
use super::super::bot_worker_watch::STALLED_AFTER;
use crate::agent_status::AgentHookEvent;
use crate::terminal_host::session::Session;
use alera_core::runtime::{BotWake, BotWakeCause};
use chrono::{Duration, Utc};
use serde_json::json;

const NATIVE: &str = "2807512d-f440-4f4d-a575-f5763d2e0bfc";

async fn at_work() -> Fixture {
    let mut fixture = working("claude").await;
    fixture.actor.bot_wakes.enabled = true;
    hook(&mut fixture, "claude", NATIVE, "UserPromptSubmit", "").await;
    fixture
}

async fn wakes(fixture: &Fixture, cause: BotWakeCause) -> Vec<BotWake> {
    let store = &fixture.actor.runtime_store;
    let mut all = store.queued_bot_wakes().await.unwrap();
    all.retain(|wake| wake.cause == cause);
    all
}

/// Another Agent in the same worktree, which the user started.
async fn neighbour(fixture: &mut Fixture, name: &str) {
    if !fixture.actor.sessions.contains_key("other") {
        let session = Session::driver_test_stub("other", 80, 24);
        fixture.actor.sessions.insert("other".into(), session);
    }
    fixture
        .actor
        .handle_agent_hook_event(AgentHookEvent {
            terminal_session_id: "other".into(),
            workspace_id: "workspace".into(),
            tab_id: "tab-other".into(),
            agent_type: "claude".into(),
            event_name: Some(name.into()),
            payload: json!({"hook_event_name":name,"prompt":"Something else",
                "session_id":"3807512d-f440-4f4d-a575-f5763d2e0bfc","cwd":fixture.dir.path()}),
        })
        .await;
}

#[tokio::test]
async fn a_silent_worker_is_told_once_and_again_only_after_it_went_on() {
    let mut fixture = at_work().await;
    let after = |minutes| Utc::now() + Duration::minutes(minutes);
    // It is looked at when it could be due, and not before.
    let due = fixture
        .actor
        .notice_stalled_workers(after(5))
        .await
        .unwrap();
    assert!(due <= after(STALLED_AFTER.num_minutes()) && due > after(18));
    assert!(wakes(&fixture, BotWakeCause::Stalled).await.is_empty());
    fixture.actor.notice_stalled_workers(after(21)).await;
    fixture.actor.notice_stalled_workers(after(50)).await;
    let found = wakes(&fixture, BotWakeCause::Stalled).await;
    assert_eq!(found.len(), 1);
    let store = fixture.actor.runtime_store.clone();
    let item = store
        .bot_assignment(&found[0].assignment_id)
        .await
        .unwrap()
        .unwrap();
    let detail = fixture
        .actor
        .wake_detail(&found[0], &item, after(50))
        .await
        .unwrap();
    assert!(detail.unwrap().parse::<i64>().unwrap() >= 49);
    // Read by the Bot, and still silent.
    store.consume_bot_assignment_wakes(&item.id).await.unwrap();
    fixture.actor.notice_stalled_workers(after(80)).await;
    assert!(wakes(&fixture, BotWakeCause::Stalled).await.is_empty());

    // One that asks something is no stall, and neither is one that ended.
    hook(&mut fixture, "claude", NATIVE, "PermissionRequest", "").await;
    fixture.actor.notice_stalled_workers(after(200)).await;
    hook(&mut fixture, "claude", NATIVE, "Stop", "Done").await;
    assert_eq!(fixture.actor.notice_stalled_workers(after(300)).await, None);
    assert!(wakes(&fixture, BotWakeCause::Stalled).await.is_empty());
}

#[tokio::test]
async fn two_agents_at_work_in_one_worktree_are_shown_and_told_once() {
    let mut fixture = at_work().await;
    neighbour(&mut fixture, "UserPromptSubmit").await;
    let agents = tool(&mut fixture, "alera.list_agents", json!({}))
        .await
        .unwrap();
    for agent in agents["items"].as_array().unwrap() {
        assert_eq!(agent["othersWorkingHere"].as_array().unwrap().len(), 1);
    }
    let mine = tool(&mut fixture, "alera.list_assignments", json!({}))
        .await
        .unwrap();
    assert_eq!(mine["items"][0]["othersWorkingHere"][0]["handle"], "other");
    let found = wakes(&fixture, BotWakeCause::Shared).await;
    assert_eq!(found.len(), 1);
    neighbour(&mut fixture, "Stop").await;
    neighbour(&mut fixture, "UserPromptSubmit").await;
    assert_eq!(wakes(&fixture, BotWakeCause::Shared).await.len(), 1);

    // Over before the Bot was told: nothing is said, and a later one can be.
    neighbour(&mut fixture, "Stop").await;
    let store = fixture.actor.runtime_store.clone();
    let item = store
        .bot_assignment(&found[0].assignment_id)
        .await
        .unwrap()
        .unwrap();
    let now = Utc::now();
    assert_eq!(
        fixture
            .actor
            .wake_detail(&found[0], &item, now)
            .await
            .unwrap(),
        None
    );
    assert!(wakes(&fixture, BotWakeCause::Shared).await.is_empty());
    neighbour(&mut fixture, "UserPromptSubmit").await;
    assert_eq!(wakes(&fixture, BotWakeCause::Shared).await.len(), 1);
}
