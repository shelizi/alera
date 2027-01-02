#![cfg(test)]

use super::actor_test_harness::{local_client, test_actor};
use super::bot_wake_queue_tests::{sent, tick, waking};
use super::bot_worker_dispatch_tests::Fixture;
use super::host_service_agent_quota::{merge_quota_snapshots, AGENT_QUOTA_CACHE_TTL};
use crate::terminal_host::client::ClientHandle;
use alera_core::runtime::{BotReminderKind, ManagementBot, RuntimeAgentQuotaSettings};
use chrono::{DateTime, Duration, Utc};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::Instant;

pub(super) async fn setup_lead(providers: &[&str]) -> Fixture {
    let fixture = waking().await;
    let store = &fixture.actor.runtime_store;
    let bot_id = fixture.bot.clone();
    let chat_id = fixture.chat.clone();
    store
        .edit_management_bots(None, |all| {
            all.bots[0].home_session_id = Some(chat_id);
            Ok(())
        })
        .await
        .unwrap();
    store.set_room_lead(Some(&bot_id)).await.unwrap();
    store
        .set_agent_quota_settings(RuntimeAgentQuotaSettings {
            enabled_providers: providers.iter().map(|s| (*s).to_owned()).collect(),
            ..RuntimeAgentQuotaSettings::default()
        })
        .await
        .unwrap();
    fixture
}

/// A crossed threshold wakes nobody by itself, so a notice that does takes the
/// queued alerts along.
pub(super) async fn deliver_thresholds(fixture: &mut Fixture, at: DateTime<Utc>) {
    let before = sent(fixture).len();
    tick(fixture, at).await;
    let store = fixture.actor.runtime_store.clone();
    if sent(fixture).len() > before
        || store
            .queued_quota_threshold_alerts()
            .await
            .unwrap()
            .is_empty()
    {
        return;
    }
    store
        .enqueue_bot_reminder(
            BotReminderKind::DiskSpace,
            "drive",
            &uuid::Uuid::new_v4().to_string(),
            &fixture.bot,
            &fixture.chat,
            "Low disk space",
            "",
            at,
        )
        .await
        .unwrap();
    tick(fixture, at + Duration::minutes(5)).await;
    tick(fixture, at + Duration::minutes(5) + Duration::seconds(3)).await;
}

pub(super) fn wake_texts(fixture: &Fixture) -> Vec<String> {
    sent(fixture)
        .into_iter()
        .filter(|event| event["origin"] == "wake")
        .filter_map(|event| event["text"].as_str().map(str::to_owned))
        .collect()
}

fn snapshot_payload(snapshots: Value) -> Value {
    json!({ "snapshots": snapshots })
}

pub(super) fn set_cache(fixture: &mut Fixture, fetched_at: Instant, snapshots: Value) {
    fixture.actor.agent_quota_cache = Some((fetched_at, 0, snapshot_payload(snapshots)));
}

#[tokio::test]
async fn an_exhausted_quota_does_not_wake_alone_and_the_latest_alert_rides_along() {
    let mut fixture = setup_lead(&["codex"]).await;
    let at = Utc::now();
    let reset = (at + Duration::hours(4)).timestamp_millis();
    let snapshot = |used: f64, read_at: DateTime<Utc>| {
        json!([{
            "provider": "codex",
            "accountId": "default",
            "status": "ok",
            "updatedAt": read_at.timestamp_millis(),
            "windows": [{"label": "5 Hour", "usedPercent": used, "resetsAt": reset}]
        }])
    };

    set_cache(&mut fixture, Instant::now(), snapshot(95.0, at));
    tick(&mut fixture, at).await;
    tick(&mut fixture, at + Duration::seconds(15)).await;
    assert!(wake_texts(&fixture).is_empty());

    let exhausted_at = at + Duration::minutes(1);
    set_cache(&mut fixture, Instant::now(), snapshot(100.0, exhausted_at));
    tick(&mut fixture, exhausted_at).await;
    tick(&mut fixture, exhausted_at + Duration::seconds(30)).await;
    assert!(wake_texts(&fixture).is_empty());
    deliver_thresholds(&mut fixture, exhausted_at + Duration::minutes(1)).await;
    let wakes = wake_texts(&fixture);
    assert_eq!(wakes.len(), 1);
    // The newer alert of the same period replaces the older one.
    assert!(!wakes[0].contains("5% (crossed 10% threshold)"));
    assert!(wakes[0].contains("0% (quota exhausted)"));
    assert!(fixture
        .actor
        .runtime_store
        .queued_quota_threshold_alerts()
        .await
        .unwrap()
        .is_empty());
}

