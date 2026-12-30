use super::*;
use chrono::Utc;

async fn store() -> (tempfile::TempDir, RuntimeStore) {
    let directory = tempfile::tempdir().unwrap();
    let store = RuntimeStore::open(directory.path()).await.unwrap();
    (directory, store)
}

fn commit(number: u64) -> String {
    format!("{number:040x}")
}

#[tokio::test]
async fn batches_and_the_latest_check_evidence_survive_restarts() {
    let (directory, store) = store().await;
    let now = Utc::now();
    let batch = store
        .create_merge_batch("lead", "December fixes", Some("project"), now)
        .await
        .unwrap();
    let branch = store
        .upsert_merge_branch(
            &batch.id,
            "fix/login",
            "workspace",
            Some("assignment"),
            &[
                MergeCheckKind::Verification,
                MergeCheckKind::Review,
                MergeCheckKind::Test,
            ],
            now,
        )
        .await
        .unwrap();
    assert_eq!(branch.required_checks.len(), 3);
    store
        .record_merge_check(
            &batch.id,
            "fix/login",
            MergeCheckKind::Test,
            true,
            "tester one",
            "lead",
            "Lead",
            &commit(1),
            Some("first run"),
            now,
        )
        .await
        .unwrap();
    store
        .record_merge_check(
            &batch.id,
            "fix/login",
            MergeCheckKind::Test,
            false,
            "tester two",
            "lead",
            "Lead",
            &commit(2),
            Some("new commit failed"),
            now,
        )
        .await
        .unwrap();
    assert!(store
        .record_merge_result(&batch.id, "fix/login", "integration", &commit(3), now)
        .await
        .unwrap());
    drop(store);

    let store = RuntimeStore::open(directory.path()).await.unwrap();
    let batch = store.merge_batch(&batch.id).await.unwrap().unwrap();
    assert_eq!(batch.title, "December fixes");
    let branches = store.merge_batch_branches(&batch.id).await.unwrap();
    assert_eq!(branches.len(), 1);
    assert_eq!(
        (
            branches[0].assignment_id.as_deref(),
            branches[0].merged_commit_id.as_deref(),
            branches[0].integration_branch.as_deref()
        ),
        (
            Some("assignment"),
            Some(commit(3).as_str()),
            Some("integration")
        )
    );
    let checks = store.latest_merge_checks(&batch.id).await.unwrap();
    assert_eq!(checks.len(), 1);
    assert_eq!(checks[0].kind, MergeCheckKind::Test);
    assert!(!checks[0].passed);
    assert_eq!(
        (checks[0].actor.as_str(), checks[0].commit_id.as_str()),
        ("tester two", commit(2).as_str())
    );
}

#[tokio::test]
async fn invalid_requirements_and_commits_are_rejected() {
    let (_directory, store) = store().await;
    let now = Utc::now();
    let batch = store
        .create_merge_batch("lead", "Batch", Some("project"), now)
        .await
        .unwrap();
    assert!(store
        .upsert_merge_branch(
            &batch.id,
            "branch",
            "workspace",
            None,
            &[MergeCheckKind::Test, MergeCheckKind::Test],
            now,
        )
        .await
        .is_err());
    assert!(store
        .upsert_merge_branch(&batch.id, "branch", "workspace", None, &[], now)
        .await
        .is_err());
    assert!(store
        .upsert_merge_branch(
            "missing",
            "branch",
            "workspace",
            None,
            &[MergeCheckKind::Test],
            now
        )
        .await
        .is_err());
    store
        .upsert_merge_branch(
            &batch.id,
            "branch",
            "workspace",
            None,
            &[MergeCheckKind::Test],
            now,
        )
        .await
        .unwrap();
    assert!(store
        .record_merge_check(
            &batch.id,
            "missing",
            MergeCheckKind::Test,
            true,
            "tester",
            "lead",
            "Lead",
            &commit(1),
            None,
            now,
        )
        .await
        .is_err());
    assert!(store
        .record_merge_check(
            &batch.id,
            "branch",
            MergeCheckKind::Test,
            true,
            "tester",
            "lead",
            "Lead",
            "not-a-commit",
            None,
            now,
        )
        .await
        .is_err());
}
