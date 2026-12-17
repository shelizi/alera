use super::*;
use crate::sqlite_store::SqliteStore;

fn policy() -> Policy {
    Policy {
        interval: Duration::from_secs(60),
        max_age: Duration::from_secs(600),
        keep: 7,
        max_bytes: 10 * 1024 * 1024,
    }
}

async fn fixture() -> (tempfile::TempDir, PathBuf, PathBuf, SqliteStore) {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source.sqlite");
    let root = dir.path().join("backups");
    private_directory(&root).unwrap();
    let store = SqliteStore::open(&source).await.unwrap();
    (dir, source, root, store)
}

#[tokio::test]
async fn actual_scheduler_reports_success_and_failure_without_losing_backup() {
    let (_dir, source, root, store) = fixture().await;
    let schedule = Schedule::new(&source, &root, policy()).unwrap();
    let health = schedule.health();
    let (stop, task) = schedule.spawn();
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let status = serde_json::to_value(health.snapshot()).unwrap();
            if status["state"] == "waiting" {
                assert_eq!(status["successfulChecks"], 1);
                assert_eq!(status["failureAlert"], false);
                assert!(status["nextAttemptAt"].is_i64());
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    stop.send(()).unwrap();
    task.await.unwrap();
    let mut settings = policy();
    settings.max_bytes = 1;
    let schedule = Schedule::new(&source, &root, settings).unwrap();
    let before = schedule.snapshots().unwrap();
    assert_eq!(before.len(), 1);
    let health = schedule.health();
    let (stop, task) = schedule.spawn();
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let status = serde_json::to_value(health.snapshot()).unwrap();
            if status["state"] == "retrying" {
                assert_eq!(status["failedChecks"], 1);
                assert_eq!(status["consecutiveFailures"], 1);
                assert_eq!(status["failureAlert"], true);
                assert!(status["nextAttemptAt"].is_i64());
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    stop.send(()).unwrap();
    task.await.unwrap();
    let schedule = Schedule::new(&source, &root, policy()).unwrap();
    assert_eq!(schedule.snapshots().unwrap(), before);
    store.close().await;
}

#[tokio::test]
async fn first_backup_is_immediate_and_restart_respects_interval() {
    let (_dir, source, root, store) = fixture().await;
    let schedule = Schedule::new(&source, &root, policy()).unwrap();
    assert_eq!(schedule.run_once(1000).await.unwrap(), policy().interval);
    let first = schedule.snapshots().unwrap();
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].timestamp, 1000);
    drop(schedule);
    let schedule = Schedule::new(&source, &root, policy()).unwrap();
    assert_eq!(
        schedule.run_once(1020).await.unwrap(),
        Duration::from_secs(40)
    );
    assert_eq!(schedule.snapshots().unwrap(), first);
    assert_eq!(schedule.run_once(1060).await.unwrap(), policy().interval);
    assert_eq!(schedule.snapshots().unwrap().len(), 2);
    store.close().await;
}

#[tokio::test]
async fn retention_limits_count_without_touching_manual_or_incomplete_files() {
    let (_dir, source, root, store) = fixture().await;
    let mut settings = policy();
    settings.keep = 2;
    let schedule = Schedule::new(&source, &root, settings).unwrap();
    let manual = root.join("manual.sqlite");
    fs::write(&manual, b"manual").unwrap();
    let foreign = schedule.managed.join("manual.sqlite");
    fs::write(&foreign, b"do not touch").unwrap();
    let incomplete = schedule
        .managed
        .join("snapshot-00000000000000000001-AAAAAAAAAAAAAAAA");
    private_directory(&incomplete).unwrap();
    fs::write(incomplete.join(DATABASE), b"incomplete").unwrap();
    let extra = schedule
        .managed
        .join("snapshot-00000000000000000002-BBBBBBBBBBBBBBBB");
    private_directory(&extra).unwrap();
    fs::write(extra.join(DATABASE), b"manual").unwrap();
    fs::write(
        extra.join(COMPLETE),
        extra.file_name().unwrap().to_str().unwrap(),
    )
    .unwrap();
    fs::write(extra.join("notes.txt"), b"keep").unwrap();
    for now in [1000, 1060, 1120] {
        schedule.run_once(now).await.unwrap();
    }
    let snapshots = schedule.snapshots().unwrap();
    assert_eq!(
        snapshots.iter().map(|s| s.timestamp).collect::<Vec<_>>(),
        [1060, 1120]
    );
    assert_eq!(fs::read(manual).unwrap(), b"manual");
    assert_eq!(fs::read(foreign).unwrap(), b"do not touch");
    assert_eq!(fs::read(incomplete.join(DATABASE)).unwrap(), b"incomplete");
    assert_eq!(fs::read(extra.join("notes.txt")).unwrap(), b"keep");
    store.close().await;
}

