use super::super::{
    NewOrchestrationTask, OrchestrationDispatchStatus, OrchestrationGateStatus,
    OrchestrationTaskStatus, RuntimeStore,
};

async fn store() -> (tempfile::TempDir, RuntimeStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
    (dir, store)
}

/// A dispatched task whose lease has expired, i.e. a stalled worker.
async fn stalled_task(store: &RuntimeStore) -> String {
    let task = store
        .create_orchestration_task(NewOrchestrationTask {
            spec: "implement it".to_string(),
            task_title: None,
            display_name: None,
            deps: Vec::new(),
            parent_id: None,
            created_by_terminal_handle: Some("coord".to_string()),
            run_id: None,
            workspace_id: "ws".to_string(),
            coordinator_handle: "coord".to_string(),
            result_schema: None,
        })
        .await
        .unwrap();
    store
        .create_orchestration_dispatch(&task.id, "worker-1")
        .await
        .unwrap();
    // A threshold in the future expires everything currently dispatched.
    let stalled = store
        .stall_expired_orchestration_dispatches("2999-01-01 00:00:00")
        .await
        .unwrap();
    assert_eq!(stalled.len(), 1);
    task.id
}

#[tokio::test]
async fn a_stall_gate_leaves_the_dispatch_and_the_task_alone() {
    let (_dir, store) = store().await;
    let task_id = stalled_task(&store).await;

    let gate = store
        .create_orchestration_stall_gate(&task_id, "still alive?", &["Keep Waiting".to_string()])
        .await
        .unwrap();
    assert_eq!(gate.status, OrchestrationGateStatus::Pending);

    // The worker may still be running, so nothing about it may be reported as
    // finished: the task stays stalled and the dispatch keeps its status.
    let task = store
        .orchestration_task_by_id(&task_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(task.status, OrchestrationTaskStatus::Stalled);
    let dispatch = store
        .active_orchestration_dispatch_for_task(&task_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(dispatch.status, OrchestrationDispatchStatus::Stalled);
}

#[tokio::test]
async fn an_ordinary_gate_still_refuses_a_stalled_task() {
    let (_dir, store) = store().await;
    let task_id = stalled_task(&store).await;

    let error = store
        .create_orchestration_gate(&task_id, "choose", &[])
        .await
        .unwrap_err();
    assert!(
        error.to_string().contains("cannot be gated"),
        "unexpected error: {error}"
    );
}

#[tokio::test]
async fn opening_a_stall_gate_twice_reuses_the_pending_one() {
    let (_dir, store) = store().await;
    let task_id = stalled_task(&store).await;

    let first = store
        .create_orchestration_stall_gate(&task_id, "still alive?", &[])
        .await
        .unwrap();
    let second = store
        .create_orchestration_stall_gate(&task_id, "still alive?", &[])
        .await
        .unwrap();
    assert_eq!(first.id, second.id);
}

#[tokio::test]
async fn a_stall_gate_needs_a_stalled_task() {
    let (_dir, store) = store().await;
    let task = store
        .create_orchestration_task(NewOrchestrationTask {
            spec: "implement it".to_string(),
            task_title: None,
            display_name: None,
            deps: Vec::new(),
            parent_id: None,
            created_by_terminal_handle: Some("coord".to_string()),
            run_id: None,
            workspace_id: "ws".to_string(),
            coordinator_handle: "coord".to_string(),
            result_schema: None,
        })
        .await
        .unwrap();

    assert!(store
        .create_orchestration_stall_gate(&task.id, "still alive?", &[])
        .await
        .is_err());
}

#[tokio::test]
async fn resolved_stall_gates_are_reported_until_the_task_leaves_stalled() {
    let (_dir, store) = store().await;
    let task_id = stalled_task(&store).await;
    let gate = store
        .create_orchestration_stall_gate(&task_id, "still alive?", &[])
        .await
        .unwrap();
    assert!(store.resolved_stall_gates().await.unwrap().is_empty());

    store
        .resolve_orchestration_gate(&gate.id, "Keep Waiting")
        .await
        .unwrap();
    let pending = store.resolved_stall_gates().await.unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].resolution.as_deref(), Some("Keep Waiting"));

    store
        .resume_stalled_orchestration_dispatch(&task_id)
        .await
        .unwrap();
    // Once the task is out of stalled the decision has been acted on.
    assert!(store.resolved_stall_gates().await.unwrap().is_empty());
}

