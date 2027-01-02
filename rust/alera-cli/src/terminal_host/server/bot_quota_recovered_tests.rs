use super::super::bot_quota_thresholds_tests::{set_cache, setup_lead, wake_texts};
use super::super::bot_wake_queue_tests::{report, tick};
use super::super::bot_worker_dispatch_tests::Fixture;
use alera_core::runtime::{BotQuotaPauseKind, NewBotQuotaPause};
use chrono::{DateTime, Duration, Utc};
use serde_json::{json, Value};
use std::time::Instant;

fn read(provider: &str, at: DateTime<Utc>, periods: &[(&str, f64, DateTime<Utc>)]) -> Value {
    let windows: Vec<Value> = periods
        .iter()
        .map(|(label, used, resets_at)| {
            json!({"label": label, "usedPercent": used, "resetsAt": resets_at.timestamp_millis()})
        })
        .collect();
    json!({
        "provider": provider,
        "accountId": "someone@example.com",
        "status": "ok",
        "updatedAt": at.timestamp_millis(),
        "windows": windows,
    })
}

/// What the lead is told after a reading. Its turn has ended before.
async fn told(fixture: &mut Fixture, at: DateTime<Utc>, readings: Value) -> Vec<String> {
    fixture
        .actor
        .management_agent
        .test_end_turn(&fixture.generation);
    let before = wake_texts(fixture).len();
    set_cache(fixture, Instant::now(), readings);
    tick(fixture, at).await;
    tick(fixture, at + Duration::seconds(3)).await;
    wake_texts(fixture).split_off(before)
}

#[tokio::test]
async fn resets_at_the_same_time_make_one_message_and_are_told_once() {
    let mut fixture = setup_lead(&["codex", "claude"]).await;
    let start = Utc::now();
    let at = |minutes| start + Duration::minutes(minutes);
    let used = json!([
        read("codex", at(0), &[("5 Hour", 95.0, at(60))]),
        read("claude", at(0), &[("5 Hour", 100.0, at(60))]),
    ]);
    assert_eq!(told(&mut fixture, at(0), used.clone()).await.len(), 1);

    // The time has come, but the reading is from before.
    assert!(told(&mut fixture, at(61), used).await.is_empty());

    let fresh = |minute| {
        json!([
            read("codex", at(minute), &[("5 Hour", 0.0, at(360))]),
            read("claude", at(minute), &[("5 Hour", 2.0, at(360))]),
        ])
    };
    let messages = told(&mut fixture, at(62), fresh(62)).await;
    assert_eq!(messages.len(), 1, "{messages:?}");
    let text = &messages[0];
    assert!(text.contains("codex has quota again"), "{text}");
    assert!(text.contains("claude has quota again"), "{text}");
    assert!(text.contains("Remaining: 98%"), "{text}");
    assert!(text.contains(&at(360).to_rfc3339()[..16]), "{text}");
    assert!(!text.contains("example.com"), "{text}");

    assert!(told(&mut fixture, at(70), fresh(70)).await.is_empty());
}

#[tokio::test]
async fn an_early_reset_is_told_once_and_so_is_the_next_one() {
    let mut fixture = setup_lead(&["codex"]).await;
    let start = Utc::now();
    let at = |minutes| start + Duration::minutes(minutes);
    let used =
        |minute, used, resets| json!([read("codex", at(minute), &[("Week", used, at(resets))])]);
    told(&mut fixture, at(0), used(0, 81.0, 600)).await;
    // The credit takes effect before the old reset and starts a new window.
    let messages = told(&mut fixture, at(20), used(20, 0.0, 900)).await;
    assert_eq!(messages.len(), 1, "{messages:?}");
    assert!(messages[0].contains("codex has quota again"));
    assert!(messages[0].contains("reset early"));
    assert!(messages[0].contains("Remaining: 100%"));
    assert!(messages[0].contains(&at(900).to_rfc3339()[..16]));
    let again = told(&mut fixture, at(35), used(35, 1.0, 900)).await;
    assert!(again.is_empty(), "{again:?}");

    told(&mut fixture, at(300), used(300, 100.0, 900)).await;
    let messages = told(&mut fixture, at(901), used(901, 0.0, 10_000)).await;
    assert_eq!(messages.len(), 1, "{messages:?}");
    assert!(messages[0].contains("codex has quota again"));
    assert!(messages[0].contains("scheduled reset"));
}

#[tokio::test]
async fn codex_five_hour_reset_is_reported_even_when_the_week_is_exhausted() {
    let mut fixture = setup_lead(&["codex"]).await;
    let start = Utc::now();
    let at = |minutes| start + Duration::minutes(minutes);
    let readings = |minute, used, reset| {
        json!([read(
            "codex",
            at(minute),
            &[("5 Hour", used, at(reset)), ("Week", 100.0, at(600))]
        )])
    };
    told(&mut fixture, at(0), readings(0, 81.0, 60)).await;
    let messages = told(&mut fixture, at(20), readings(20, 0.0, 320)).await;
    assert_eq!(messages.len(), 1, "{messages:?}");
    assert!(messages[0].contains("Period: 5 Hour"));
    assert!(messages[0].contains("reset early"));
    assert!(messages[0].contains("another period still limits work"));
    assert!(told(&mut fixture, at(35), readings(35, 0.0, 320))
        .await
        .is_empty());
}

