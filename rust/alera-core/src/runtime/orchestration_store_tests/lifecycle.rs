use super::support::{store, task};
use super::*;

#[tokio::test]
async fn authorized_heartbeat_skips_same_second_replays_and_rejects_stale_authority() {
    let (_dir, store) = store().await;
    let task = store
        .create_orchestration_task(task("work", vec![]))
        .await
        .unwrap();
    let dispatch = store
        .create_orchestration_dispatch(&task.id, "worker")
        .await
        .unwrap();

    sqlx::query("CREATE TABLE heartbeat_audit(at TEXT NOT NULL)")
        .execute(store.pool())
        .await
        .unwrap();
    sqlx::query("CREATE TRIGGER heartbeat_write AFTER UPDATE OF last_heartbeat_at ON orchestrationDispatchContexts BEGIN INSERT INTO heartbeat_audit VALUES(NEW.last_heartbeat_at); END")
        .execute(store.pool()).await.unwrap();
    for _ in 0..128 {
        assert!(store
            .record_authorized_orchestration_heartbeat(&task.id, &dispatch.id, "worker")
            .await
            .unwrap());
    }
    // The exact number depends on crossing a second boundary, but every
    // persisted timestamp must be distinct across this burst.
    let (writes, distinct): (i64, i64) =
        sqlx::query_as("SELECT COUNT(*), COUNT(DISTINCT at) FROM heartbeat_audit")
            .fetch_one(store.pool())
            .await
            .unwrap();
    assert!(writes > 0 && writes < 128, "writes: {writes}");
    assert_eq!(writes, distinct);

    // Untrusted or non-active heartbeats must be rejected without taking
    // the writer lock, including a stale worker from an earlier attempt.
    let failed = store
        .fail_orchestration_dispatch(&dispatch.id, "retry")
        .await
        .unwrap();
    let retry = store
        .create_orchestration_dispatch(&task.id, "replacement")
        .await
        .unwrap();
    let writer = store.pool().begin_with("BEGIN IMMEDIATE").await.unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(2), async {
        assert!(!store
            .record_authorized_orchestration_heartbeat(&task.id, &failed.id, "worker")
            .await
            .unwrap());
        assert!(!store
            .record_authorized_orchestration_heartbeat(&task.id, &retry.id, "worker")
            .await
            .unwrap());
        assert!(!store
            .record_authorized_orchestration_heartbeat("other-task", &retry.id, "replacement")
            .await
            .unwrap());
        assert!(!store
            .record_authorized_orchestration_heartbeat(&task.id, "missing", "replacement")
            .await
            .unwrap());
    })
    .await
    .expect("invalid heartbeat must remain read-only");
    writer.rollback().await.unwrap();
    assert_eq!(
        store
            .orchestration_dispatch_by_id(&retry.id)
            .await
            .unwrap()
            .unwrap()
            .last_heartbeat_at,
        None
    );
    assert!(store
        .record_authorized_orchestration_heartbeat(&task.id, &retry.id, "replacement")
        .await
        .unwrap());
}

#[tokio::test]
async fn worker_done_replay_reads_only_status_and_preserves_payload_and_dependencies() {
    let (_dir, store) = store().await;
    let root = store
        .create_orchestration_task(task(&"s".repeat(128 * 1024), vec![]))
        .await
        .unwrap();
    let child = store
        .create_orchestration_task(task("dependent", vec![root.id.clone()]))
        .await
        .unwrap();
    let dispatch = store
        .create_orchestration_dispatch(&root.id, "worker")
        .await
        .unwrap();
    let result = "r".repeat(128 * 1024);
    assert_eq!(
        store
            .apply_orchestration_worker_done(&root.id, &dispatch.id, "worker", || {
                WorkerDoneResult::Completed(result.clone())
            })
            .await
            .unwrap(),
        WorkerDoneOutcome::Completed
    );
    assert_eq!(
        store
            .orchestration_task_by_id(&child.id)
            .await
            .unwrap()
            .unwrap()
            .status,
        OrchestrationTaskStatus::Ready
    );
    assert_eq!(
        store
            .orchestration_dispatch_by_id(&dispatch.id)
            .await
            .unwrap()
            .unwrap()
            .status,
        OrchestrationDispatchStatus::Completed
    );
    let writer = store.pool().begin_with("BEGIN IMMEDIATE").await.unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(2), async {
        for _ in 0..32 {
            assert_eq!(
                store
                    .apply_orchestration_worker_done(&root.id, &dispatch.id, "worker", || panic!(
                        "completed replay must not rebuild result"
                    ))
                    .await
                    .unwrap(),
                WorkerDoneOutcome::AlreadyCompleted
            );
        }
        for (task_id, dispatch_id, handle) in [
            (root.id.as_str(), dispatch.id.as_str(), "wrong"),
            (child.id.as_str(), dispatch.id.as_str(), "worker"),
            (root.id.as_str(), "missing", "worker"),
        ] {
            assert_eq!(
                store
                    .apply_orchestration_worker_done(task_id, dispatch_id, handle, || panic!(
                        "rejected result must not be built"
                    ))
                    .await
                    .unwrap(),
                WorkerDoneOutcome::Ignored
            );
        }
    })
    .await
    .expect("replays and invalid completions must remain read-only");
    writer.rollback().await.unwrap();
    let refreshed = store
        .orchestration_task_by_id(&root.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(refreshed.spec.len(), 128 * 1024);
    assert_eq!(refreshed.result.as_deref(), Some(result.as_str()));
}

