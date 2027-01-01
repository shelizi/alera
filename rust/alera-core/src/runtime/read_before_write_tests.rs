#![cfg(test)]

//! What the Host asks at every look and finds done already must not wait for
//! another writer, and the sums over large texts must not read them.

use super::bot_assignment_store_tests::{id, new, reach, start, store};
use super::*;
use anyhow::Result;
use std::collections::HashMap;
use std::future::Future;
use std::time::Duration;

/// Runs `work` while another connection holds the write lock, which it would
/// otherwise wait for far longer than this.
async fn unblocked<T>(store: &RuntimeStore, work: impl Future<Output = Result<T>>) -> T {
    let held = store.begin_write().await.unwrap();
    let done = tokio::time::timeout(Duration::from_secs(3), work).await;
    held.rollback().await.unwrap();
    done.expect("it waited for the writer").unwrap()
}

#[tokio::test]
async fn a_silence_and_a_shared_worktree_told_already_take_no_lock() {
    let (_dir, store) = store().await;
    let item = store
        .create_bot_assignment(new(1, 1), start())
        .await
        .unwrap();
    assert!(store
        .note_stalled_bot_worker(&item, start(), start())
        .await
        .unwrap());
    assert!(
        !unblocked(
            &store,
            store.note_stalled_bot_worker(&item, start(), start())
        )
        .await
    );
    assert!(store.note_shared_worktree(&[&item], start()).await.unwrap());
    assert!(!unblocked(&store, store.note_shared_worktree(&[&item], start())).await);
}

#[tokio::test]
async fn an_unchanged_quota_reading_takes_no_lock() {
    let (_dir, store) = store().await;
    let check = |remaining_percent| QuotaThresholdCheck {
        agent: "codex".into(),
        account_key: "default".into(),
        period_label: "Week".into(),
        reset_key: "1".into(),
        remaining_percent,
    };
    // Above every threshold, then below one: both are saved once.
    for remaining in [90.0, 40.0] {
        let first = check(remaining);
        store
            .record_quota_threshold_crossing(&first, "bot", "chat", |_| "low".into(), start())
            .await
            .unwrap();
        let again = unblocked(
            &store,
            store.record_quota_threshold_crossing(&first, "bot", "chat", |_| "low".into(), start()),
        )
        .await;
        assert!(again.is_none());
    }
    // A lower threshold still queues.
    let lower = store
        .record_quota_threshold_crossing(&check(5.0), "bot", "chat", |_| "low".into(), start())
        .await
        .unwrap();
    assert!(lower.is_some());
}

#[tokio::test]
async fn one_read_names_the_quota_readings_that_change_something() {
    let (_dir, store) = store().await;
    let check = |period: &str, remaining_percent| QuotaThresholdCheck {
        agent: "codex".into(),
        account_key: "default".into(),
        period_label: period.into(),
        reset_key: "1".into(),
        remaining_percent,
    };
    store
        .record_quota_threshold_crossing(
            &check("Week", 40.0),
            "bot",
            "chat",
            |_| "low".into(),
            start(),
        )
        .await
        .unwrap();
    // Told already, a lower threshold, a period not seen before, and the
    // second reading of it, which is compared with what the first one leaves.
    let checks = [
        check("Week", 40.0),
        check("Week", 5.0),
        check("5 Hour", 90.0),
        check("5 Hour", 90.0),
    ];
    let changing = unblocked(&store, store.changing_quota_thresholds(&checks)).await;
    assert_eq!(changing, [false, true, true, true]);
}

#[tokio::test]
async fn reminders_that_change_nothing_take_no_lock() {
    let (_dir, store) = store().await;
    let add = || {
        store.enqueue_bot_reminder(
            BotReminderKind::Schedule,
            "timer",
            "timer:1",
            "bot",
            "chat",
            "Timer",
            "Look",
            start(),
        )
    };
    assert!(add().await.unwrap());
    assert!(!unblocked(&store, add()).await);
    unblocked(
        &store,
        store.consume_queued_bot_reminders(BotReminderKind::IdleDispatch, None),
    )
    .await;
    assert_eq!(store.queued_bot_reminders().await.unwrap().len(), 1);
    unblocked(
        &store,
        store.block_quota_threshold_alerts(&["none".to_owned()], "reason"),
    )
    .await;
    let key = QuotaPeriodKey {
        agent: "codex".into(),
        account_key: "default".into(),
        period_label: "Week".into(),
    };
    unblocked(&store, store.drop_queued_quota_use_up(&key)).await;

    let notice = BotWakeNotice {
        event: "wakesUsedUp".into(),
        used: 10,
        limit: 10,
    };
    let told = || store.post_bot_wake_notice(("bot", "Bot"), &notice, "Used up", start(), start());
    assert!(told().await.unwrap().is_some());
    assert!(unblocked(&store, told()).await.is_none());
}

#[tokio::test]
async fn open_todos_told_already_take_no_lock() {
    let (_dir, store) = store().await;
    let bot = id(1);
    let patch = LeadTodoPatch {
        content: Some("First step".into()),
        ..Default::default()
    };
    let (_, todos) = store.upsert_lead_todo(&bot, patch, start()).await.unwrap();
    let assignments = HashMap::new();
    let batch = plan_lead_todo_reminders(&todos, &assignments, true, start()).unwrap();
    let tell = || {
        store.enqueue_todo_reminder_batch(
            &batch,
            &assignments,
            "chat",
            "Open lead todos",
            "First step",
            start(),
        )
    };
    assert!(tell().await.unwrap());
    assert!(!unblocked(&store, tell()).await);
}

#[tokio::test]
async fn the_sizes_are_summed_from_an_index() {
    let (_dir, store) = store().await;
    for (table, index) in [
        (
            "managementSessionHistory",
            "managementSessionHistorySizeIdx",
        ),
        ("managementToolDetails", "managementToolDetailSizeIdx"),
    ] {
        let plan: Vec<(i64, i64, i64, String)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "EXPLAIN QUERY PLAN SELECT sequence FROM (SELECT sequence,SUM(bytes) OVER(ORDER BY sequence DESC) AS retained FROM {table} WHERE sessionId='s') WHERE retained>1"
        )))
        .fetch_all(store.pool())
        .await
        .unwrap();
        let covering = format!("USING COVERING INDEX {index}");
        assert!(
            plan.iter()
                .any(|(_, _, _, detail)| detail.contains(&covering)),
            "{plan:?}"
        );
    }
}

#[tokio::test]
async fn a_reason_that_is_saved_already_takes_no_lock() {
    let (_dir, store) = store().await;
    let work = reach(&store, 1, 1, &[crate::runtime::BotAssignmentState::Running]).await;
    assert!(store
        .note_stalled_bot_worker(&work, start(), start())
        .await
        .unwrap());
    let chat = work.chat_id.clone();
    store.block_bot_wakes(&chat, "Busy").await.unwrap();
    let queued = store.queued_bot_wakes().await.unwrap();
    assert_eq!(queued[0].blocked_reason.as_deref(), Some("Busy"));
    unblocked(&store, store.block_bot_wakes(&chat, "Busy")).await;
    unblocked(&store, store.block_bot_reminders(&chat, "Busy")).await;
}