#[tokio::test]
async fn jumping_multiple_thresholds_alerts_only_lowest_and_never_repeats() {
    let mut fixture = setup_lead(&["codex"]).await;
    let now = Utc::now();
    let reset_ms = (now + Duration::hours(4)).timestamp_millis();

    // Above 75%: no alert.
    set_cache(
        &mut fixture,
        Instant::now(),
        json!([{
            "provider": "codex",
            "accountId": "default",
            "status": "ok",
            "updatedAt": now.timestamp_millis(),
            "windows": [{"label": "5 Hour", "usedPercent": 20.0, "resetsAt": reset_ms}]
        }]),
    );
    deliver_thresholds(&mut fixture, now).await;
    assert!(wake_texts(&fixture).is_empty());

    // Jump from 80% remaining straight down to 22%: alert only 25%, never 75% or 50%.
    set_cache(
        &mut fixture,
        Instant::now(),
        json!([{
            "provider": "codex",
            "accountId": "default",
            "status": "ok",
            "updatedAt": (now + Duration::minutes(1)).timestamp_millis(),
            "windows": [{"label": "5 Hour", "usedPercent": 78.0, "resetsAt": reset_ms}]
        }]),
    );
    deliver_thresholds(&mut fixture, now + Duration::minutes(1)).await;
    let messages = wake_texts(&fixture);
    assert_eq!(messages.len(), 1);
    assert!(
        messages[0].contains("22% (crossed 25% threshold)"),
        "{}",
        messages[0]
    );
    assert!(!messages[0].contains("crossed 75%"));
    assert!(!messages[0].contains("crossed 50%"));

    fixture
        .actor
        .management_agent
        .test_end_turn(&fixture.generation);

    // Staying at 24% or dropping slightly above 10% must not re-alert 25%, 50%, or 75%.
    set_cache(
        &mut fixture,
        Instant::now(),
        json!([{
            "provider": "codex",
            "accountId": "default",
            "status": "ok",
            "updatedAt": (now + Duration::minutes(2)).timestamp_millis(),
            "windows": [{"label": "5 Hour", "usedPercent": 76.0, "resetsAt": reset_ms}]
        }]),
    );
    deliver_thresholds(&mut fixture, now + Duration::minutes(2)).await;
    assert_eq!(wake_texts(&fixture).len(), 1);

    // Crossing 10% alerts once.
    set_cache(
        &mut fixture,
        Instant::now(),
        json!([{
            "provider": "codex",
            "accountId": "default",
            "status": "ok",
            "updatedAt": (now + Duration::minutes(3)).timestamp_millis(),
            "windows": [{"label": "5 Hour", "usedPercent": 90.0, "resetsAt": reset_ms}]
        }]),
    );
    deliver_thresholds(&mut fixture, now + Duration::minutes(3)).await;
    let messages = wake_texts(&fixture);
    assert_eq!(messages.len(), 2);
    assert!(
        messages[1].contains("10% (crossed 10% threshold)"),
        "{}",
        messages[1]
    );
}