#[tokio::test]
async fn resuming_restarts_the_lease_instead_of_re_stalling() {
    let (_dir, store) = store().await;
    let task_id = stalled_task(&store).await;

    store
        .resume_stalled_orchestration_dispatch(&task_id)
        .await
        .unwrap();

    let task = store
        .orchestration_task_by_id(&task_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(task.status, OrchestrationTaskStatus::Dispatched);
    assert_eq!(task.stalled_at, None);
    let dispatch = store
        .active_orchestration_dispatch_for_task(&task_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(dispatch.status, OrchestrationDispatchStatus::Dispatched);
    assert!(store
        .stalled_orchestration_dispatch_for_task(&task_id)
        .await
        .unwrap()
        .is_none());
}

#[tokio::test]
async fn a_stalled_dispatch_is_reported_only_while_it_is_stalled() {
    let (_dir, store) = store().await;
    let task_id = stalled_task(&store).await;

    assert!(store
        .stalled_orchestration_dispatch_for_task(&task_id)
        .await
        .unwrap()
        .is_some());

    store
        .recover_stalled_orchestration_task(
            &task_id,
            OrchestrationTaskStatus::Ready,
            Some("coord"),
            "worker inspected and stopped",
            true,
        )
        .await
        .unwrap();
    assert!(store
        .stalled_orchestration_dispatch_for_task(&task_id)
        .await
        .unwrap()
        .is_none());
}

#[tokio::test]
async fn deadline_scans_skip_current_workers_and_recheck_after_concurrent_activity() {
    let (_dir, store) = store().await;
    let threshold = "2025-01-01 00:00:00";
    // Explicit times exercise the COALESCE fallback and strict boundary
    // for both lease and acceptance deadlines.
    for (id, status, activity, accepted, dispatched) in [
        (
            "fresh",
            "dispatched",
            Some("2026-01-01 00:00:00"),
            Some("2020-01-01 00:00:00"),
            Some("2020-01-01 00:00:00"),
        ),
        (
            "accepted",
            "dispatched",
            None,
            Some("2026-01-01 00:00:00"),
            Some("2020-01-01 00:00:00"),
        ),
        ("boundary", "dispatched", None, None, Some(threshold)),
        ("old", "dispatched", None, None, Some("2020-01-01 00:00:00")),
        (
            "race",
            "dispatched",
            Some("2020-01-01 00:00:00"),
            None,
            Some("2020-01-01 00:00:00"),
        ),
        (
            "startup-old",
            "awaiting_acceptance",
            None,
            None,
            Some("2020-01-01 00:00:00"),
        ),
        (
            "startup-boundary",
            "awaiting_acceptance",
            None,
            None,
            Some(threshold),
        ),
        (
            "closed",
            "completed",
            Some("2020-01-01 00:00:00"),
            None,
            Some("2020-01-01 00:00:00"),
        ),
    ] {
        let task_status = if status == "completed" {
            "completed"
        } else {
            "dispatched"
        };
        sqlx::query("INSERT INTO orchestrationTasks(id,spec,status,workspace_id,coordinator_handle) VALUES (?,'work',?,'ws','coord')")
            .bind(id).bind(task_status).execute(store.pool()).await.unwrap();
        sqlx::query("INSERT INTO orchestrationDispatchContexts(id,task_id,assignee_handle,status,workspace_id,coordinator_handle,last_activity_at,accepted_at,dispatched_at) VALUES (?,?,?,?,'ws','coord',?,?,?)")
            .bind(id).bind(id).bind(id).bind(status).bind(activity).bind(accepted).bind(dispatched)
            .execute(store.pool()).await.unwrap();
    }
    // Hold the write reservation while another connection can still see
    // the old lease. The stall scan must re-read after acquiring the lock.
    let mut writer = store.pool().begin_with("BEGIN IMMEDIATE").await.unwrap();
    sqlx::query("UPDATE orchestrationDispatchContexts SET last_activity_at='2026-01-01 00:00:00' WHERE id='race'")
        .execute(&mut *writer).await.unwrap();
    let reader = store.clone();
    let scan = tokio::spawn(async move {
        reader
            .stall_expired_orchestration_dispatches(threshold)
            .await
    });
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    assert!(
        !scan.is_finished(),
        "stale candidates require a write reservation"
    );
    writer.commit().await.unwrap();
    let stalled = scan.await.unwrap().unwrap();
    assert_eq!(
        stalled
            .iter()
            .map(|ctx| ctx.id.as_str())
            .collect::<Vec<_>>(),
        vec!["old"]
    );
    let expired = store
        .expire_unaccepted_orchestration_dispatches(threshold)
        .await
        .unwrap();
    assert_eq!(
        expired
            .iter()
            .map(|ctx| ctx.id.as_str())
            .collect::<Vec<_>>(),
        vec!["startup-old"]
    );
    for (id, status) in [
        ("fresh", OrchestrationDispatchStatus::Dispatched),
        ("accepted", OrchestrationDispatchStatus::Dispatched),
        ("boundary", OrchestrationDispatchStatus::Dispatched),
        ("race", OrchestrationDispatchStatus::Dispatched),
        ("old", OrchestrationDispatchStatus::Stalled),
        ("startup-old", OrchestrationDispatchStatus::StartupFailed),
        (
            "startup-boundary",
            OrchestrationDispatchStatus::AwaitingAcceptance,
        ),
        ("closed", OrchestrationDispatchStatus::Completed),
    ] {
        assert_eq!(
            store
                .orchestration_dispatch_by_id(id)
                .await
                .unwrap()
                .unwrap()
                .status,
            status
        );
    }
    assert_eq!(
        store
            .orchestration_task_by_id("race")
            .await
            .unwrap()
            .unwrap()
            .status,
        OrchestrationTaskStatus::Dispatched
    );
    assert_eq!(
        store
            .orchestration_task_by_id("old")
            .await
            .unwrap()
            .unwrap()
            .status,
        OrchestrationTaskStatus::Stalled
    );
    assert_eq!(
        store
            .orchestration_task_by_id("startup-old")
            .await
            .unwrap()
            .unwrap()
            .startup_failure_count,
        1
    );

    // Idle scans can complete while another writer holds the reservation.
    let writer = store.pool().begin_with("BEGIN IMMEDIATE").await.unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(60), async {
        for _ in 0..8 {
            assert!(store
                .stall_expired_orchestration_dispatches(threshold)
                .await
                .unwrap()
                .is_empty());
            assert!(store
                .expire_unaccepted_orchestration_dispatches(threshold)
                .await
                .unwrap()
                .is_empty());
            assert_eq!(
                store
                    .repair_pending_orchestration_gate_blocks()
                    .await
                    .unwrap(),
                0
            );
        }
    })
    .await
    .expect("idle deadline and gate scans must stay read-only");
    writer.rollback().await.unwrap();

    for (query, index) in [
        (
            super::super::orchestration_dispatch_store::EXPIRED_ACTIVITY_EXISTS_SQL,
            "orchestrationDispatchActivityDeadlineIdx",
        ),
        (
            super::super::orchestration_dispatch_store::EXPIRED_ACCEPTANCE_IDS_SQL,
            "orchestrationDispatchAcceptanceDeadlineIdx",
        ),
    ] {
        let plan: Vec<(i64, i64, i64, String)> =
            sqlx::query_as(sqlx::AssertSqlSafe(format!("EXPLAIN QUERY PLAN {query}")))
                .bind(threshold)
                .fetch_all(store.pool())
                .await
                .unwrap();
        assert!(
            plan.iter().any(|(_, _, _, detail)| detail.contains(index)),
            "{plan:?}"
        );
    }
}

#[tokio::test]
async fn acceptance_deadline_skips_worker_accepted_before_write_reservation() {
    let (_dir, store) = store().await;
    let threshold = "2025-01-01 00:00:00";
    for id in ["accepted-race", "expired-other"] {
        sqlx::query("INSERT INTO orchestrationTasks(id,spec,status,workspace_id,coordinator_handle) VALUES (?,'work','dispatched','ws','coord')")
            .bind(id).execute(store.pool()).await.unwrap();
        sqlx::query("INSERT INTO orchestrationDispatchContexts(id,task_id,assignee_handle,status,workspace_id,coordinator_handle,dispatched_at) VALUES (?,?,?,'awaiting_acceptance','ws','coord','2020-01-01 00:00:00')")
            .bind(id).bind(id).bind(id).execute(store.pool()).await.unwrap();
    }
    let mut writer = store.pool().begin_with("BEGIN IMMEDIATE").await.unwrap();
    sqlx::query("UPDATE orchestrationDispatchContexts SET status='dispatched', accepted_at='2026-01-01 00:00:00', last_activity_at='2026-01-01 00:00:00' WHERE id='accepted-race'")
        .execute(&mut *writer).await.unwrap();
    let reader = store.clone();
    let scan = tokio::spawn(async move {
        reader.expire_unaccepted_orchestration_dispatches(threshold).await
    });
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    assert!(!scan.is_finished(), "expiry requires the write reservation");
    writer.commit().await.unwrap();
    let expired = scan.await.unwrap().unwrap();
    assert_eq!(expired.len(), 1);
    assert_eq!(expired[0].id, "expired-other");
    let accepted = store.orchestration_dispatch_by_id("accepted-race").await.unwrap().unwrap();
    assert_eq!(accepted.status, OrchestrationDispatchStatus::Dispatched);
    let accepted_task = store.orchestration_task_by_id("accepted-race").await.unwrap().unwrap();
    assert_eq!(accepted_task.status, OrchestrationTaskStatus::Dispatched);
    assert_eq!(accepted_task.startup_failure_count, 0);
    let expired_task = store.orchestration_task_by_id("expired-other").await.unwrap().unwrap();
    assert_eq!(expired_task.startup_failure_count, 1);
    assert!(store.expire_unaccepted_orchestration_dispatches(threshold).await.unwrap().is_empty());
    let expired_task = store.orchestration_task_by_id("expired-other").await.unwrap().unwrap();
    assert_eq!(expired_task.startup_failure_count, 1);
}

#[tokio::test]
async fn pending_gate_repairs_only_changed_tasks_and_preserves_stalled_workers() {
    let (dir, store) = store().await;
    // Large gate bodies and task payloads are deliberately irrelevant to
    // the invariant; duplicate gates still repair their task once.
    sqlx::query(
        "WITH RECURSIVE seq(n) AS (SELECT 0 UNION ALL SELECT n+1 FROM seq WHERE n<255) \
         INSERT INTO orchestrationTasks(id,spec,result,status,workspace_id,coordinator_handle) \
         SELECT printf('blocked-%04d',n),hex(zeroblob(4096)),hex(zeroblob(4096)), \
         'blocked','ws','coord' FROM seq",
    )
    .execute(store.pool())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO orchestrationDecisionGates(id,task_id,question) \
         SELECT 'gate-'||id,id,hex(zeroblob(4096)) FROM orchestrationTasks",
    )
    .execute(store.pool())
    .await
    .unwrap();
    for (id, status) in [
        ("pending", "pending"),
        ("ready", "ready"),
        ("dispatched", "dispatched"),
        ("stalled", "stalled"),
        ("completed", "completed"),
        ("failed", "failed"),
        ("cancelled", "cancelled"),
        ("resolved-only", "ready"),
    ] {
        sqlx::query("INSERT INTO orchestrationTasks(id,spec,result,status,workspace_id,coordinator_handle) VALUES (?,'work','existing result',?,'ws','coord')")
            .bind(id).bind(status).execute(store.pool()).await.unwrap();
        sqlx::query("INSERT INTO orchestrationDecisionGates(id,task_id,question,status) VALUES (? ,?,'choice',?)")
            .bind(format!("gate-{id}")).bind(id).bind(if id=="resolved-only" {"resolved"} else {"pending"})
            .execute(store.pool()).await.unwrap();
    }
    sqlx::query("INSERT INTO orchestrationDecisionGates(id,task_id,question) VALUES ('dup','ready','second'),('orphan','missing','missing task')")
        .execute(store.pool()).await.unwrap();
    for (id, status, reason) in [
        ("dispatched", "dispatched", None),
        ("stalled", "stalled", None),
        ("ready", "awaiting_acceptance", Some("original reason")),
    ] {
        sqlx::query("INSERT INTO orchestrationDispatchContexts(id,task_id,assignee_handle,status,workspace_id,coordinator_handle,last_failure) VALUES (?,?,?,?,'ws','coord',?)")
            .bind(id).bind(id).bind(id).bind(status).bind(reason).execute(store.pool()).await.unwrap();
    }
    sqlx::query("CREATE TABLE repair_audit (id TEXT)")
        .execute(store.pool())
        .await
        .unwrap();
    sqlx::query("CREATE TRIGGER audit_repair AFTER UPDATE OF status ON orchestrationTasks BEGIN INSERT INTO repair_audit VALUES (NEW.id); END")
        .execute(store.pool()).await.unwrap();
    assert_eq!(
        store
            .repair_pending_orchestration_gate_blocks()
            .await
            .unwrap(),
        3
    );
    for _ in 0..16 {
        assert_eq!(
            store
                .repair_pending_orchestration_gate_blocks()
                .await
                .unwrap(),
            0
        );
    }
    let writes: Vec<String> = sqlx::query_scalar("SELECT id FROM repair_audit ORDER BY id")
        .fetch_all(store.pool())
        .await
        .unwrap();
    assert_eq!(writes, vec!["dispatched", "pending", "ready"]);
    for (id, status) in [
        ("pending", OrchestrationTaskStatus::Blocked),
        ("ready", OrchestrationTaskStatus::Blocked),
        ("dispatched", OrchestrationTaskStatus::Blocked),
        ("stalled", OrchestrationTaskStatus::Stalled),
        ("completed", OrchestrationTaskStatus::Completed),
        ("failed", OrchestrationTaskStatus::Failed),
        ("cancelled", OrchestrationTaskStatus::Cancelled),
        ("resolved-only", OrchestrationTaskStatus::Ready),
    ] {
        let task = store.orchestration_task_by_id(id).await.unwrap().unwrap();
        assert_eq!(task.status, status);
        assert_eq!(task.result.as_deref(), Some("existing result"));
    }
    let dispatch = store
        .orchestration_dispatch_by_id("dispatched")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(dispatch.status, OrchestrationDispatchStatus::Failed);
    assert_eq!(
        dispatch.last_failure.as_deref(),
        Some("task status changed to blocked")
    );
    let ready_dispatch = store
        .orchestration_dispatch_by_id("ready")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(ready_dispatch.status, OrchestrationDispatchStatus::Failed);
    assert_eq!(
        ready_dispatch.last_failure.as_deref(),
        Some("original reason")
    );
    assert_eq!(
        store
            .orchestration_dispatch_by_id("stalled")
            .await
            .unwrap()
            .unwrap()
            .status,
        OrchestrationDispatchStatus::Stalled
    );

    // Reopen an existing database to verify all three additive indexes.
    for statement in [
        "DROP INDEX orchestrationGatesPendingTaskIdx",
        "DROP INDEX orchestrationDispatchAcceptanceDeadlineIdx",
        "DROP INDEX orchestrationDispatchActivityDeadlineIdx",
    ] {
        sqlx::query(sqlx::AssertSqlSafe(statement.to_owned()))
            .execute(store.pool())
            .await
            .unwrap();
    }
    store.pool().close().await;
    drop(store);
    let reopened = RuntimeStore::open(dir.path()).await.unwrap();
    let index_count:i64=sqlx::query_scalar("SELECT COUNT(*) FROM sqlite_master WHERE type='index' AND name IN ('orchestrationGatesPendingTaskIdx','orchestrationDispatchAcceptanceDeadlineIdx','orchestrationDispatchActivityDeadlineIdx')")
        .fetch_one(reopened.pool()).await.unwrap();
    assert_eq!(index_count, 3);
    assert_eq!(
        reopened
            .repair_pending_orchestration_gate_blocks()
            .await
            .unwrap(),
        0
    );
    let plan:Vec<(i64,i64,i64,String)>=sqlx::query_as("EXPLAIN QUERY PLAN SELECT DISTINCT g.task_id FROM orchestrationDecisionGates g JOIN orchestrationTasks t ON t.id=g.task_id WHERE g.status='pending' AND t.status NOT IN ('blocked','completed','failed','cancelled','stalled')")
        .fetch_all(reopened.pool()).await.unwrap();
    assert!(
        plan.iter()
            .any(|(_, _, _, detail)| detail.contains("orchestrationGatesPendingTaskIdx")),
        "{plan:?}"
    );
}

