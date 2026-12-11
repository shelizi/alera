use super::support::{store, task};
use super::*;
use crate::runtime::orchestration_task_store::{
    CANCELLABLE_DEPENDENTS_SQL, PENDING_DEPENDENTS_SQL,
};

async fn task_status(store: &RuntimeStore, id: &str) -> OrchestrationTaskStatus {
    store
        .orchestration_task_by_id(id)
        .await
        .unwrap()
        .unwrap()
        .status
}

async fn insert_raw_task(store: &RuntimeStore, id: &str, status: &str, deps: &str) {
    sqlx::query(
        "INSERT INTO orchestrationTasks(id,spec,status,deps,workspace_id,coordinator_handle) \
         VALUES (?,'work',?,?,'workspace_1','coord')",
    )
    .bind(id)
    .bind(status)
    .bind(deps)
    .execute(store.pool())
    .await
    .unwrap();
}

async fn edge_count(store: &RuntimeStore) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM orchestrationTaskDependencies")
        .fetch_one(store.pool())
        .await
        .unwrap()
}

#[tokio::test]
async fn reverse_dependencies_backfill_and_triggers_preserve_legacy_data() {
    let (dir, store) = store().await;
    // Simulate a version-2 runtime created before the derived relation.
    for sql in [
        "DROP TRIGGER orchestrationTaskDependenciesInsert",
        "DROP TRIGGER orchestrationTaskDependenciesUpdate",
        "DROP TRIGGER orchestrationTaskDependenciesDelete",
        "DROP TABLE orchestrationTaskDependencies",
    ] {
        sqlx::query(sql).execute(store.pool()).await.unwrap();
    }
    insert_raw_task(&store, "root", "ready", "[]").await;
    insert_raw_task(&store, "other", "ready", "[]").await;
    insert_raw_task(&store, "child", "pending", r#"["root","root"]"#).await;
    insert_raw_task(&store, "escaped", "pending", r#"["r\u006fot"]"#).await;
    insert_raw_task(&store, "mixed", "pending", r#"["root",42]"#).await;
    insert_raw_task(&store, "malformed", "pending", r#"["root","#).await;
    insert_raw_task(&store, "object", "pending", r#"{"dep":"root"}"#).await;
    store.pool().close().await;
    drop(store);

    let reopened = RuntimeStore::open(dir.path()).await.unwrap();
    assert_eq!(
        reopened
            .get_metadata("orchestration.schemaVersion")
            .await
            .unwrap()
            .as_deref(),
        Some("2")
    );
    // Mixed arrays are conservatively indexed, but the original strict
    // Rust parser must still reject the entire array at traversal time.
    assert_eq!(edge_count(&reopened).await, 3);
    let root = reopened
        .update_orchestration_task_status("root", OrchestrationTaskStatus::Completed, None)
        .await
        .unwrap();
    assert_eq!(root.status, OrchestrationTaskStatus::Completed);
    assert_eq!(
        task_status(&reopened, "child").await,
        OrchestrationTaskStatus::Ready
    );
    assert_eq!(
        task_status(&reopened, "escaped").await,
        OrchestrationTaskStatus::Ready
    );
    for id in ["mixed", "malformed", "object"] {
        assert_eq!(
            task_status(&reopened, id).await,
            OrchestrationTaskStatus::Pending
        );
    }

    // Edits by legacy writers, including replacement and rollback, keep
    // the reverse relation synchronized with the authoritative JSON.
    sqlx::query(
        "UPDATE orchestrationTasks SET deps='[\"other\"]', status='pending' WHERE id='child'",
    )
    .execute(reopened.pool())
    .await
    .unwrap();
    sqlx::query("INSERT OR REPLACE INTO orchestrationTasks(id,spec,status,deps,workspace_id,coordinator_handle) VALUES('escaped','replacement','pending','[\"other\",\"other\"]','workspace_1','coord')")
        .execute(reopened.pool()).await.unwrap();
    let mut tx = reopened.pool().begin().await.unwrap();
    sqlx::query("UPDATE orchestrationTasks SET deps='[\"root\"]' WHERE id='child'")
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    let deps: Vec<String> = sqlx::query_scalar(
        "SELECT dependency_id FROM orchestrationTaskDependencies WHERE task_id='child'",
    )
    .fetch_all(reopened.pool())
    .await
    .unwrap();
    assert_eq!(deps, vec!["other"]);
    let root_edges:Vec<String> = sqlx::query_scalar("SELECT task_id FROM orchestrationTaskDependencies WHERE dependency_id='root' ORDER BY task_id")
        .fetch_all(reopened.pool()).await.unwrap();
    assert_eq!(root_edges, vec!["mixed"]);

    // No rebuild (or write reservation) on an already-upgraded database.
    let writer = reopened.pool().begin_with("BEGIN IMMEDIATE").await.unwrap();
    tokio::time::timeout(
        std::time::Duration::from_secs(2),
        reopened.ensure_orchestration_dependency_index(),
    )
    .await
    .expect("existing dependency index check should be read-only")
    .unwrap();
    writer.rollback().await.unwrap();

    // Missing an index component is repaired atomically on reopen.
    sqlx::query("DROP INDEX orchestrationTaskDependenciesReverseIdx")
        .execute(reopened.pool())
        .await
        .unwrap();
    reopened.pool().close().await;
    drop(reopened);
    let reopened = RuntimeStore::open(dir.path()).await.unwrap();
    assert_eq!(edge_count(&reopened).await, 3);
    reopened
        .update_orchestration_task_status("other", OrchestrationTaskStatus::Completed, None)
        .await
        .unwrap();
    assert_eq!(
        task_status(&reopened, "child").await,
        OrchestrationTaskStatus::Ready
    );
    assert_eq!(
        task_status(&reopened, "escaped").await,
        OrchestrationTaskStatus::Ready
    );
    sqlx::query("DELETE FROM orchestrationTasks WHERE id='child'")
        .execute(reopened.pool())
        .await
        .unwrap();
    assert_eq!(edge_count(&reopened).await, 2);
    reopened.reset_orchestration_tasks().await.unwrap();
    assert_eq!(edge_count(&reopened).await, 0);
}

#[tokio::test]
async fn reverse_lookup_visits_only_relevant_edges_in_large_pending_queue() {
    let (_dir, store) = store().await;
    insert_raw_task(&store, "root", "ready", "[]").await;
    insert_raw_task(&store, "other", "ready", "[]").await;
    // 1024 unrelated tasks each carry a large dependency array. Only two
    // are affected by root completion. A diamond must wait for both roots.
    sqlx::query(
        "WITH RECURSIVE seq(n) AS (SELECT 0 UNION ALL SELECT n+1 FROM seq WHERE n<1023) \
         INSERT INTO orchestrationTasks(id,spec,status,deps,workspace_id,coordinator_handle) \
         SELECT printf('unrelated-%04d',n),'work','pending', \
           '[\"other\",\"other\",\"other\",\"other\",\"other\",\"other\",\"other\",\"other\"]', \
           'workspace_1','coord' FROM seq",
    )
    .execute(store.pool())
    .await
    .unwrap();
    insert_raw_task(&store, "child", "pending", r#"["root"]"#).await;
    insert_raw_task(&store, "diamond", "pending", r#"["root","other","root"]"#).await;
    insert_raw_task(&store, "finished", "completed", r#"["root"]"#).await;

    let legacy_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM orchestrationTasks WHERE status='pending'")
            .fetch_one(store.pool())
            .await
            .unwrap();
    assert_eq!(legacy_count, 1026);
    let actual: Vec<(String, String)> = sqlx::query_as(PENDING_DEPENDENTS_SQL)
        .bind("root")
        .fetch_all(store.pool())
        .await
        .unwrap();
    assert_eq!(
        actual.iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>(),
        vec!["child", "diamond"]
    );
    for query in [PENDING_DEPENDENTS_SQL, CANCELLABLE_DEPENDENTS_SQL] {
        let plan: Vec<(i64, i64, i64, String)> =
            sqlx::query_as(sqlx::AssertSqlSafe(format!("EXPLAIN QUERY PLAN {query}")))
                .bind("root")
                .fetch_all(store.pool())
                .await
                .unwrap();
        assert!(plan.iter().any(|(_,_,_,detail)| detail.contains("SEARCH e USING COVERING INDEX orchestrationTaskDependenciesReverseIdx (dependency_id=?)")),"{plan:?}");
        assert!(
            plan.iter()
                .any(|(_, _, _, detail)| detail.contains("SEARCH t") && detail.contains("(id=?)")),
            "{plan:?}"
        );
    }
    store
        .update_orchestration_task_status("root", OrchestrationTaskStatus::Completed, None)
        .await
        .unwrap();
    assert_eq!(
        task_status(&store, "child").await,
        OrchestrationTaskStatus::Ready
    );
    assert_eq!(
        task_status(&store, "diamond").await,
        OrchestrationTaskStatus::Pending
    );
    assert_eq!(
        task_status(&store, "unrelated-0000").await,
        OrchestrationTaskStatus::Pending
    );
    assert_eq!(
        task_status(&store, "unrelated-1023").await,
        OrchestrationTaskStatus::Pending
    );
    store
        .update_orchestration_task_status("other", OrchestrationTaskStatus::Completed, None)
        .await
        .unwrap();
    let count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM orchestrationTasks WHERE status='ready'")
            .fetch_one(store.pool())
            .await
            .unwrap();
    assert_eq!(count, 1026);
}

#[tokio::test]
async fn batched_dependency_status_preserves_order_duplicates_and_chunk_boundaries() {
    let (_dir, store) = store().await;
    sqlx::query(
        "WITH RECURSIVE seq(n) AS (SELECT 0 UNION ALL SELECT n+1 FROM seq WHERE n<299) \
         INSERT INTO orchestrationTasks(id,spec,status,workspace_id,coordinator_handle) \
         SELECT printf('completed-%04d',n),'work','completed','workspace_1','coord' FROM seq",
    )
    .execute(store.pool())
    .await
    .unwrap();
    insert_raw_task(&store, "failed", "failed", "[]").await;
    insert_raw_task(&store, "cancelled", "cancelled", "[]").await;
    insert_raw_task(&store, "pending", "pending", "[]").await;
    let base: Vec<String> = (0..300).map(|n| format!("completed-{n:04}")).collect();
    let mut all = base.clone();
    all.push(base[0].clone());
    let child = store
        .create_orchestration_task(task("all complete", all))
        .await
        .unwrap();
    assert_eq!(child.status, OrchestrationTaskStatus::Ready);
    let mut pending = base.clone();
    pending[129] = "pending".into();
    assert_eq!(
        store
            .create_orchestration_task(task("pending", pending))
            .await
            .unwrap()
            .status,
        OrchestrationTaskStatus::Pending
    );
    for (first, second, expected) in [
        ("cancelled", "failed", OrchestrationTaskStatus::Cancelled),
        ("failed", "cancelled", OrchestrationTaskStatus::Failed),
        ("failed", "missing", OrchestrationTaskStatus::Failed),
    ] {
        let mut deps = base.clone();
        deps[127] = first.into();
        deps[128] = second.into();
        let child = store
            .create_orchestration_task(task("ordered", deps))
            .await
            .unwrap();
        assert_eq!(child.status, expected);
    }
    let mut invalid = base;
    invalid[127] = "missing".into();
    invalid[128] = "failed".into();
    let error = store
        .create_orchestration_task(task("unknown", invalid))
        .await
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("unknown orchestration task dependency: missing"),
        "{error}"
    );
}

#[tokio::test]
async fn indexed_failure_and_cancellation_cascades_keep_original_boundaries() {
    let (_dir, store) = store().await;
    for (id, status, deps) in [
        ("root", "ready", "[]"),
        ("left", "pending", r#"["root"]"#),
        ("right", "pending", r#"["root"]"#),
        ("diamond", "pending", r#"["left","right"]"#),
        ("blocked", "blocked", r#"["root"]"#),
        ("unrelated", "pending", r#"["other"]"#),
        ("other", "ready", "[]"),
    ] {
        insert_raw_task(&store, id, status, deps).await;
    }
    store
        .update_orchestration_task_status(
            "root",
            OrchestrationTaskStatus::Failed,
            Some("root failed"),
        )
        .await
        .unwrap();
    for id in ["root", "left", "right", "diamond"] {
        assert_eq!(
            task_status(&store, id).await,
            OrchestrationTaskStatus::Failed
        );
    }
    assert_eq!(
        task_status(&store, "blocked").await,
        OrchestrationTaskStatus::Blocked
    );
    assert_eq!(
        task_status(&store, "unrelated").await,
        OrchestrationTaskStatus::Pending
    );

    for (id, status, deps) in [
        ("cancel-root", "ready", "[]"),
        ("cancel-left", "pending", r#"["cancel-root"]"#),
        ("cancel-right", "blocked", r#"["cancel-root"]"#),
        (
            "cancel-diamond",
            "stalled",
            r#"["cancel-left","cancel-right"]"#,
        ),
        (
            "cancel-cycle",
            "ready",
            r#"["cancel-diamond","cancel-cycle"]"#,
        ),
        ("dispatched", "dispatched", r#"["cancel-root"]"#),
        ("under-dispatched", "pending", r#"["dispatched"]"#),
        ("cancel-mixed", "pending", r#"["cancel-root",null]"#),
    ] {
        insert_raw_task(&store, id, status, deps).await;
    }
    store
        .cancel_orchestration_task("cancel-root", "stop")
        .await
        .unwrap();
    for id in [
        "cancel-root",
        "cancel-left",
        "cancel-right",
        "cancel-diamond",
        "cancel-cycle",
    ] {
        let task = store.orchestration_task_by_id(id).await.unwrap().unwrap();
        assert_eq!(task.status, OrchestrationTaskStatus::Cancelled);
        assert!(task.cancelled_at.is_some());
        assert_eq!(
            task.result.as_deref(),
            Some(if id == "cancel-root" {
                "stop"
            } else {
                "dependency cancelled: cancel-root"
            })
        );
    }
    assert_eq!(
        task_status(&store, "dispatched").await,
        OrchestrationTaskStatus::Dispatched
    );
    assert_eq!(
        task_status(&store, "under-dispatched").await,
        OrchestrationTaskStatus::Pending
    );
    assert_eq!(
        task_status(&store, "cancel-mixed").await,
        OrchestrationTaskStatus::Pending
    );
}
