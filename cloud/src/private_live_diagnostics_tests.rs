use super::*;
use crate::mobile_relay::LivePeers;

fn fixture() -> (tempfile::TempDir, Scope) {
    let directory = crate::private::test_directory::private_tempdir();
    let path = directory.path().join("source.sqlite");
    fs::write(&path, b"fixture").unwrap();
    let scope = Scope::new(
        DatabaseDriver::Sqlite,
        "127.0.0.1:6769".parse().unwrap(),
        Some(&path),
    )
    .unwrap();
    (directory, scope)
}

fn observation() -> RelayObservation {
    RelayObservation {
        peers: LivePeers {
            runtimes: 1,
            mobiles: 2,
            ready_mobiles: 1,
            charged_bytes: 1024,
            byte_limit: 64 * 1024 * 1024,
        },
        occupied_socket_slots: 4,
        socket_limit: 64,
        transport: None,
    }
}

#[test]
fn missing_fresh_stale_future_stopped_and_unavailable_are_distinct() {
    let (directory, scope) = fixture();
    let root = directory.path();
    assert_eq!(read(root, &scope, 100).unwrap()["state"], "unavailable");
    assert!(!root.join(DIRECTORY).exists());
    let writer = Writer::new(root, scope.clone()).unwrap();
    writer.publish(100, true, Some(observation())).unwrap();
    let report = read(root, &scope, 105).unwrap();
    assert_eq!(report["state"], "fresh");
    assert_eq!(report["liveWebSocketCount"], 3);
    assert_eq!(report["occupiedSocketSlots"], 4);
    assert_eq!(report["readyMobileConnections"], 1);
    assert_eq!(report["ageSeconds"], 5);
    // Old v1 records have no transport observations and must remain readable.
    assert!(report["transport"].is_null());
    for now in [99, 116] {
        let report = read(root, &scope, now).unwrap();
        assert_eq!(report["state"], "stale");
        assert!(report["liveWebSocketCount"].is_null());
    }
    writer.publish(116, true, None).unwrap();
    assert_eq!(read(root, &scope, 117).unwrap()["state"], "unavailable");
    writer.publish(117, false, None).unwrap();
    let report = read(root, &scope, 118).unwrap();
    assert_eq!(report["state"], "stopped");
    assert!(report["liveWebSocketCount"].is_null());
}

#[test]
fn writers_are_exclusive_and_source_and_port_mismatch_fail_closed() {
    let (directory, scope) = fixture();
    let root = directory.path();
    let writer = Writer::new(root, scope.clone()).unwrap();
    writer.publish(100, true, Some(observation())).unwrap();
    assert!(Writer::new(root, scope.clone()).is_err());
    let mut wrong = scope.clone();
    wrong.bind.set_port(6770);
    assert_eq!(read(root, &wrong, 101).unwrap()["state"], "scopeMismatch");
    let second = root.join("other.sqlite");
    fs::write(&second, b"other").unwrap();
    let other = Scope::new(DatabaseDriver::Sqlite, scope.bind, Some(&second)).unwrap();
    assert_eq!(read(root, &other, 101).unwrap()["state"], "scopeMismatch");
    drop(writer);
    assert!(Writer::new(root, wrong).is_err());
    assert!(Writer::new(root, other).is_err());
    let restarted = Writer::new(root, scope.clone()).unwrap();
    restarted.publish(102, true, Some(observation())).unwrap();
    assert_eq!(read(root, &scope, 102).unwrap()["state"], "fresh");
}

#[test]
fn unrecognized_manual_file_and_oversized_record_are_not_replaced() {
    let (directory, scope) = fixture();
    let writer = Writer::new(directory.path(), scope.clone()).unwrap();
    let record = writer.managed.join(RECORD);
    let manual = tempfile::NamedTempFile::new_in(&writer.managed).unwrap();
    fs::write(manual.path(), b"manual").unwrap();
    manual.persist(&record).unwrap();
    assert!(writer.publish(100, true, Some(observation())).is_err());
    assert_eq!(fs::read(&record).unwrap(), b"manual");
    fs::write(&record, vec![b'x'; MAX_BYTES as usize + 1]).unwrap();
    assert!(read(directory.path(), &scope, 100).is_err());
    assert!(writer.publish(100, true, Some(observation())).is_err());
}