#[tokio::test]
async fn age_and_capacity_limits_keep_at_least_one_verified_snapshot() {
    let (_dir, source, root, store) = fixture().await;
    let schedule = Schedule::new(&source, &root, policy()).unwrap();
    schedule.run_once(1000).await.unwrap();
    let bytes = schedule.snapshots().unwrap()[0].bytes;
    drop(schedule);
    let mut settings = policy();
    settings.max_bytes = bytes;
    let schedule = Schedule::new(&source, &root, settings).unwrap();
    schedule.run_once(1060).await.unwrap();
    let snapshots = schedule.snapshots().unwrap();
    assert_eq!(snapshots.len(), 1);
    assert_eq!(snapshots[0].timestamp, 1060);
    assert!(snapshots[0].bytes <= settings.max_bytes);
    drop(schedule);
    settings.max_bytes = policy().max_bytes;
    settings.max_age = Duration::from_secs(90);
    let schedule = Schedule::new(&source, &root, settings).unwrap();
    schedule.run_once(1120).await.unwrap();
    assert_eq!(schedule.snapshots().unwrap().len(), 2);
    schedule.run_once(1180).await.unwrap();
    assert_eq!(
        schedule
            .snapshots()
            .unwrap()
            .iter()
            .map(|s| s.timestamp)
            .collect::<Vec<_>>(),
        [1120, 1180]
    );
    store.close().await;
}

#[tokio::test]
async fn failed_or_oversized_backup_never_prunes_the_previous_snapshot() {
    let (_dir, source, root, store) = fixture().await;
    let schedule = Schedule::new(&source, &root, policy()).unwrap();
    schedule.run_once(1000).await.unwrap();
    let previous = schedule.snapshots().unwrap();
    let bytes = fs::read(previous[0].directory.join(DATABASE)).unwrap();
    drop(schedule);
    let mut settings = policy();
    settings.keep = 1;
    settings.max_bytes = 1;
    let schedule = Schedule::new(&source, &root, settings).unwrap();
    assert!(schedule.run_once(1060).await.is_err());
    assert_eq!(schedule.snapshots().unwrap(), previous);
    assert_eq!(
        fs::read(previous[0].directory.join(DATABASE)).unwrap(),
        bytes
    );
    drop(schedule);
    let schedule = Schedule::new(&source, &root, policy()).unwrap();
    sqlx::query("CREATE TABLE incompatible(id INTEGER)")
        .execute(store.pool())
        .await
        .unwrap();
    assert!(schedule.run_once(1120).await.is_err());
    assert_eq!(schedule.snapshots().unwrap(), previous);
    store.close().await;
}

#[tokio::test]
async fn corrupted_recent_snapshot_is_replaced_even_before_next_due_time() {
    let (_dir, source, root, store) = fixture().await;
    let mut settings = policy();
    settings.keep = 1;
    let schedule = Schedule::new(&source, &root, settings).unwrap();
    schedule.run_once(1000).await.unwrap();
    let original = schedule.snapshots().unwrap();
    fs::write(original[0].directory.join(DATABASE), b"corrupt").unwrap();
    schedule.run_once(1001).await.unwrap();
    let snapshots = schedule.snapshots().unwrap();
    assert_eq!(snapshots.len(), 1);
    assert_eq!(snapshots[0].timestamp, 1001);
    sqlite_backup::verify(&snapshots[0].directory.join(DATABASE))
        .await
        .unwrap();
    store.close().await;
}