#[tokio::test]
async fn a_kept_stale_reading_neither_repeats_nor_hides_an_alert() {
    let mut fixture = setup_lead(&["codex"]).await;
    let now = Utc::now();
    let reset_ms = (now + Duration::hours(4)).timestamp_millis();
    let read = |used: f64| {
        json!([{
            "provider": "codex",
            "accountId": "default",
            "status": "ok",
            "updatedAt": now.timestamp_millis(),
            "windows": [{"label": "5 Hour", "usedPercent": used, "resetsAt": reset_ms}]
        }])
    };
    let after_timeout = |used: f64| {
        let fresh = snapshot_payload(json!([{
            "provider": "codex",
            "accountId": "default",
            "status": "error",
            "error": "Quota provider request timed out",
            "windows": []
        }]));
        merge_quota_snapshots(&snapshot_payload(read(used)), fresh)["snapshots"].clone()
    };

    // First reading at 60% used (40% remaining, no run-out warning) does not affect dispatch.
    set_cache(&mut fixture, Instant::now(), read(60.0));
    deliver_thresholds(&mut fixture, now).await;
    assert_eq!(wake_texts(&fixture).len(), 0);

    // A stale row is not evaluated, even with figures past the next threshold.
    set_cache(&mut fixture, Instant::now(), after_timeout(80.0));
    deliver_thresholds(&mut fixture, now + Duration::minutes(1)).await;
    assert_eq!(wake_texts(&fixture).len(), 0);

    // The next real reading still tells the dispatch-relevant 25% threshold crossed meanwhile.
    set_cache(&mut fixture, Instant::now(), read(80.0));
    deliver_thresholds(&mut fixture, now + Duration::minutes(2)).await;
    let messages = wake_texts(&fixture);
    assert_eq!(messages.len(), 1);
    assert!(
        messages[0].contains("crossed 25% threshold"),
        "{}",
        messages[0]
    );
}

#[tokio::test]
async fn alerts_rearm_after_reset_timestamp_change_and_noreset_recovery() {
    let mut fixture = setup_lead(&["codex", "claude"]).await;
    let now = Utc::now();
    // Anchor resetsAt to a minute boundary so +15s stays in the same bucket.
    let minute_ms = now.timestamp_millis().div_euclid(60_000) * 60_000;
    let reset1 = minute_ms + 5 * 3_600_000;
    let reset2 = minute_ms + 10 * 3_600_000;

    set_cache(
        &mut fixture,
        Instant::now(),
        json!([
            {
                "provider": "codex",
                "accountId": "default",
                "status": "ok",
                "updatedAt": now.timestamp_millis(),
                "windows": [{"label": "5 Hour", "usedPercent": 78.0, "resetsAt": reset1}]
            },
            {
                "provider": "claude",
                "accountId": "default",
                "status": "ok",
                "updatedAt": now.timestamp_millis(),
                "windows": [{"label": "Week", "usedPercent": 78.0}]
            }
        ]),
    );
    deliver_thresholds(&mut fixture, now).await;
    assert_eq!(wake_texts(&fixture).len(), 1);
    fixture
        .actor
        .management_agent
        .test_end_turn(&fixture.generation);

    // Minor jitter within the same minute bucket and <=2% upward drift must NOT re-arm.
    set_cache(
        &mut fixture,
        Instant::now(),
        json!([
            {
                "provider": "codex",
                "accountId": "default",
                "status": "ok",
                "updatedAt": (now + Duration::minutes(1)).timestamp_millis(),
                "windows": [{"label": "5 Hour", "usedPercent": 26.0, "resetsAt": reset1 + 15_000}]
            },
            {
                "provider": "claude",
                "accountId": "default",
                "status": "ok",
                "updatedAt": (now + Duration::minutes(1)).timestamp_millis(),
                "windows": [{"label": "Week", "usedPercent": 74.0}]
            }
        ]),
    );
    deliver_thresholds(&mut fixture, now + Duration::minutes(1)).await;
    assert_eq!(wake_texts(&fixture).len(), 1);

    // Genuine reset for codex (new resetsAt bucket) and noreset recovery to 95% for claude.
    set_cache(
        &mut fixture,
        Instant::now(),
        json!([
            {
                "provider": "codex",
                "accountId": "default",
                "status": "ok",
                "updatedAt": (now + Duration::hours(6)).timestamp_millis(),
                "windows": [{"label": "5 Hour", "usedPercent": 76.0, "resetsAt": reset2}]
            },
            {
                "provider": "claude",
                "accountId": "default",
                "status": "ok",
                "updatedAt": (now + Duration::hours(6)).timestamp_millis(),
                "windows": [{"label": "Week", "usedPercent": 5.0}]
            }
        ]),
    );
    deliver_thresholds(&mut fixture, now + Duration::hours(6)).await;
    let messages = wake_texts(&fixture);
    assert_eq!(messages.len(), 2);
    assert!(messages[1].contains("codex 5 Hour:"), "{}", messages[1]);
    assert!(
        messages[1].contains("24% (crossed 25% threshold)"),
        "{}",
        messages[1]
    );
    assert!(!messages[1].contains("claude"), "{}", messages[1]);
    fixture
        .actor
        .management_agent
        .test_end_turn(&fixture.generation);

    // Next drop on noreset claude period past 25% alerts again (new cycle dedupe key).
    set_cache(
        &mut fixture,
        Instant::now(),
        json!([
            {
                "provider": "claude",
                "accountId": "default",
                "status": "ok",
                "updatedAt": (now + Duration::hours(7)).timestamp_millis(),
                "windows": [{"label": "Week", "usedPercent": 76.0}]
            }
        ]),
    );
    deliver_thresholds(&mut fixture, now + Duration::hours(7)).await;
    let messages = wake_texts(&fixture);
    assert_eq!(messages.len(), 3);
    assert!(messages[2].contains("claude Week:"), "{}", messages[2]);
    assert!(
        messages[2].contains("24% (crossed 25% threshold)"),
        "{}",
        messages[2]
    );
}

