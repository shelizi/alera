use super::bot_work_requests_tests::tool;
use super::bot_worker_dispatch_tests::Fixture;
use super::bot_worker_tracking_tests::working;
use crate::management_lead_rules as lead_rules;
use alera_core::runtime::RuntimeStore;
use git2::{BranchType, Repository, Signature};
use serde_json::json;
use std::fs;
use std::path::Path;

fn sig() -> Signature<'static> {
    Signature::now("Test User", "test@example.com").unwrap()
}

fn commit_file(repo: &Repository, file: &str, contents: &str, message: &str) -> String {
    let workdir = repo.workdir().unwrap();
    let full = workdir.join(file);
    if let Some(parent) = full.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(&full, contents).unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(Path::new(file)).unwrap();
    index.write().unwrap();
    let tree_id = index.write_tree().unwrap();
    let tree = repo.find_tree(tree_id).unwrap();
    let parent = repo.head().ok().and_then(|head| head.peel_to_commit().ok());
    let parents: Vec<_> = parent.iter().collect();
    let oid = repo
        .commit(Some("HEAD"), &sig(), &sig(), message, &tree, &parents)
        .unwrap();
    oid.to_string()
}

fn branch_tip_id(repo: &Repository, name: &str) -> String {
    repo.find_branch(name, BranchType::Local)
        .unwrap()
        .get()
        .peel_to_commit()
        .unwrap()
        .id()
        .to_string()
}

fn init_repo(dir: &Path) -> (Repository, String) {
    let repo = Repository::init(dir).unwrap();
    let mut config = repo.config().unwrap();
    config.set_str("user.name", "Test User").unwrap();
    config.set_str("user.email", "test@example.com").unwrap();
    config.set_bool("core.autocrlf", false).unwrap();
    let base = commit_file(&repo, "shared.txt", "base\n", "base");
    let head = repo.head().unwrap().target().unwrap();
    let base_commit = repo.find_commit(head).unwrap();
    repo.branch("integration", &base_commit, true).unwrap();
    drop(base_commit);
    repo.set_head("refs/heads/integration").unwrap();
    repo.checkout_head(Some(git2::build::CheckoutBuilder::new().force()))
        .unwrap();
    (repo, base)
}

fn create_branch_with_commit(
    repo: &Repository,
    branch: &str,
    from: &str,
    file: &str,
    contents: &str,
    message: &str,
) -> String {
    let parent = repo
        .find_commit(git2::Oid::from_str(from).unwrap())
        .unwrap();
    repo.branch(branch, &parent, true).unwrap();
    let mut builder = repo.treebuilder(Some(&parent.tree().unwrap())).unwrap();
    let blob = repo.blob(contents.as_bytes()).unwrap();
    builder.insert(file, blob, 0o100644).unwrap();
    let tree = repo.find_tree(builder.write().unwrap()).unwrap();
    let oid = repo
        .commit(
            Some(&format!("refs/heads/{branch}")),
            &sig(),
            &sig(),
            message,
            &tree,
            &[&parent],
        )
        .unwrap();
    oid.to_string()
}

async fn setup_lead(repo_path: &Path) -> (Fixture, String) {
    let fixture = working("claude").await;
    let store = fixture.actor.runtime_store.clone();
    let path_str = repo_path.to_string_lossy().to_string();
    sqlx::query("UPDATE workspaces SET path=? WHERE id='workspace'")
        .bind(&path_str)
        .execute(store.pool())
        .await
        .unwrap();
    let lead_bot_id = fixture
        .actor
        .calling_bot(&fixture.generation)
        .await
        .unwrap();
    sqlx::query("INSERT INTO roomState(id,leadBotId) VALUES(1,?) ON CONFLICT(id) DO UPDATE SET leadBotId=excluded.leadBotId")
        .bind(&lead_bot_id)
        .execute(store.pool())
        .await
        .unwrap();
    (fixture, lead_bot_id)
}