#[tokio::test]
async fn backup_namespace_is_exclusive_and_different_sources_are_isolated() {
    let (dir, source, root, store) = fixture().await;
    let schedule = Schedule::new(&source, &root, policy()).unwrap();
    assert!(Schedule::new(&source, &root, policy()).is_err());
    let second = dir.path().join("second.sqlite");
    let second_store = SqliteStore::open(&second).await.unwrap();
    let other = Schedule::new(&second, &root, policy()).unwrap();
    assert_ne!(schedule.managed, other.managed);
    schedule.run_once(1000).await.unwrap();
    other.run_once(1000).await.unwrap();
    assert_eq!(schedule.snapshots().unwrap().len(), 1);
    assert_eq!(other.snapshots().unwrap().len(), 1);
    drop(schedule);
    assert!(Schedule::new(&source, &root, policy()).is_ok());
    store.close().await;
    second_store.close().await;
}

#[test]
fn retry_backoff_is_bounded_and_filename_parser_is_strict() {
    let mut delay = MIN_RETRY;
    for seconds in [600, 1200, 2400, 3600, 3600] {
        delay = next_retry(delay, Duration::from_secs(86400));
        assert_eq!(delay, Duration::from_secs(seconds));
    }
    assert_eq!(
        next_retry(Duration::from_secs(300), Duration::from_secs(400)),
        Duration::from_secs(400)
    );
    assert_eq!(
        snapshot_time("snapshot-00000000000000001000-AAAAAAAAAAAAAAAA"),
        Some(1000)
    );
    for name in [
        "manual.sqlite",
        "snapshot-1-AAAAAAAAAAAAAAAA",
        "snapshot-00000000000000000001-../../outside",
        "snapshot-00000000000000000001-AAAA",
        "snapshot-99999999999999999999-AAAAAAAAAAAAAAAA",
    ] {
        assert_eq!(snapshot_time(name), None, "{name}");
    }
}

#[tokio::test]
async fn inventory_is_read_only_and_available_while_scheduler_holds_lock() {
    let (_dir, source, root, store) = fixture().await;
    let empty = inventory(&source, &root, policy()).unwrap();
    assert_eq!(empty["completedCount"], 0);
    assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
    let schedule = Schedule::new(&source, &root, policy()).unwrap();
    schedule.run_once(1000).await.unwrap();
    let previous = schedule.snapshots().unwrap();
    let report = inventory(&source, &root, policy()).unwrap();
    assert_eq!(report["completedCount"], 1);
    assert_eq!(report["latestCompletedAt"], 1000);
    assert_eq!(report["completedBytes"], previous[0].bytes);
    assert_eq!(report["verification"], "completionRecordsOnly");
    assert_eq!(report["snapshots"].as_array().unwrap().len(), 1);
    assert_eq!(schedule.snapshots().unwrap(), previous);
    store.close().await;
}

#[cfg(unix)]
#[tokio::test]
async fn symlink_and_nonprivate_backup_directories_fail_closed() {
    use std::os::unix::fs::{symlink, PermissionsExt};
    let (dir, source, root, store) = fixture().await;
    fs::set_permissions(&root, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(Schedule::new(&source, &root, policy()).is_err());
    fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
    let schedule = Schedule::new(&source, &root, policy()).unwrap();
    let foreign = dir.path().join("foreign");
    private_directory(&foreign).unwrap();
    let link = schedule
        .managed
        .join("snapshot-00000000000000000001-AAAAAAAAAAAAAAAA");
    symlink(&foreign, &link).unwrap();
    schedule.run_once(1000).await.unwrap();
    assert!(fs::symlink_metadata(link).unwrap().file_type().is_symlink());
    assert!(foreign.is_dir());
    store.close().await;
}
