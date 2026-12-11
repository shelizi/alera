use super::*;

#[tokio::test]
async fn aggregate_scoped_task_counts_match_full_lists_and_cover_large_payloads() {
    let (dir, store) = store().await;
    assert!(!store.any_orchestration_tasks().await.unwrap());
    assert_eq!(
        store
            .scoped_orchestration_task_counts("run-a", None)
            .await
            .unwrap(),
        OrchestrationTaskCounts::default()
    );

    // A realistic long-running history: each task has an 8 KiB spec and
    // an 8 KiB result. The aggregate must not transfer those payloads or
    // materialize any of the active-dispatch subqueries in the list API.
    sqlx::query(
        "WITH RECURSIVE seq(n) AS (SELECT 0 UNION ALL SELECT n+1 FROM seq WHERE n<511) \
         INSERT INTO orchestrationTasks (id,spec,result,status,run_id,workspace_id,coordinator_handle) \
         SELECT printf('agg-%04d',n),hex(zeroblob(4096)),hex(zeroblob(4096)), \
           CASE n%8 WHEN 0 THEN 'pending' WHEN 1 THEN 'ready' WHEN 2 THEN 'dispatched' \
           WHEN 3 THEN 'completed' WHEN 4 THEN 'failed' WHEN 5 THEN 'blocked' \
           WHEN 6 THEN 'stalled' ELSE 'cancelled' END, \
           'run-a','workspace_1','coord' FROM seq"
    ).execute(store.pool()).await.unwrap();

    for (id, run, workspace) in [
        ("other-workspace", Some("run-a"), "workspace_2"),
        ("other-run", Some("run-b"), "workspace_1"),
        ("manual", None, "workspace_1"),
    ] {
        sqlx::query("INSERT INTO orchestrationTasks (id,spec,status,run_id,workspace_id,coordinator_handle) VALUES (?, 'work', 'ready', ?, ?, 'coord')")
            .bind(id).bind(run).bind(workspace).execute(store.pool()).await.unwrap();
    }
    assert!(store.any_orchestration_tasks().await.unwrap());
    let counts = store
        .scoped_orchestration_task_counts("run-a", Some("workspace_1"))
        .await
        .unwrap();
    assert_eq!(
        counts,
        OrchestrationTaskCounts {
            pending: 64,
            ready: 64,
            dispatched: 64,
            completed: 64,
            failed: 64,
            blocked: 64,
            stalled: 64,
            cancelled: 64,
        }
    );
    assert_eq!(counts.total(), 512);
    assert_eq!(counts.occupied(), 128);
    assert_eq!(counts.terminal(), 192);
    let full = store
        .list_scoped_orchestration_tasks(None, Some("run-a"), Some("workspace_1"))
        .await
        .unwrap();
    assert_eq!(full.len(), counts.total());
    assert_eq!(
        full.iter()
            .map(|task| task.spec.len() + task.result.as_ref().unwrap().len())
            .sum::<usize>(),
        8 * 1024 * 1024
    );
    for (status, expected) in [
        (OrchestrationTaskStatus::Pending, counts.pending),
        (OrchestrationTaskStatus::Ready, counts.ready),
        (OrchestrationTaskStatus::Dispatched, counts.dispatched),
        (OrchestrationTaskStatus::Completed, counts.completed),
        (OrchestrationTaskStatus::Failed, counts.failed),
        (OrchestrationTaskStatus::Blocked, counts.blocked),
        (OrchestrationTaskStatus::Stalled, counts.stalled),
        (OrchestrationTaskStatus::Cancelled, counts.cancelled),
    ] {
        assert_eq!(
            full.iter().filter(|task| task.status == status).count(),
            expected
        );
    }
    drop(full);
    let global = store
        .scoped_orchestration_task_counts("run-a", None)
        .await
        .unwrap();
    assert_eq!(global.total(), 513);
    assert_eq!(global.ready, 65);
    assert_eq!(
        store
            .scoped_orchestration_task_counts("run-b", Some("workspace_1"))
            .await
            .unwrap()
            .total(),
        1
    );
    assert_eq!(
        store
            .scoped_orchestration_task_counts("run-a", Some("missing"))
            .await
            .unwrap()
            .total(),
        0
    );

    // Reopening an existing version-2 database automatically installs the
    // covering index, without rewriting task rows or bumping its schema.
    sqlx::query("DROP INDEX orchestrationTasksRunStatusWorkspaceIdx")
        .execute(store.pool())
        .await
        .unwrap();
    store.pool().close().await;
    drop(store);
    let reopened = RuntimeStore::open(dir.path()).await.unwrap();
    assert_eq!(
        reopened
            .scoped_orchestration_task_counts("run-a", Some("workspace_1"))
            .await
            .unwrap(),
        counts
    );
    assert_eq!(
        reopened
            .get_metadata("orchestration.schemaVersion")
            .await
            .unwrap()
            .as_deref(),
        Some("2")
    );
    for scoped in [true, false] {
        let plan: Vec<(i64, i64, i64, String)> = if scoped {
            sqlx::query_as("EXPLAIN QUERY PLAN SELECT status, COUNT(*) FROM orchestrationTasks WHERE run_id = ? AND workspace_id = ? GROUP BY status")
                .bind("run-a").bind("workspace_1").fetch_all(reopened.pool()).await.unwrap()
        } else {
            sqlx::query_as("EXPLAIN QUERY PLAN SELECT status, COUNT(*) FROM orchestrationTasks WHERE run_id = ? GROUP BY status")
                .bind("run-a").fetch_all(reopened.pool()).await.unwrap()
        };
        assert!(
            plan.iter().any(|(_, _, _, detail)| detail
                .contains("COVERING INDEX orchestrationTasksRunStatusWorkspaceIdx")),
            "{plan:?}"
        );
    }

    sqlx::query("UPDATE orchestrationTasks SET status='completed' WHERE id='agg-0006'")
        .execute(reopened.pool())
        .await
        .unwrap();
    let changed = reopened
        .scoped_orchestration_task_counts("run-a", Some("workspace_1"))
        .await
        .unwrap();
    assert_eq!(changed.occupied(), 127);
    assert_eq!(changed.completed, 65);
    assert_eq!(changed.total(), 512);
}

#[tokio::test]
async fn aggregate_unknown_status_matches_legacy_pending_fallback() {
    let (_dir, store) = store().await;
    // Simulate a legacy database containing an unknown status. Current
    // schema constraints must remain enabled for normal writes.
    let mut connection = store.pool().acquire().await.unwrap();
    sqlx::query("PRAGMA ignore_check_constraints = ON")
        .execute(&mut *connection)
        .await
        .unwrap();
    sqlx::query("INSERT INTO orchestrationTasks (id,spec,status,run_id,workspace_id,coordinator_handle) VALUES ('legacy','work','unknown-state','run-a','workspace_1','coord')")
        .execute(&mut *connection)
        .await
        .unwrap();
    sqlx::query("PRAGMA ignore_check_constraints = OFF")
        .execute(&mut *connection)
        .await
        .unwrap();
    drop(connection);
    let counts = store
        .scoped_orchestration_task_counts("run-a", Some("workspace_1"))
        .await
        .unwrap();
    let full = store
        .list_scoped_orchestration_tasks(None, Some("run-a"), Some("workspace_1"))
        .await
        .unwrap();
    assert_eq!(full.len(), 1);
    assert_eq!(full[0].status, OrchestrationTaskStatus::Pending);
    assert_eq!(counts.pending, 1);
    assert_eq!(counts.total(), 1);
    assert_eq!(counts.occupied(), 0);
}
