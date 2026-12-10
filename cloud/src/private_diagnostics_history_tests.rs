use super::*;
use crate::{database::DatabaseDriver, mcp_websocket::TransportSnapshot, mobile_relay::LivePeers};

fn fixture() -> (tempfile::TempDir, Scope) {
    let directory = tempfile::tempdir().unwrap();
    let db = directory.path().join("fixture.sqlite");
    fs::write(&db, b"fixture").unwrap();
    let scope = Scope::new(
        DatabaseDriver::Sqlite,
        "127.0.0.1:6769".parse().unwrap(),
        Some(&db),
    )
    .unwrap();
    (directory, scope)
}

fn policy() -> Policy {
    Policy {
        keep_samples: 4,
        socket_percent: 80,
        queue_percent: 80,
        rejected_per_minute: 10,
        write_failures_per_minute: 3,
        renewal_failures_per_minute: 0,
    }
}

fn observation(n: u64, busy: bool) -> RelayObservation {
    let mut transport = TransportSnapshot {
        uptime_millis: n * 60_000,
        ..Default::default()
    };
    transport.totals.admitted_runtimes = n * 90;
    transport.totals.rejected.credential = n * 10;
    transport.totals.upgrade_attempts = n * 100;
    transport.totals.received_binary_bytes = n * 60_000;
    transport.totals.sent_binary_bytes = n * 120_000;
    transport.totals.write_errors = n * 3;
    RelayObservation {
        peers: LivePeers {
            runtimes: 1,
            mobiles: 2,
            ready_mobiles: 1,
            charged_bytes: if busy { 90 } else { 10 },
            byte_limit: 100,
        },
        occupied_socket_slots: if busy { 9 } else { 3 },
        socket_limit: 10,
        transport: Some(transport),
    }
}

fn sample(writer: &Writer, policy: Policy, time: i64, n: u64, busy: bool) {
    let relay = observation(n, busy);
    writer.publish(time, true, Some(relay)).unwrap();
    publish(writer, policy, time, relay).unwrap();
}

