use super::actor_test_harness::test_actor;
use super::bot_quota_thresholds_tests::{deliver_thresholds, set_cache, setup_lead, wake_texts};
use super::bot_worker_dispatch_tests::Fixture;
use chrono::{DateTime, Duration, Utc};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::Instant;

fn week(at: DateTime<Utc>, used: f64, resets_at: DateTime<Utc>) -> Value {
    json!([{
        "provider": "claude",
        "accountId": "someone@example.com",
        "status": "ok",
        "updatedAt": at.timestamp_millis(),
        "windows": [{
            "label": "Weekly",
            "usedPercent": used,
            "resetsAt": resets_at.timestamp_millis(),
        }],
    }])
}

/// What the lead hears about using a quota up. Its turn has ended before.
async fn told(fixture: &mut Fixture, at: DateTime<Utc>, readings: Value) -> Vec<String> {
    fixture
        .actor
        .management_agent
        .test_end_turn(&fixture.generation);
    let before = wake_texts(fixture).len();
    fixture
        .actor
        .note_quota_pace(&json!({ "snapshots": readings }));
    set_cache(fixture, Instant::now(), readings);
    deliver_thresholds(fixture, at).await;
    let mut texts = wake_texts(fixture).split_off(before);
    texts.retain(|text| text.contains("will probably lose weekly quota"));
    texts
}

#[tokio::test]
async fn a_quota_that_would_be_lost_is_mentioned_twice_until_its_reset() {
    let mut fixture = setup_lead(&["claude"]).await;
    let reset = Utc::now() + Duration::days(7);
    let before = |hours| reset - Duration::hours(hours);
    // Too early to say how the week ends.
    let at = before(100);
    assert!(told(&mut fixture, at, week(at, 20.0, reset))
        .await
        .is_empty());

    // 40% in 128 hours leave more than 40% at the reset.
    let at = before(40);
    let first = told(&mut fixture, at, week(at, 40.0, reset)).await;
    assert_eq!(first.len(), 1, "{first:?}");
    // The same message also tells that half of the quota is used.
    assert!(first[0].contains("Remaining: 60%"), "{}", first[0]);
    assert!(
        first[0].contains("(estimate, at the recent pace)"),
        "{}",
        first[0]
    );
    assert!(first[0].contains("Never pay"), "{}", first[0]);
    assert!(!first[0].contains("example.com"), "{}", first[0]);

    let at = before(39);
    assert!(told(&mut fixture, at, week(at, 41.0, reset))
        .await
        .is_empty());
    let at = before(10);
    assert_eq!(told(&mut fixture, at, week(at, 45.0, reset)).await.len(), 1);
    let at = before(5);
    // The provider corrected the reset by some minutes.
    let moved = reset + Duration::minutes(20);
    assert!(told(&mut fixture, at, week(at, 46.0, moved))
        .await
        .is_empty());

    // The next week begins again.
    let next = reset + Duration::days(7);
    let at = next - Duration::hours(11);
    assert_eq!(told(&mut fixture, at, week(at, 30.0, next)).await.len(), 1);
}

#[tokio::test]
async fn a_week_that_is_used_up_in_time_is_not_mentioned() {
    let mut fixture = setup_lead(&["claude"]).await;
    let reset = Utc::now() + Duration::days(7);
    // 88% in 148 hours end at the reset with nothing left to speak of.
    let at = reset - Duration::hours(20);
    assert!(told(&mut fixture, at, week(at, 88.0, reset))
        .await
        .is_empty());
}

#[tokio::test]
async fn without_earlier_readings_the_average_of_the_week_counts() {
    let mut fixture = setup_lead(&["claude"]).await;
    let reset = Utc::now() + Duration::days(7);
    let at = reset - Duration::hours(24);
    let texts = told(&mut fixture, at, week(at, 50.0, reset)).await;
    assert_eq!(texts.len(), 1, "{texts:?}");
    assert!(texts[0].contains("few readings"), "{}", texts[0]);
}

#[tokio::test]
async fn a_reminder_that_waits_is_dropped_when_it_is_no_longer_true() {
    let mut fixture = setup_lead(&["claude"]).await;
    let reset = Utc::now() + Duration::days(7);
    let at = reset - Duration::hours(24);
    set_cache(&mut fixture, Instant::now(), week(at, 50.0, reset));
    let waiting = async |fixture: &Fixture| {
        let store = &fixture.actor.runtime_store;
        let alerts = store.queued_quota_threshold_alerts().await.unwrap();
        alerts.iter().filter(|alert| alert.is_use_up()).count()
    };
    assert_eq!(fixture.actor.evaluate_quota_use_up(at).await.unwrap(), 1);
    assert_eq!(waiting(&fixture).await, 1);
    set_cache(&mut fixture, Instant::now(), week(at, 95.0, reset));
    assert_eq!(fixture.actor.evaluate_quota_use_up(at).await.unwrap(), 0);
    assert_eq!(waiting(&fixture).await, 0);
}

#[tokio::test]
async fn another_host_does_not_repeat_a_reminder() {
    let mut fixture = setup_lead(&["claude"]).await;
    let reset = Utc::now() + Duration::days(7);
    let at = reset - Duration::hours(24);
    assert_eq!(told(&mut fixture, at, week(at, 50.0, reset)).await.len(), 1);
    // Another Host can only tell a chat that its Agent can resume.
    sqlx::query("UPDATE managementSessions SET nativeSessionId='native',loadSession=1")
        .execute(fixture.actor.runtime_store.pool())
        .await
        .unwrap();

    let dir = tempfile::tempdir().unwrap();
    let mut next = test_actor(&dir, HashMap::new(), HashMap::new()).await;
    next.runtime_store = fixture.actor.runtime_store.clone();
    next.load_quota_history(at).await;
    next.agent_quota_cache = Some((
        Instant::now(),
        0,
        json!({ "snapshots": week(at, 50.0, reset) }),
    ));
    assert_eq!(next.evaluate_quota_use_up(at).await.unwrap(), 0);
    let week_later = Duration::days(7);
    let next_reset = reset + week_later;
    let next_reading = next_reset - Duration::hours(24);
    let next_reminder = next_reset - Duration::hours(11);
    let next_readings = week(next_reading, 50.0, next_reset);
    next.note_quota_pace(&json!({ "snapshots": next_readings.clone() }));
    next.agent_quota_cache = Some((
        Instant::now(),
        0,
        json!({ "snapshots": next_readings }),
    ));
    assert_eq!(
        next.evaluate_quota_use_up(next_reminder).await.unwrap(),
        1
    );
}