#[tokio::test]
async fn skips_disabled_unreadable_stale_estimated_and_unlimited_periods() {
    let mut fixture = setup_lead(&["codex", "claude", "cursor"]).await;
    let now = Utc::now();
    let reset_ms = (now + Duration::hours(4)).timestamp_millis();

    // Fresh cache, but every entry must be filtered out:
    // - devin: disabled (not in enabled_providers)
    // - codex: status = error
    // - cursor: estimated reading
    // - claude: amount-only without limitAmount (no remainingPercent)
    set_cache(
        &mut fixture,
        Instant::now(),
        json!([
            {
                "provider": "devin",
                "accountId": "default",
                "status": "ok",
                "updatedAt": now.timestamp_millis(),
                "windows": [{"label": "Daily", "usedPercent": 95.0, "resetsAt": reset_ms}]
            },
            {
                "provider": "codex",
                "accountId": "default",
                "status": "error",
                "updatedAt": now.timestamp_millis(),
                "error": "unavailable",
                "windows": [{"label": "5 Hour", "usedPercent": 95.0, "resetsAt": reset_ms}]
            },
            {
                "provider": "cursor",
                "accountId": "default",
                "status": "ok",
                "updatedAt": now.timestamp_millis(),
                "dataQuality": "estimated",
                "windows": [{"label": "Month", "usedPercent": 95.0, "resetsAt": reset_ms}]
            },
            {
                "provider": "claude",
                "accountId": "default",
                "status": "ok",
                "updatedAt": now.timestamp_millis(),
                "amounts": [{"label": "Credits", "remainingAmount": 12.0}]
            }
        ]),
    );
    deliver_thresholds(&mut fixture, now).await;
    assert!(wake_texts(&fixture).is_empty());

    // Stale cache (fetched beyond TTL) must also be skipped even for valid ok readings.
    set_cache(
        &mut fixture,
        Instant::now() - AGENT_QUOTA_CACHE_TTL - std::time::Duration::from_secs(5),
        json!([{
            "provider": "codex",
            "accountId": "default",
            "status": "ok",
            "updatedAt": (now - Duration::minutes(20)).timestamp_millis(),
            "windows": [{"label": "5 Hour", "usedPercent": 95.0, "resetsAt": reset_ms}]
        }]),
    );
    assert_eq!(
        fixture.actor.evaluate_quota_thresholds(now).await.unwrap(),
        0
    );
}