#[tokio::test]
async fn concurrent_worker_done_failures_consume_budget_only_once_per_attempt() {
    let (_dir, store) = store().await;
    let root = store
        .create_orchestration_task(task("work", vec![]))
        .await
        .unwrap();
    let child = store
        .create_orchestration_task(task("dependent", vec![root.id.clone()]))
        .await
        .unwrap();
    for attempt in 1..=3 {
        let dispatch = store
            .create_orchestration_dispatch(&root.id, "worker")
            .await
            .unwrap();
        let (a, b) = tokio::join!(
            store.apply_orchestration_worker_done(&root.id, &dispatch.id, "worker", || {
                WorkerDoneResult::Failed("failed A".into())
            }),
            store.apply_orchestration_worker_done(&root.id, &dispatch.id, "worker", || {
                WorkerDoneResult::Failed("failed B".into())
            }),
        );
        let outcomes = [a.unwrap(), b.unwrap()];
        assert!(
            outcomes.contains(&WorkerDoneOutcome::Failed {
                failure_count: attempt
            }),
            "{outcomes:?}"
        );
        assert!(
            outcomes.contains(&WorkerDoneOutcome::Ignored),
            "{outcomes:?}"
        );
        assert_eq!(
            store
                .orchestration_dispatch_by_id(&dispatch.id)
                .await
                .unwrap()
                .unwrap()
                .failure_count,
            attempt
        );
    }
    assert_eq!(
        store
            .orchestration_task_by_id(&root.id)
            .await
            .unwrap()
            .unwrap()
            .status,
        OrchestrationTaskStatus::Failed
    );
    assert_eq!(
        store
            .orchestration_task_by_id(&child.id)
            .await
            .unwrap()
            .unwrap()
            .status,
        OrchestrationTaskStatus::Failed
    );
}

#[tokio::test]
async fn worker_done_revalidates_newest_active_dispatch_inside_write_reservation() {
    let (_dir, store) = store().await;
    let root = store
        .create_orchestration_task(task("work", vec![]))
        .await
        .unwrap();
    let old = store
        .create_orchestration_dispatch(&root.id, "worker")
        .await
        .unwrap();
    // A concurrent state transition (or a legacy duplicate active context)
    // must not let an old preflight complete the new worker's assignment.
    let mut writer = store.pool().begin_with("BEGIN IMMEDIATE").await.unwrap();
    sqlx::query("INSERT INTO orchestrationDispatchContexts(id,task_id,assignee_handle,status,workspace_id,coordinator_handle) VALUES('newer',?,'replacement','dispatched','workspace_1','coord')")
        .bind(&root.id).execute(&mut *writer).await.unwrap();
    let reader = store.clone();
    let task_id = root.id.clone();
    let old_id = old.id.clone();
    let apply = tokio::spawn(async move {
        reader
            .apply_orchestration_worker_done(&task_id, &old_id, "worker", || {
                panic!("superseded preflight must not build a result")
            })
            .await
    });
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    assert!(
        !apply.is_finished(),
        "active preflight should wait for the write reservation"
    );
    writer.commit().await.unwrap();
    assert_eq!(apply.await.unwrap().unwrap(), WorkerDoneOutcome::Ignored);
    assert_eq!(
        store
            .orchestration_task_by_id(&root.id)
            .await
            .unwrap()
            .unwrap()
            .status,
        OrchestrationTaskStatus::Dispatched
    );
    assert_eq!(
        store
            .active_orchestration_dispatch_for_task(&root.id)
            .await
            .unwrap()
            .unwrap()
            .id,
        "newer"
    );
}