async fn make_batch(fixture: &mut Fixture, title: &str) -> String {
    let created = tool(fixture, "alera.create_merge_batch", json!({"title": title}))
        .await
        .unwrap();
    assert_eq!(created["next"], lead_rules::BATCH_CREATED);
    created["batch"]["batchId"].as_str().unwrap().to_owned()
}

async fn record_all_checks(
    fixture: &mut Fixture,
    batch_id: &str,
    branch: &str,
    commit: &str,
    actor: &str,
) {
    for kind in ["verification", "review", "test"] {
        tool(
            fixture,
            "alera.record_merge_check",
            json!({
                "batchId": batch_id,
                "branch": branch,
                "check": kind,
                "passed": true,
                "actor": actor,
                "commitId": commit,
            }),
        )
        .await
        .unwrap();
    }
}

#[tokio::test]
async fn merge_gate_blocks_missing_failed_and_stale_checks_and_persists() {
    let repo_dir = tempfile::tempdir().unwrap();
    let (repo, base) = init_repo(repo_dir.path());
    let tip1 =
        create_branch_with_commit(&repo, "feat/alpha", &base, "alpha.txt", "v1\n", "alpha v1");
    let (mut fixture, _lead_id) = setup_lead(repo_dir.path()).await;
    let batch_id = make_batch(&mut fixture, "Batch 3").await;

    let added = tool(
        &mut fixture,
        "alera.add_merge_batch_branch",
        json!({
            "batchId": batch_id,
            "branch": "feat/alpha",
            "workspaceId": "workspace",
            "requiredChecks": ["verification", "review", "test"],
        }),
    )
    .await
    .unwrap();
    assert_eq!(added["tip"], tip1);
    assert_eq!(added["next"], lead_rules::BATCH_BRANCH_ADDED);

    // 1) Missing checks -> refused.
    let refused = tool(
        &mut fixture,
        "alera.merge_batch_branch",
        json!({
            "batchId": batch_id,
            "branch": "feat/alpha",
            "integrationBranch": "integration",
        }),
    )
    .await
    .unwrap();
    assert_eq!(refused["merged"], false);
    assert_eq!(refused["reason"], "checksNotPassed");
    assert_eq!(
        refused["missing"],
        json!(["verification", "review", "test"])
    );
    assert_eq!(branch_tip_id(&repo, "integration"), base);

    // 2) Record checks with uppercase commit SHA; actor stays distinct from recordedBy.name.
    let rec = tool(
        &mut fixture,
        "alera.record_merge_check",
        json!({
            "batchId": batch_id,
            "branch": "feat/alpha",
            "check": "verification",
            "passed": true,
            "actor": "Fake Verifier",
            "commitId": tip1.to_ascii_uppercase(),
        }),
    )
    .await
    .unwrap();
    assert_eq!(rec["stale"], false);
    assert_eq!(rec["next"], lead_rules::BATCH_CHECK_RECORDED);
    assert_eq!(rec["actor"], "Fake Verifier");
    assert_eq!(rec["recordedBy"]["name"], "Scout");
    assert_eq!(rec["commitId"], tip1);

    tool(
        &mut fixture,
        "alera.record_merge_check",
        json!({
            "batchId": batch_id,
            "branch": "feat/alpha",
            "check": "review",
            "passed": false,
            "actor": "Fake Reviewer",
            "commitId": tip1,
        }),
    )
    .await
    .unwrap();
    tool(
        &mut fixture,
        "alera.record_merge_check",
        json!({
            "batchId": batch_id,
            "branch": "feat/alpha",
            "check": "test",
            "passed": true,
            "actor": "Fake Tester",
            "commitId": tip1,
        }),
    )
    .await
    .unwrap();

    let refused_failed = tool(
        &mut fixture,
        "alera.merge_batch_branch",
        json!({
            "batchId": batch_id,
            "branch": "feat/alpha",
            "integrationBranch": "integration",
        }),
    )
    .await
    .unwrap();
    assert_eq!(refused_failed["merged"], false);
    assert_eq!(refused_failed["failed"], json!(["review"]));
    assert_eq!(refused_failed["next"], lead_rules::BATCH_REFUSED);
    assert_eq!(branch_tip_id(&repo, "integration"), base);

    // 3) New commit invalidates old checks.
    let tip2 =
        create_branch_with_commit(&repo, "feat/alpha", &tip1, "alpha.txt", "v2\n", "alpha v2");
    let summary = tool(
        &mut fixture,
        "alera.get_merge_batch",
        json!({"batchId": batch_id}),
    )
    .await
    .unwrap();
    assert_eq!(summary["total"], 1);
    assert_eq!(summary["mergeable"], 0);
    assert_eq!(summary["next"], lead_rules::BATCH_MERGE);
    assert!(summary["branches"][0].get("checks").is_none());
    assert_eq!(
        summary["branches"][0]["stale"],
        json!(["verification", "review", "test"])
    );

    let detailed = tool(
        &mut fixture,
        "alera.get_merge_batch",
        json!({"batchId": batch_id, "details": true}),
    )
    .await
    .unwrap();
    assert_eq!(
        detailed["branches"][0]["checks"].as_array().unwrap().len(),
        3
    );

    // 4) Passing checks on tip2 allows fast-forward merge.
    record_all_checks(&mut fixture, &batch_id, "feat/alpha", &tip2, "Fake Agent").await;
    let merged = tool(
        &mut fixture,
        "alera.merge_batch_branch",
        json!({
            "batchId": batch_id,
            "branch": "feat/alpha",
            "integrationBranch": "integration",
        }),
    )
    .await
    .unwrap();
    assert_eq!(merged["merged"], true);
    assert_eq!(merged["fastForward"], true);
    assert_eq!(branch_tip_id(&repo, "integration"), tip2);
    assert_eq!(
        fs::read_to_string(repo_dir.path().join("alpha.txt")).unwrap(),
        "v2\n"
    );

    // 5) Reopening RuntimeStore keeps the batch and merge audit.
    let db_dir = fixture.dir.path().to_path_buf();
    let reopened = RuntimeStore::open(&db_dir).await.unwrap();
    let saved = reopened
        .merge_batch_branch(&batch_id, "feat/alpha")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(saved.merged_commit_id.as_deref(), Some(tip2.as_str()));
    assert_eq!(saved.integration_branch.as_deref(), Some("integration"));
}

