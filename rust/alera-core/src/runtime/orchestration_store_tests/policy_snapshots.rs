use super::support::store;
use super::*;

#[tokio::test]
async fn policy_review_projection_omits_large_unplanned_run_history() {
    let (dir, store) = store().await;
    sqlx::query(
        "WITH RECURSIVE seq(n) AS (SELECT 0 UNION ALL SELECT n+1 FROM seq WHERE n<511) \
         INSERT INTO orchestrationCoordinatorRuns(id,spec,status,workspace_id) \
         SELECT printf('history-%04d',n),hex(zeroblob(4096)),'completed','w1' FROM seq",
    )
    .execute(store.pool())
    .await
    .unwrap();
    for (id, workspace, status, raw, created) in [
        (
            "draft",
            "w1",
            "draft",
            Some(r#"{"stages":[{"id":"impl","profile":"Codex"}]}"#),
            "2026-01-02 00:00:00",
        ),
        (
            "approved",
            "w1",
            "approved",
            Some(r#"{"stallPolicy":"wait","stages":[]}"#),
            "2026-01-02 00:00:00",
        ),
        (
            "rejected",
            "w2",
            "rejected",
            Some("{malformed"),
            "2026-01-03 00:00:00",
        ),
        (
            "unknown",
            "w1",
            "future-status",
            Some("{}"),
            "2026-01-04 00:00:00",
        ),
        ("none", "w1", "none", None, "2026-01-05 00:00:00"),
    ] {
        sqlx::query(
            "INSERT INTO orchestrationCoordinatorRuns(id,spec,status,workspace_id,execution_policy_status,execution_policy,created_at,execution_policy_updated_at) \
             VALUES (?,'work','completed',?,?,?,?,?)",
        )
        .bind(id).bind(workspace).bind(status).bind(raw).bind(created).bind(created)
        .execute(store.pool()).await.unwrap();
    }
    let full = store
        .list_orchestration_coordinator_runs(None)
        .await
        .unwrap();
    assert_eq!(full.len(), 517);
    assert!(full.iter().map(|run| run.spec.len()).sum::<usize>() >= 4 * 1024 * 1024);
    let policies = store.list_orchestration_run_policies(None).await.unwrap();
    assert_eq!(
        policies
            .iter()
            .map(|p| p.run_id.as_str())
            .collect::<Vec<_>>(),
        vec!["rejected", "draft", "approved"]
    );
    let legacy = full
        .iter()
        .filter(|run| run.execution_policy_status != OrchestrationPolicyStatus::None)
        .collect::<Vec<_>>();
    for (snapshot, run) in policies.iter().zip(legacy) {
        assert_eq!(snapshot.run_id, run.id);
        assert_eq!(snapshot.workspace_id, run.workspace_id);
        assert_eq!(snapshot.status, run.execution_policy_status);
        assert_eq!(snapshot.policy_json, run.execution_policy);
        assert_eq!(snapshot.updated_at, run.execution_policy_updated_at);
        assert_eq!(
            store
                .orchestration_run_policy_by_id(&run.id)
                .await
                .unwrap()
                .as_ref(),
            Some(snapshot)
        );
    }
    assert_eq!(
        store
            .list_orchestration_run_policies(Some("w1"))
            .await
            .unwrap(),
        policies[1..]
    );
    assert!(store
        .list_orchestration_run_policies(Some("missing"))
        .await
        .unwrap()
        .is_empty());
    assert_eq!(
        store
            .orchestration_run_policy_by_id("unknown")
            .await
            .unwrap()
            .unwrap()
            .status,
        OrchestrationPolicyStatus::None
    );
    assert!(store
        .orchestration_run_policy_by_id("missing")
        .await
        .unwrap()
        .is_none());

    // The additive review index can be recreated on existing v2 databases.
    sqlx::query("DROP INDEX orchestrationRunsPolicyReviewIdx")
        .execute(store.pool())
        .await
        .unwrap();
    store.pool().close().await;
    drop(store);
    let reopened = RuntimeStore::open(dir.path()).await.unwrap();
    assert_eq!(
        reopened
            .list_orchestration_run_policies(None)
            .await
            .unwrap(),
        policies
    );
    let plan:Vec<(i64,i64,i64,String)> = sqlx::query_as(
        "EXPLAIN QUERY PLAN SELECT id, workspace_id, execution_policy_status, execution_policy, execution_policy_updated_at \
         FROM orchestrationCoordinatorRuns INDEXED BY orchestrationRunsPolicyReviewIdx \
         WHERE execution_policy_status IN ('draft','approved','rejected') ORDER BY created_at DESC,id DESC",
    ).fetch_all(reopened.pool()).await.unwrap();
    assert!(
        plan.iter()
            .any(|(_, _, _, detail)| detail.contains("orchestrationRunsPolicyReviewIdx")),
        "{plan:?}"
    );
    assert!(
        !plan
            .iter()
            .any(|(_, _, _, detail)| detail.contains("TEMP B-TREE")),
        "{plan:?}"
    );
}
