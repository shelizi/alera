use super::super::*;
use chrono::Utc;

async fn store() -> (tempfile::TempDir, RuntimeStore) {
    let directory = tempfile::tempdir().unwrap();
    let store = RuntimeStore::open_for_test(directory.path()).await.unwrap();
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
        .create_merge_batch("lead", "December fixes", Some("project"), false, now)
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
        .record_merge_check(NewMergeCheck {
            batch_id: &batch.id,
            branch_name: "fix/login",
            kind: MergeCheckKind::Test,
            passed: true,
            actor: "tester one",
            recorded_by_bot_id: "lead",
            recorded_by_name: "Lead",
            commit: &commit(1),
            note: Some("first run"),
            now,
        })
        .await
        .unwrap();
    store
        .record_merge_check(NewMergeCheck {
            batch_id: &batch.id,
            branch_name: "fix/login",
            kind: MergeCheckKind::Test,
            passed: false,
            actor: "tester two",
            recorded_by_bot_id: "lead",
            recorded_by_name: "Lead",
            commit: &commit(2),
            note: Some("new commit failed"),
            now,
        })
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
        .create_merge_batch("lead", "Batch", Some("project"), true, now)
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
        .record_merge_check(NewMergeCheck {
            batch_id: &batch.id,
            branch_name: "missing",
            kind: MergeCheckKind::Test,
            passed: true,
            actor: "tester",
            recorded_by_bot_id: "lead",
            recorded_by_name: "Lead",
            commit: &commit(1),
            note: None,
            now,
        })
        .await
        .is_err());
    assert!(store
        .record_merge_check(NewMergeCheck {
            batch_id: &batch.id,
            branch_name: "branch",
            kind: MergeCheckKind::Test,
            passed: true,
            actor: "tester",
            recorded_by_bot_id: "lead",
            recorded_by_name: "Lead",
            commit: "not-a-commit",
            note: None,
            now,
        })
        .await
        .is_err());
}