#[tokio::test]
async fn clean_three_way_merge_succeeds_and_conflict_leaves_repo_unchanged() {
    let repo_dir = tempfile::tempdir().unwrap();
    let (repo, base) = init_repo(repo_dir.path());
    let clean_tip = create_branch_with_commit(
        &repo,
        "feat/clean",
        &base,
        "clean.txt",
        "clean\n",
        "add clean",
    );
    let conflict_tip = create_branch_with_commit(
        &repo,
        "feat/conflict",
        &base,
        "shared.txt",
        "from-branch\n",
        "edit shared",
    );
    // Advance integration on shared.txt so both branches diverge.
    let integration_before = commit_file(&repo, "shared.txt", "from-integration\n", "main edit");

    let (mut fixture, _lead_id) = setup_lead(repo_dir.path()).await;
    let batch_id = make_batch(&mut fixture, "Diverged Batch").await;

    for branch in ["feat/clean", "feat/conflict"] {
        tool(
            &mut fixture,
            "alera.add_merge_batch_branch",
            json!({
                "batchId": batch_id,
                "branch": branch,
                "workspaceId": "workspace",
                "requiredChecks": ["test"],
            }),
        )
        .await
        .unwrap();
    }
    tool(
        &mut fixture,
        "alera.record_merge_check",
        json!({"batchId": batch_id, "branch": "feat/clean", "check": "test", "passed": true, "commitId": clean_tip}),
    )
    .await
    .unwrap();
    tool(
        &mut fixture,
        "alera.record_merge_check",
        json!({"batchId": batch_id, "branch": "feat/conflict", "check": "test", "passed": true, "commitId": conflict_tip}),
    )
    .await
    .unwrap();

    // Clean 3-way merge succeeds.
    let clean = tool(
        &mut fixture,
        "alera.merge_batch_branch",
        json!({
            "batchId": batch_id,
            "branch": "feat/clean",
            "integrationBranch": "integration",
        }),
    )
    .await
    .unwrap();
    assert_eq!(clean["merged"], true);
    assert_eq!(clean["fastForward"], false);
    let after_clean = branch_tip_id(&repo, "integration");
    assert_ne!(after_clean, integration_before);
    assert_eq!(
        fs::read_to_string(repo_dir.path().join("clean.txt")).unwrap(),
        "clean\n"
    );

    // Conflicting merge stops cleanly without moving integration or leaving conflict markers.
    let conflict = tool(
        &mut fixture,
        "alera.merge_batch_branch",
        json!({
            "batchId": batch_id,
            "branch": "feat/conflict",
            "integrationBranch": "integration",
        }),
    )
    .await
    .unwrap();
    assert_eq!(conflict["merged"], false);
    assert_eq!(conflict["reason"], "conflict");
    assert_eq!(conflict["restored"], true);
    assert_eq!(conflict["next"], lead_rules::BATCH_CONFLICT);
    assert_eq!(conflict["conflicts"], json!(["shared.txt"]));
    assert_eq!(branch_tip_id(&repo, "integration"), after_clean);
    assert_eq!(repo.state(), git2::RepositoryState::Clean);
    assert_eq!(
        fs::read_to_string(repo_dir.path().join("shared.txt")).unwrap(),
        "from-integration\n"
    );
}