#[tokio::test]
async fn spawned_writer_publishes_zero_as_fresh_and_marks_graceful_stop() {
    let (directory, scope) = fixture();
    let writer = Writer::new(directory.path(), scope.clone()).unwrap();
    let (stop, task) = writer.spawn(RelayMonitor::new(64));
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let report = read(directory.path(), &scope, chrono::Utc::now().timestamp()).unwrap();
            if report["state"] == "fresh" {
                assert_eq!(report["liveWebSocketCount"], 0);
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    stop.send(()).unwrap();
    task.await.unwrap();
    let report = read(directory.path(), &scope, chrono::Utc::now().timestamp()).unwrap();
    assert_eq!(report["state"], "stopped");
    assert!(report["liveWebSocketCount"].is_null());
}

#[test]
fn transport_report_preserves_unknown_and_reports_completed_outcomes() {
    let (directory, scope) = fixture();
    let writer = Writer::new(directory.path(), scope.clone()).unwrap();
    let mut relay = observation();
    let mut sample = TransportSnapshot {
        uptime_millis: 5000,
        ..Default::default()
    };
    sample.totals.upgrade_attempts = 4;
    sample.totals.admitted_runtimes = 1;
    sample.totals.rejected.policy = 1;
    sample.totals.renewal_attempts = 1;
    relay.transport = Some(sample);
    writer.publish(100, true, Some(relay)).unwrap();
    let report = read(directory.path(), &scope, 101).unwrap();
    let transport = &report["transport"];
    assert_eq!(transport["admissionSuccessPercent"], 50.0);
    assert_eq!(transport["pendingAdmissions"], 2);
    assert_eq!(transport["pendingRenewals"], 1);
    assert!(transport["renewalSuccessPercent"].is_null());
    assert!(transport["rate"].is_null());
    sample.uptime_millis = 10000;
    sample.totals.received_binary_bytes = 15000;
    sample.totals.sent_binary_bytes = 10000;
    sample.totals.renewal_acknowledged = 1;
    sample.rate = sample.rate_since(&relay.transport.unwrap());
    relay.transport = Some(sample);
    writer.publish(105, true, Some(relay)).unwrap();
    let report = read(directory.path(), &scope, 106).unwrap();
    assert_eq!(report["transport"]["renewalSuccessPercent"], 100.0);
    assert_eq!(report["transport"]["rate"]["sampleMillis"], 5000);
    assert_eq!(report["transport"]["rate"]["receivedBytesPerSecond"], 3000);
    assert_eq!(report["transport"]["rate"]["sentBytesPerSecond"], 2000);
    assert!(read(directory.path(), &scope, 121)
        .unwrap()
        .get("transport")
        .is_none());
}

#[test]
fn backup_scheduler_health_is_visible_only_in_current_running_scope() {
    let (directory, scope) = fixture();
    let tracker = backup_health::Tracker::default();
    tracker.begin(100);
    tracker.finish(101, false, Duration::from_secs(300));
    let writer = Writer::new(directory.path(), scope.clone()).unwrap();
    writer
        .publish_with_health(
            101,
            true,
            Some(observation()),
            None,
            Some(tracker.snapshot()),
        )
        .unwrap();
    let report = read(directory.path(), &scope, 102).unwrap();
    assert_eq!(report["backupScheduler"]["state"], "retrying");
    assert_eq!(report["backupScheduler"]["failureAlert"], true);
    assert_eq!(report["backupScheduler"]["nextAttemptAt"], 401);
    assert!(report["serverResources"].is_null());
    let stale = read(directory.path(), &scope, 117).unwrap();
    assert_eq!(stale["state"], "stale");
    assert!(stale["backupScheduler"].is_null());
    writer.publish(118, false, None).unwrap();
    assert!(read(directory.path(), &scope, 119).unwrap()["backupScheduler"].is_null());
}

#[test]
fn diagnostics_reject_nonloopback_and_ephemeral_port() {
    for bind in ["127.0.0.1:0", "192.0.2.1:6769", "0.0.0.0:6769"] {
        assert!(Scope::new(DatabaseDriver::Postgres, bind.parse().unwrap(), None).is_err());
    }
}

#[cfg(unix)]
#[test]
fn rejects_public_directories_and_symlinks() {
    use std::os::unix::fs::{symlink, PermissionsExt};
    let (directory, scope) = fixture();
    fs::set_permissions(directory.path(), fs::Permissions::from_mode(0o755)).unwrap();
    assert!(Writer::new(directory.path(), scope.clone()).is_err());
    fs::set_permissions(directory.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let other = crate::private::test_directory::private_tempdir();
    symlink(other.path(), directory.path().join(DIRECTORY)).unwrap();
    assert!(Writer::new(directory.path(), scope.clone()).is_err());
    assert!(read(directory.path(), &scope, 100).is_err());
}
