use super::*;

#[tokio::test]
async fn ready_id_queue_preserves_fifo_scope_and_uses_covering_index() {
    let (dir, store) = store().await;
    sqlx::query(
        "WITH RECURSIVE seq(n) AS (SELECT 0 UNION ALL SELECT n+1 FROM seq WHERE n<511) \
         INSERT INTO orchestrationTasks (id,spec,result,status,run_id,workspace_id,coordinator_handle,created_at) \
         SELECT printf('ready-%04d',n),hex(zeroblob(4096)),hex(zeroblob(4096)), \
           'ready','run-a','workspace_1','coord', \
           printf('2026-01-%02d 00:00:00',4-(n%4)) FROM seq"
    ).execute(store.pool()).await.unwrap();
    for (id, status, run, workspace) in [
        ("foreign-workspace", "ready", "run-a", "workspace_2"),
        ("foreign-run", "ready", "run-b", "workspace_1"),
        ("not-ready", "cancelled", "run-a", "workspace_1"),
    ] {
        sqlx::query("INSERT INTO orchestrationTasks (id,spec,status,run_id,workspace_id,coordinator_handle,created_at) VALUES (?,'work',?,?,?,'coord','2025-01-01 00:00:00')")
            .bind(id).bind(status).bind(run).bind(workspace).execute(store.pool()).await.unwrap();
    }
    let ids = store
        .scoped_ready_orchestration_task_ids("run-a", Some("workspace_1"))
        .await
        .unwrap();
    assert_eq!(ids.len(), 512);
    assert_eq!(&ids[..3], ["ready-0003", "ready-0007", "ready-0011"]);
    assert_eq!(ids.last().unwrap(), "ready-0508");
    assert_eq!(ids.iter().map(String::len).sum::<usize>(), 5120);
    let full = store
        .list_scoped_orchestration_tasks(
            Some(OrchestrationTaskStatus::Ready),
            Some("run-a"),
            Some("workspace_1"),
        )
        .await
        .unwrap();
    assert_eq!(
        full.iter()
            .map(|task| task.spec.len() + task.result.as_ref().unwrap().len())
            .sum::<usize>(),
        8 * 1024 * 1024
    );
    assert!(full.into_iter().map(|task| task.id).eq(ids.iter().cloned()));
    let mut expected_global = vec!["foreign-workspace".to_owned()];
    expected_global.extend(ids.iter().cloned());
    assert_eq!(
        store
            .scoped_ready_orchestration_task_ids("run-a", None)
            .await
            .unwrap(),
        expected_global
    );
    assert_eq!(
        store
            .scoped_ready_orchestration_task_ids("run-b", Some("workspace_1"))
            .await
            .unwrap(),
        vec!["foreign-run"]
    );
    assert!(store
        .scoped_ready_orchestration_task_ids("missing", None)
        .await
        .unwrap()
        .is_empty());

    // Check the additive index upgrade, including a v2 database already
    // upgraded with the earlier run/status aggregate index.
    sqlx::query("DROP INDEX orchestrationTasksReadyOrderIdx")
        .execute(store.pool())
        .await
        .unwrap();
    store.pool().close().await;
    drop(store);
    let reopened = RuntimeStore::open(dir.path()).await.unwrap();
    assert_eq!(
        reopened
            .scoped_ready_orchestration_task_ids("run-a", Some("workspace_1"))
            .await
            .unwrap(),
        ids
    );
    let plan: Vec<(i64,i64,i64,String)> = sqlx::query_as(
        "EXPLAIN QUERY PLAN SELECT id FROM orchestrationTasks WHERE run_id = ? AND workspace_id = ? AND status = 'ready' ORDER BY created_at ASC, id ASC"
    ).bind("run-a").bind("workspace_1").fetch_all(reopened.pool()).await.unwrap();
    assert!(
        plan.iter()
            .any(|(_, _, _, detail)| detail
                .contains("COVERING INDEX orchestrationTasksReadyOrderIdx")),
        "{plan:?}"
    );
    assert!(
        !plan
            .iter()
            .any(|(_, _, _, detail)| detail.contains("TEMP B-TREE")),
        "{plan:?}"
    );

    sqlx::query("UPDATE orchestrationTasks SET status='dispatched' WHERE id='ready-0003'")
        .execute(reopened.pool())
        .await
        .unwrap();
    let after = reopened
        .scoped_ready_orchestration_task_ids("run-a", Some("workspace_1"))
        .await
        .unwrap();
    assert_eq!(after, ids[1..]);
}