#[tokio::test]
async fn alert_includes_account_period_remaining_reset_and_pace_estimate() {
    let mut fixture = setup_lead(&["codex"]).await;
    let now_ms = 1_700_000_000_000_i64;
    let hour = 3_600_000_i64;
    let reset_ms = now_ms + 10 * hour;
    let now = DateTime::from_timestamp_millis(now_ms).unwrap();

    // Baseline reading 1 hour ago (10% used) so current reading (50% used)
    // yields an estimated remaining time of 1h 15m limited by pace.
    fixture.actor.note_quota_pace(&snapshot_payload(json!([{
        "provider": "codex",
        "accountId": "work",
        "status": "ok",
        "updatedAt": now_ms - hour,
        "windows": [{"label": "5 Hour", "usedPercent": 10.0, "resetsAt": reset_ms}]
    }])));
    set_cache(
        &mut fixture,
        Instant::now(),
        json!([{
            "provider": "codex",
            "accountId": "work",
            "status": "ok",
            "updatedAt": now_ms,
            "windows": [{"label": "5 Hour", "usedPercent": 50.0, "resetsAt": reset_ms}]
        }]),
    );
    deliver_thresholds(&mut fixture, now).await;
    let messages = wake_texts(&fixture);
    assert_eq!(messages.len(), 1);
    let body = &messages[0];
    let reset_iso = DateTime::from_timestamp_millis(reset_ms)
        .unwrap()
        .to_rfc3339();
    assert!(body.contains("codex (work) 5 Hour:"), "{body}");
    assert!(body.contains("50% (crossed 50% threshold)"), "{body}");
    assert!(body.contains(&format!("resets {reset_iso}")), "{body}");
    assert!(
        body.contains("runs out before reset (~1h 15m (limited by pace))"),
        "{body}"
    );
}

#[tokio::test]
async fn threshold_alerts_do_not_duplicate_across_host_restart() {
    let dir = tempfile::tempdir().unwrap();
    let now = Utc::now();
    let reset_ms = (now + Duration::hours(4)).timestamp_millis();
    let bot_id = uuid::Uuid::new_v4().to_string();
    let chat_id = uuid::Uuid::new_v4().to_string();

    let (app1, _) = ClientHandle::test_channels();
    let mut actor1 = test_actor(
        &dir,
        HashMap::from([(1, local_client(app1))]),
        HashMap::new(),
    )
    .await;
    actor1
        .runtime_store
        .create_management_session(
            &chat_id,
            alera_core::management_acp::ManagementProvider::Codex,
            "Chat",
            true,
        )
        .await
        .unwrap();
    actor1
        .runtime_store
        .edit_management_bots(None, |all| {
            all.bots.push(ManagementBot {
                id: bot_id.clone(),
                name: "Lead".into(),
                session_ids: vec![chat_id.clone()],
                own_session_ids: vec![chat_id.clone()],
                home_session_id: Some(chat_id.clone()),
                ..Default::default()
            });
            Ok(())
        })
        .await
        .unwrap();
    actor1
        .runtime_store
        .set_room_lead(Some(&bot_id))
        .await
        .unwrap();
    actor1
        .runtime_store
        .set_agent_quota_settings(RuntimeAgentQuotaSettings {
            enabled_providers: vec!["codex".into()],
            ..RuntimeAgentQuotaSettings::default()
        })
        .await
        .unwrap();
    let payload = snapshot_payload(json!([{
        "provider": "codex",
        "accountId": "default",
        "status": "ok",
        "updatedAt": now.timestamp_millis(),
        "windows": [{"label": "5 Hour", "usedPercent": 78.0, "resetsAt": reset_ms}]
    }]));
    actor1.agent_quota_cache = Some((Instant::now(), 0, payload.clone()));
    assert_eq!(actor1.evaluate_quota_thresholds(now).await.unwrap(), 1);
    let queued = actor1
        .runtime_store
        .queued_quota_threshold_alerts()
        .await
        .unwrap();
    assert_eq!(queued.len(), 1);
    // Simulate a crash mid-send so restart must mark it uncertain and never resend.
    actor1
        .runtime_store
        .claim_quota_threshold_alerts(&[queued[0].id.clone()], now)
        .await
        .unwrap();
    drop(actor1);

    let (app2, _) = ClientHandle::test_channels();
    let mut actor2 = test_actor(
        &dir,
        HashMap::from([(1, local_client(app2))]),
        HashMap::new(),
    )
    .await;
    actor2
        .runtime_store
        .settle_interrupted_quota_threshold_alerts()
        .await
        .unwrap();
    assert!(actor2
        .runtime_store
        .queued_quota_threshold_alerts()
        .await
        .unwrap()
        .is_empty());
    actor2.agent_quota_cache = Some((Instant::now(), 0, payload));
    assert_eq!(actor2.evaluate_quota_thresholds(now).await.unwrap(), 0);
    assert!(actor2
        .runtime_store
        .queued_quota_threshold_alerts()
        .await
        .unwrap()
        .is_empty());
}