#[tokio::test]
async fn resolved_stall_scan_returns_matching_gates_with_resolution_in_order() {
    let (_dir, store) = store().await;
    for (id, status) in [
        ("stalled", "stalled"),
        ("ready", "ready"),
        ("finished", "completed"),
    ] {
        sqlx::query("INSERT INTO orchestrationTasks(id,spec,status,workspace_id,coordinator_handle) VALUES (?,'work',?,'ws','coord')")
            .bind(id).bind(status).execute(store.pool()).await.unwrap();
    }
    for (id, task_id, status, time, resolution) in [
        (
            "late",
            "stalled",
            "resolved",
            "2025-02-01 00:00:00",
            "Abort Stage",
        ),
        (
            "early",
            "stalled",
            "resolved",
            "2025-01-01 00:00:00",
            "Keep Waiting",
        ),
        ("pending", "stalled", "pending", "2024-01-01 00:00:00", ""),
        (
            "ready",
            "ready",
            "resolved",
            "2024-01-01 00:00:00",
            "Keep Waiting",
        ),
        (
            "finished",
            "finished",
            "resolved",
            "2024-01-01 00:00:00",
            "Keep Waiting",
        ),
    ] {
        sqlx::query("INSERT INTO orchestrationDecisionGates(id,task_id,status,resolved_at,resolution,question,options) VALUES (?,?,?,?,?,'choice','[]')")
            .bind(id).bind(task_id).bind(status).bind(time).bind(resolution).execute(store.pool()).await.unwrap();
    }
    let gates = store.resolved_stall_gates().await.unwrap();
    assert_eq!(
        gates.iter().map(|g| g.id.as_str()).collect::<Vec<_>>(),
        vec!["early", "late"]
    );
    assert_eq!(gates[0].resolution.as_deref(), Some("Keep Waiting"));
    assert_eq!(gates[1].resolution.as_deref(), Some("Abort Stage"));
    store
        .resume_stalled_orchestration_dispatch("stalled")
        .await
        .unwrap();
    assert!(store.resolved_stall_gates().await.unwrap().is_empty());
}