fn rule(report: &Value, name: &str) -> Value {
    report["alerts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|rule| rule["rule"] == name)
        .unwrap()["state"]
        .clone()
}

fn event_kinds(report: &Value, name: &str) -> Vec<String> {
    report["alertEvents"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|event| event["rule"] == name)
        .map(|event| event["kind"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn alert_events_survive_retention_and_restart_without_false_recovery() {
    let (directory, scope) = fixture();
    let writer = Writer::new(directory.path(), scope.clone()).unwrap();
    let p = policy();
    for n in 1..=4 {
        sample(&writer, p, 100 + 60 * (n as i64 - 1), n, true);
    }
    let report = read(&writer.managed, &scope, 281).unwrap();
    assert_eq!(
        event_kinds(&report, "socketUtilizationPercent"),
        ["activated"]
    );
    sample(&writer, p, 340, 5, false);
    let report = read(&writer.managed, &scope, 341).unwrap();
    assert_eq!(
        event_kinds(&report, "socketUtilizationPercent"),
        ["cleared", "activated"]
    );
    for n in 6..=8 {
        sample(&writer, p, 100 + 60 * (n as i64 - 1), n, true);
    }
    writer.publish(521, false, None).unwrap();
    let report = read(&writer.managed, &scope, 522).unwrap();
    assert_eq!(rule(&report, "socketUtilizationPercent"), "unknown");
    assert_eq!(
        event_kinds(&report, "socketUtilizationPercent"),
        ["activated", "cleared", "activated"]
    );
    drop(writer);
    let writer = Writer::new(directory.path(), scope.clone()).unwrap();
    sample(&writer, p, 580, 1, true);
    let report = read(&writer.managed, &scope, 581).unwrap();
    assert_eq!(
        event_kinds(&report, "socketUtilizationPercent"),
        ["interrupted", "activated", "cleared", "activated"]
    );
    assert_eq!(report["samples"].as_array().unwrap().len(), 4);
    assert_eq!(report["alertEvents"][0]["observedAt"], 580);
    assert!(!report.to_string().contains(&writer.instance_id.to_string()));
}

#[test]
fn changed_thresholds_require_new_samples_and_legacy_history_is_readable() {
    let (directory, scope) = fixture();
    let writer = Writer::new(directory.path(), scope.clone()).unwrap();
    let p = policy();
    for n in 1..=3 {
        sample(&writer, p, 100 + 60 * (n as i64 - 1), n, true);
    }
    let path = writer.managed.join(FILE);
    let mut legacy: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    legacy.as_object_mut().unwrap().remove("events");
    legacy.as_object_mut().unwrap().remove("alertEpoch");
    fs::write(&path, serde_json::to_vec(&legacy).unwrap()).unwrap();
    let report = read(&writer.managed, &scope, 221).unwrap();
    assert_eq!(rule(&report, "socketUtilizationPercent"), "active");
    assert!(report["alertEvents"].as_array().unwrap().is_empty());
    let changed = Policy {
        socket_percent: 85,
        ..p
    };
    sample(&writer, changed, 280, 4, true);
    let report = read(&writer.managed, &scope, 281).unwrap();
    assert_eq!(
        rule(&report, "socketUtilizationPercent"),
        "insufficientData"
    );
    assert_eq!(
        event_kinds(&report, "socketUtilizationPercent"),
        ["configurationChanged"]
    );
    sample(&writer, changed, 340, 5, true);
    assert_eq!(
        rule(
            &read(&writer.managed, &scope, 341).unwrap(),
            "socketUtilizationPercent"
        ),
        "insufficientData"
    );
    sample(&writer, changed, 400, 6, true);
    let report = read(&writer.managed, &scope, 401).unwrap();
    assert_eq!(rule(&report, "socketUtilizationPercent"), "active");
    assert_eq!(
        event_kinds(&report, "socketUtilizationPercent"),
        ["activated", "configurationChanged"]
    );
}

#[test]
fn retention_rates_and_consecutive_alerts_use_only_completed_intervals() {
    let (directory, scope) = fixture();
    let writer = Writer::new(directory.path(), scope.clone()).unwrap();
    let p = policy();
    assert_eq!(
        read(&writer.managed, &scope, 100).unwrap()["state"],
        "unavailable"
    );
    sample(&writer, p, 100, 1, true);
    sample(&writer, p, 160, 2, true);
    sample(&writer, p, 220, 3, true);
    let report = read(&writer.managed, &scope, 221).unwrap();
    assert_eq!(rule(&report, "socketUtilizationPercent"), "active");
    assert_eq!(rule(&report, "queueUtilizationPercent"), "active");
    assert_eq!(rule(&report, "rejectedPerMinute"), "insufficientData");
    sample(&writer, p, 280, 4, true);
    let report = read(&writer.managed, &scope, 281).unwrap();
    assert_eq!(rule(&report, "rejectedPerMinute"), "active");
    assert_eq!(rule(&report, "writeFailuresPerMinute"), "active");
    assert_eq!(rule(&report, "renewalFailuresPerMinute"), "disabled");
    let interval = &report["samples"][1]["interval"];
    assert_eq!(interval["admissionSuccessPercent"], 90.0);
    assert_eq!(interval["receivedBytesPerSecond"], 1000.0);
    assert_eq!(interval["sentBytesPerSecond"], 2000.0);
    assert_eq!(interval["rejectedPerMinute"], 10.0);
    sample(&writer, p, 340, 5, false);
    let report = read(&writer.managed, &scope, 341).unwrap();
    assert_eq!(report["samples"].as_array().unwrap().len(), 4);
    assert_eq!(report["samples"][0]["observedAt"], 160);
    assert!(report["samples"][0]["interval"].is_null());
    assert_eq!(rule(&report, "socketUtilizationPercent"), "normal");
    assert_eq!(rule(&report, "queueUtilizationPercent"), "normal");
    assert!(!report.to_string().contains(&writer.instance_id.to_string()));
    assert!(!report.to_string().contains("fixture.sqlite"));
}

#[test]
fn restart_gap_counter_reset_and_stopped_server_do_not_invent_rates_or_alerts() {
    let (directory, scope) = fixture();
    let writer = Writer::new(directory.path(), scope.clone()).unwrap();
    let p = policy();
    for n in 1..=4 {
        sample(&writer, p, 100 + 60 * (n as i64 - 1), n, true);
    }
    writer.publish(281, false, None).unwrap();
    let report = read(&writer.managed, &scope, 282).unwrap();
    assert_eq!(report["state"], "stale");
    assert_eq!(rule(&report, "socketUtilizationPercent"), "unknown");
    drop(writer);
    let writer = Writer::new(directory.path(), scope.clone()).unwrap();
    sample(&writer, p, 340, 1, true);
    let report = read(&writer.managed, &scope, 341).unwrap();
    assert_eq!(report["samples"][3]["continuous"], false);
    assert!(report["samples"][3]["interval"].is_null());
    assert_eq!(
        rule(&report, "socketUtilizationPercent"),
        "insufficientData"
    );
    sample(&writer, p, 520, 4, true);
    let report = read(&writer.managed, &scope, 521).unwrap();
    assert_eq!(report["samples"][3]["continuous"], false);
    sample(&writer, p, 580, 1, true);
    let report = read(&writer.managed, &scope, 581).unwrap();
    assert!(report["samples"][3]["interval"].is_null());
    assert_eq!(rule(&report, "rejectedPerMinute"), "insufficientData");
    assert_eq!(
        read(&writer.managed, &scope, 600).unwrap()["state"],
        "stale"
    );
}

#[test]
fn invalid_policy_manual_file_scope_mismatch_and_clock_rollback_are_safe() {
    let (directory, scope) = fixture();
    let writer = Writer::new(directory.path(), scope.clone()).unwrap();
    let p = policy();
    let mut invalid = p;
    invalid.keep_samples = MAX_SAMPLES + 1;
    assert!(publish(&writer, invalid, 100, observation(1, true)).is_err());
    let path = writer.managed.join(FILE);
    fs::write(&path, b"manual").unwrap();
    assert!(publish(&writer, p, 100, observation(1, true)).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"manual");
    fs::remove_file(&path).unwrap();
    sample(&writer, p, 100, 1, true);
    let bytes = fs::read(&path).unwrap();
    assert!(publish(&writer, p, 100, observation(2, true)).is_err());
    assert!(publish(&writer, p, 99, observation(2, true)).is_err());
    assert_eq!(fs::read(&path).unwrap(), bytes);
    let mut wrong = scope.clone();
    wrong.bind.set_port(6770);
    let report = read(&writer.managed, &wrong, 101).unwrap();
    assert_eq!(report["state"], "scopeMismatch");
    assert!(report["samples"].as_array().unwrap().is_empty());
}

#[cfg(unix)]
#[test]
fn refuses_symlink_history_without_replacing_target() {
    use std::os::unix::fs::symlink;
    let (directory, scope) = fixture();
    let writer = Writer::new(directory.path(), scope).unwrap();
    let target = directory.path().join("manual.json");
    fs::write(&target, b"manual").unwrap();
    symlink(&target, writer.managed.join(FILE)).unwrap();
    assert!(publish(&writer, policy(), 100, observation(1, true)).is_err());
    assert_eq!(fs::read(&target).unwrap(), b"manual");
}

#[tokio::test]
async fn scheduled_writer_publishes_history_and_marks_stop_without_losing_it() {
    let (directory, scope) = fixture();
    let mut writer = Writer::new(directory.path(), scope.clone()).unwrap();
    writer.history_policy = Some(policy());
    let managed = writer.managed.clone();
    let (stop, task) = writer.spawn(crate::mcp_websocket::RelayMonitor::new(64));
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let report = read(&managed, &scope, chrono::Utc::now().timestamp()).unwrap();
            if report["state"] == "fresh" {
                let samples = report["samples"].as_array().unwrap();
                assert_eq!(samples.len(), 1);
                assert_eq!(samples[0]["socketSlots"], 0);
                assert!(samples[0]["interval"].is_null());
                assert_eq!(
                    rule(&report, "socketUtilizationPercent"),
                    "insufficientData"
                );
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    stop.send(()).unwrap();
    task.await.unwrap();
    let report = read(&managed, &scope, chrono::Utc::now().timestamp()).unwrap();
    assert_eq!(report["state"], "stale");
    assert_eq!(report["samples"].as_array().unwrap().len(), 1);
    assert_eq!(rule(&report, "socketUtilizationPercent"), "unknown");
}