#[tokio::test]
async fn quota_threshold_alert_emits_management_session_changed_without_content() {
    use crate::terminal_host::client::ClientFrame;
    use crate::terminal_host::server::ClientState;

    let mut fixture = setup_lead(&["codex"]).await;
    let (app, mut app_rx) = ClientHandle::test_channels();
    fixture
        .actor
        .clients
        .insert(99, ClientState::local(app, true));
    let now = Utc::now();
    let reset_ms = (now + Duration::hours(4)).timestamp_millis();
    set_cache(
        &mut fixture,
        Instant::now(),
        json!([{
            "provider": "codex",
            "accountId": "default",
            "status": "ok",
            "updatedAt": now.timestamp_millis(),
            "windows": [{"label": "5 Hour", "usedPercent": 78.0, "resetsAt": reset_ms}]
        }]),
    );
    deliver_thresholds(&mut fixture, now).await;
    assert_eq!(wake_texts(&fixture).len(), 1);
    let mut seen = Vec::new();
    while let Ok(frame) = app_rx.try_recv() {
        let inner = match frame {
            ClientFrame::OrderedControl { frame, .. } => *frame,
            other => other,
        };
        let value = match inner {
            ClientFrame::SharedJson(shared) => shared.value().clone(),
            ClientFrame::Json(value) => value,
            _ => continue,
        };
        if value["event"] == "managementSessionChanged" {
            seen.push(value);
        }
    }
    assert_eq!(seen.len(), 1);
    assert_eq!(
        seen[0]["payload"],
        json!({"managementSessionId": fixture.chat})
    );
    assert!(!seen[0].to_string().contains("25% threshold"));
}

#[tokio::test]
async fn early_run_out_above_75_percent_alerts_once_per_reset_cycle() {
    let mut fixture = setup_lead(&["codex"]).await;
    let now = Utc::now();
    let reset_ms = (now + Duration::hours(4)).timestamp_millis();
    // Rapid burn: 0% -> 20% in 15 minutes leaves 80% remaining (> 75%) while
    // predicting exhaustion well before the 4-hour reset.
    let read = |used: f64, at: DateTime<Utc>| {
        json!([{
            "provider": "codex",
            "accountId": "default",
            "status": "ok",
            "updatedAt": at.timestamp_millis(),
            "windows": [{"label": "5 Hour", "usedPercent": used, "resetsAt": reset_ms}]
        }])
    };
    fixture
        .actor
        .note_quota_pace(&snapshot_payload(read(0.0, now - Duration::minutes(15))));
    set_cache(&mut fixture, Instant::now(), read(20.0, now));
    deliver_thresholds(&mut fixture, now).await;
    let first = wake_texts(&fixture);
    assert_eq!(first.len(), 1);
    assert!(first[0].contains("runs out before reset"), "{}", first[0]);
    assert!(first[0].contains("80%"), "{}", first[0]);

    fixture
        .actor
        .management_agent
        .test_end_turn(&fixture.generation);

    // Same reset cycle must not repeat the run-out alert.
    set_cache(
        &mut fixture,
        Instant::now(),
        read(22.0, now + Duration::minutes(1)),
    );
    deliver_thresholds(&mut fixture, now + Duration::minutes(1)).await;
    assert_eq!(wake_texts(&fixture).len(), 1);
}