#[tokio::test]
async fn non_lead_and_dirty_worktree_and_wrong_branch_are_rejected() {
    let repo_dir = tempfile::tempdir().unwrap();
    let (repo, base) = init_repo(repo_dir.path());
    let tip = create_branch_with_commit(&repo, "feat/one", &base, "one.txt", "1\n", "one");

    let (mut fixture, lead_id) = setup_lead(repo_dir.path()).await;
    let store = fixture.actor.runtime_store.clone();
    // Temporarily assign a different bot as lead.
    sqlx::query("INSERT INTO roomState(id,leadBotId) VALUES(1,'other-lead') ON CONFLICT(id) DO UPDATE SET leadBotId=excluded.leadBotId")
        .execute(store.pool())
        .await
        .unwrap();
    let denied = tool(&mut fixture, "alera.list_merge_batches", json!({})).await;
    assert!(denied.is_err());

    sqlx::query("INSERT INTO roomState(id,leadBotId) VALUES(1,?) ON CONFLICT(id) DO UPDATE SET leadBotId=excluded.leadBotId")
        .bind(&lead_id)
        .execute(store.pool())
        .await
        .unwrap();
    let batch_id = make_batch(&mut fixture, "Guards").await;
    tool(
        &mut fixture,
        "alera.add_merge_batch_branch",
        json!({
            "batchId": batch_id,
            "branch": "feat/one",
            "workspaceId": "workspace",
            "requiredChecks": ["test"],
        }),
    )
    .await
    .unwrap();
    tool(
        &mut fixture,
        "alera.record_merge_check",
        json!({"batchId": batch_id, "branch": "feat/one", "check": "test", "passed": true, "commitId": tip}),
    )
    .await
    .unwrap();

    // Dirty worktree is refused.
    fs::write(repo_dir.path().join("dirty.txt"), "wip\n").unwrap();
    let dirty = tool(
        &mut fixture,
        "alera.merge_batch_branch",
        json!({
            "batchId": batch_id,
            "branch": "feat/one",
            "integrationBranch": "integration",
        }),
    )
    .await;
    assert!(dirty.is_err());
    fs::remove_file(repo_dir.path().join("dirty.txt")).unwrap();

    // Wrong integration branch name is refused.
    let other_parent = repo
        .find_commit(git2::Oid::from_str(&base).unwrap())
        .unwrap();
    repo.branch("other", &other_parent, true).unwrap();
    let wrong = tool(
        &mut fixture,
        "alera.merge_batch_branch",
        json!({
            "batchId": batch_id,
            "branch": "feat/one",
            "integrationBranch": "other",
        }),
    )
    .await;
    assert!(wrong.is_err());
    assert_eq!(branch_tip_id(&repo, "integration"), base);
}