#[tokio::test]
async fn agy_rolling_quota_notifies_once_when_it_can_take_work_again() {
    let mut fixture = setup_lead(&["agy"]).await;
    let start = Utc::now();
    let readings = |minutes, used| {
        json!([{
            "provider": "agy",
            "accountId": "default",
            "status": "ok",
            "updatedAt": (start + Duration::minutes(minutes)).timestamp_millis(),
            "buckets": [{"name": "Gemini Models - 5 Hour", "usedPercent": used}]
        }])
    };
    // The initial low-usage warning (if any) is not a recovery alert.
    told(&mut fixture, start, readings(0, 95.0)).await;
    let messages = told(
        &mut fixture,
        start + Duration::minutes(15),
        readings(15, 90.0),
    )
    .await;
    assert!(messages.iter().all(|m| !m.contains("recovered part")));
    let messages = told(
        &mut fixture,
        start + Duration::minutes(30),
        readings(30, 75.0),
    )
    .await;
    assert_eq!(
        messages
            .iter()
            .filter(|m| m.contains("recovered part of its rolling quota"))
            .count(),
        1
    );
    assert!(messages.iter().all(|m| !m.contains("reset early")));
    let messages = told(
        &mut fixture,
        start + Duration::minutes(45),
        readings(45, 60.0),
    )
    .await;
    assert!(messages.iter().all(|m| !m.contains("recovered part")));
}

#[tokio::test]
async fn an_agent_whose_week_is_used_up_is_told_only_after_the_week() {
    let mut fixture = setup_lead(&["claude"]).await;
    let start = Utc::now();
    let at = |minutes| start + Duration::minutes(minutes);
    let periods = |minute, five: (f64, i64), week: (f64, i64)| {
        json!([read(
            "claude",
            at(minute),
            &[("5 Hour", five.0, at(five.1)), ("Week", week.0, at(week.1))]
        )])
    };
    told(&mut fixture, at(0), periods(0, (100.0, 60), (100.0, 600))).await;
    let five = periods(61, (0.0, 360), (100.0, 600));
    assert!(told(&mut fixture, at(61), five).await.is_empty());

    let week = periods(601, (0.0, 900), (0.0, 10_000));
    let messages = told(&mut fixture, at(601), week).await;
    assert_eq!(messages.len(), 1, "{messages:?}");
    assert!(messages[0].contains("Period: Week"), "{}", messages[0]);
    assert!(!messages[0].contains("Period: 5 Hour"), "{}", messages[0]);
}

#[tokio::test]
async fn an_unread_quota_is_told_as_not_confirmed_together_with_other_news() {
    let mut fixture = setup_lead(&[]).await;
    let start = Utc::now();
    let reset = start + Duration::minutes(40);
    report(&fixture, 1, "Done", start).await;
    let store = fixture.actor.runtime_store.clone();
    store.consume_bot_assignment_wakes("work-1").await.unwrap();
    store
        .record_bot_quota_pause(
            NewBotQuotaPause {
                assignment_id: "work-1".into(),
                bot_id: fixture.bot.clone(),
                chat_id: fixture.chat.clone(),
                kind: BotQuotaPauseKind::QuotaExhausted,
                reason: "Quota limit".into(),
                resets_at: Some(reset),
                reset_text: None,
                menu_open: false,
                session_id: None,
                session_instance: None,
                tab_id: None,
                conversation_id: None,
                account_key: None,
            },
            start,
        )
        .await
        .unwrap();
    let next = fixture
        .actor
        .evaluate_quota_recoveries(start)
        .await
        .unwrap();
    assert!(next.is_some_and(|at| at > reset));

    // The pause goes with the work, but its time is kept.
    store.clear_bot_quota_pause("work-1").await.unwrap();
    let after_reset = reset + Duration::minutes(2);
    tick(&mut fixture, after_reset).await;
    tick(&mut fixture, after_reset + Duration::seconds(3)).await;
    assert!(wake_texts(&fixture).is_empty());
    assert!(store
        .queued_quota_threshold_alerts()
        .await
        .unwrap()
        .iter()
        .any(|alert| alert.is_unconfirmed_recovery()));

    let report_at = after_reset + Duration::seconds(5);
    report(&fixture, 2, "New work is done", report_at).await;
    tick(&mut fixture, report_at + Duration::seconds(10)).await;
    tick(&mut fixture, report_at + Duration::seconds(13)).await;
    let messages = wake_texts(&fixture);
    assert_eq!(messages.len(), 1, "{messages:?}");
    assert!(messages[0].contains("Task 2"), "{}", messages[0]);
    assert!(messages[0].contains("not confirmed"), "{}", messages[0]);
    assert!(store.quota_recovery_watches().await.unwrap().is_empty());
    assert!(store
        .queued_quota_threshold_alerts()
        .await
        .unwrap()
        .is_empty());
}
