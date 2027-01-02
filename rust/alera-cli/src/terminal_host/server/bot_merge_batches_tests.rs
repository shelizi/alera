use super::super::bot_work_requests_tests::tool as answered_at_once;
use super::super::bot_worker_dispatch_tests::Fixture;
use super::super::bot_worker_tracking_tests::working;
use super::super::merge_lane::MergeTurn;
use super::super::ServerCommand;
use crate::management_lead_rules as lead_rules;
use crate::management_work_mcp::is_merge_work;
use alera_core::runtime::RuntimeStore;
use git2::{BranchType, Repository, Signature};
use serde_json::{json, Value};
use std::fs;
use std::path::Path;
use std::time::Duration;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};

/// Starts it like a request of the lead and returns before it is done.
pub(super) async fn start(
    fixture: &mut Fixture,
    request_id: i64,
    name: &str,
    arguments: Value,
) -> Result<(), String> {
    let request = json!({"generation":fixture.generation,"capability":fixture.token,
        "tool":name,"arguments":arguments});
    let started = fixture
        .actor
        .try_start_deferred_request(2, request_id, "managementMcp.call", &request)
        .await
        .map_err(|error| error.to_string())?;
    assert!(started, "{name} must not run in the server");
    Ok(())
}

pub(super) async fn next_result(
    commands: &mut UnboundedReceiver<ServerCommand>,
) -> (i64, Result<Value, String>) {
    let found = async {
        loop {
            if let ServerCommand::ManagementLookupFinished {
                request_id, result, ..
            } = commands.recv().await.unwrap()
            {
                return (request_id, result.map_err(|error| error.to_string()));
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(30), found)
        .await
        .unwrap()
}

async fn tool(fixture: &mut Fixture, name: &str, arguments: Value) -> Result<Value, String> {
    if !is_merge_work(name) {
        return answered_at_once(fixture, name, arguments).await;
    }
    let (inbox, mut commands) = unbounded_channel();
    fixture.actor.inbox = inbox;
    start(fixture, 1, name, arguments).await?;
    next_result(&mut commands).await.1
}

/// Like a merge that takes long.
pub(super) async fn hold_lane(fixture: &Fixture) -> MergeTurn {
    let place = fixture.actor.rooms.merges.take_place().await.unwrap();
    place.turn().await.unwrap()
}

pub(super) fn merge_of(batch: &str, branch: &str) -> Value {
    json!({"batchId":batch,"branch":branch,"integrationBranch":"integration"})
}

/// One batch with branches that passed their check.
pub(super) async fn checked_batch(fixture: &mut Fixture, branches: &[(&str, &str)]) -> String {
    let batch = make_batch(fixture, "Ready").await;
    for (branch, tip) in branches {
        let added = json!({"batchId":batch,"branch":branch,"workspaceId":"workspace",
            "requiredChecks":["test"]});
        tool(fixture, "alera.add_merge_batch_branch", added)
            .await
            .unwrap();
        let check = json!({"batchId":batch,"branch":branch,"check":"test","passed":true,
            "commitId":tip});
        tool(fixture, "alera.record_merge_check", check)
            .await
            .unwrap();
    }
    batch
}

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

pub(super) fn branch_tip_id(repo: &Repository, name: &str) -> String {
    repo.find_branch(name, BranchType::Local)
        .unwrap()
        .get()
        .peel_to_commit()
        .unwrap()
        .id()
        .to_string()
}

pub(super) fn init_repo(dir: &Path) -> (Repository, String) {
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

pub(super) fn create_branch_with_commit(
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

pub(super) async fn setup_lead(repo_path: &Path) -> (Fixture, String) {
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

#[tokio::test]
async fn a_waiting_merge_holds_nothing_up_and_refuses_a_newer_commit() {
    let repo_dir = tempfile::tempdir().unwrap();
    let (repo, base) = init_repo(repo_dir.path());
    let tip = create_branch_with_commit(&repo, "feat/one", &base, "one.txt", "1\n", "one");
    let (mut fixture, _) = setup_lead(repo_dir.path()).await;
    let batch = checked_batch(&mut fixture, &[("feat/one", &tip)]).await;

    let running = hold_lane(&fixture).await;
    let (inbox, mut commands) = unbounded_channel();
    fixture.actor.inbox = inbox;
    start(
        &mut fixture,
        7,
        "alera.merge_batch_branch",
        merge_of(&batch, "feat/one"),
    )
    .await
    .unwrap();
    // The server answers others meanwhile, also about the same batch.
    let listed = answered_at_once(&mut fixture, "alera.list_merge_batches", json!({})).await;
    assert_eq!(listed.unwrap()["items"][0]["branches"], 1);
    start(
        &mut fixture,
        8,
        "alera.get_merge_batch",
        json!({"batchId":batch}),
    )
    .await
    .unwrap();
    let (request, seen) = next_result(&mut commands).await;
    assert_eq!((request, &seen.unwrap()["mergeable"]), (8, &json!(1)));

    let newer = create_branch_with_commit(&repo, "feat/one", &tip, "one.txt", "2\n", "newer");
    drop(running);
    let (request, refused) = next_result(&mut commands).await;
    let refused = refused.unwrap();
    assert_eq!(request, 7);
    assert_eq!(refused["merged"], false);
    assert_eq!(refused["reason"], "checksNotPassed");
    assert_eq!(refused["stale"], json!(["test"]));
    assert_eq!(refused["tip"], newer);
    assert_eq!(branch_tip_id(&repo, "integration"), base);
}

#[tokio::test]
async fn merges_run_in_order_and_are_stored_after_their_client_left() {
    let repo_dir = tempfile::tempdir().unwrap();
    let (repo, base) = init_repo(repo_dir.path());
    let one = create_branch_with_commit(&repo, "feat/one", &base, "one.txt", "1\n", "one");
    let two = create_branch_with_commit(&repo, "feat/two", &base, "two.txt", "2\n", "two");
    let (mut fixture, _) = setup_lead(repo_dir.path()).await;
    let batch = checked_batch(&mut fixture, &[("feat/one", &one), ("feat/two", &two)]).await;

    let running = hold_lane(&fixture).await;
    let (inbox, mut commands) = unbounded_channel();
    fixture.actor.inbox = inbox;
    for (request, branch) in [(1, "feat/one"), (2, "feat/two")] {
        start(
            &mut fixture,
            request,
            "alera.merge_batch_branch",
            merge_of(&batch, branch),
        )
        .await
        .unwrap();
    }
    fixture.actor.dispose_client(2).await;
    drop(running);

    let (first, result) = next_result(&mut commands).await;
    let result = result.unwrap();
    assert_eq!((first, &result["fastForward"]), (1, &json!(true)));
    let (second, result) = next_result(&mut commands).await;
    let result = result.unwrap();
    assert_eq!((second, &result["fastForward"]), (2, &json!(false)));
    assert_eq!(result["auditRecorded"], true);
    let merged = branch_tip_id(&repo, "integration");
    for (branch, commit) in [("feat/one", &one), ("feat/two", &merged)] {
        let entry = fixture
            .actor
            .runtime_store
            .merge_batch_branch(&batch, branch)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(entry.merged_commit_id.as_ref(), Some(commit));
    }
}

#[tokio::test]
async fn a_merge_whose_lead_changed_meanwhile_is_refused() {
    let repo_dir = tempfile::tempdir().unwrap();
    let (repo, base) = init_repo(repo_dir.path());
    let tip = create_branch_with_commit(&repo, "feat/one", &base, "one.txt", "1\n", "one");
    let (mut fixture, _) = setup_lead(repo_dir.path()).await;
    let batch = checked_batch(&mut fixture, &[("feat/one", &tip)]).await;

    let running = hold_lane(&fixture).await;
    let (inbox, mut commands) = unbounded_channel();
    fixture.actor.inbox = inbox;
    start(
        &mut fixture,
        1,
        "alera.merge_batch_branch",
        merge_of(&batch, "feat/one"),
    )
    .await
    .unwrap();
    sqlx::query("UPDATE roomState SET leadBotId='other-lead'")
        .execute(fixture.actor.runtime_store.pool())
        .await
        .unwrap();
    drop(running);
    assert!(next_result(&mut commands).await.1.is_err());
    assert_eq!(branch_tip_id(&repo, "integration"), base);
}

#[tokio::test]
async fn a_closing_host_starts_no_waiting_merge() {
    let repo_dir = tempfile::tempdir().unwrap();
    let (repo, base) = init_repo(repo_dir.path());
    let tip = create_branch_with_commit(&repo, "feat/one", &base, "one.txt", "1\n", "one");
    let (mut fixture, _) = setup_lead(repo_dir.path()).await;
    let batch = checked_batch(&mut fixture, &[("feat/one", &tip)]).await;

    let running = hold_lane(&fixture).await;
    let (inbox, mut commands) = unbounded_channel();
    fixture.actor.inbox = inbox;
    start(
        &mut fixture,
        1,
        "alera.merge_batch_branch",
        merge_of(&batch, "feat/one"),
    )
    .await
    .unwrap();
    let ends = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(50)).await;
        drop(running);
    });
    fixture.actor.dispose().await;
    // The Host waited for the one that was running.
    assert!(ends.is_finished());
    assert!(next_result(&mut commands).await.1.is_err());
    assert_eq!(branch_tip_id(&repo, "integration"), base);
}

#[tokio::test]
async fn a_closing_host_stores_the_merge_that_began() {
    let repo_dir = tempfile::tempdir().unwrap();
    let (repo, base) = init_repo(repo_dir.path());
    let tip = create_branch_with_commit(&repo, "feat/one", &base, "one.txt", "1\n", "one");
    let (mut fixture, _) = setup_lead(repo_dir.path()).await;
    let batch = checked_batch(&mut fixture, &[("feat/one", &tip)]).await;
    start(
        &mut fixture,
        1,
        "alera.merge_batch_branch",
        merge_of(&batch, "feat/one"),
    )
    .await
    .unwrap();
    fixture.actor.dispose().await;
    // Whether it had begun is up to the scheduler, but both have to agree.
    let entry = fixture
        .actor
        .runtime_store
        .merge_batch_branch(&batch, "feat/one")
        .await
        .unwrap()
        .unwrap();
    let moved = branch_tip_id(&repo, "integration") == tip;
    assert_eq!(entry.merged_commit_id.is_some(), moved);
}

#[tokio::test]
async fn hands_on_batch_refuses_a_branch_until_its_own_evidence_exists() {
    let repo_dir = tempfile::tempdir().unwrap();
    let (repo, base) = init_repo(repo_dir.path());
    for branch in ["feat/alpha", "feat/beta"] {
        create_branch_with_commit(&repo, branch, &base, "file.txt", "ready", branch);
    }
    let (mut fixture, _) = setup_lead(repo_dir.path()).await;
    let created = tool(
        &mut fixture,
        "alera.create_merge_batch",
        json!({"title":"Hands-on","requireHandsOn":true}),
    )
    .await
    .unwrap();
    let batch = created["batch"]["batchId"].as_str().unwrap();
    assert_eq!(created["batch"]["requireHandsOn"], true);
    for branch in ["feat/alpha", "feat/beta"] {
        tool(&mut fixture, "alera.add_merge_batch_branch",
            json!({"batchId":batch,"branch":branch,"workspaceId":"workspace","requiredChecks":["test"]}))
            .await.unwrap();
        tool(
            &mut fixture,
            "alera.record_merge_check",
            json!({"batchId":batch,"branch":branch,"check":"test","passed":true}),
        )
        .await
        .unwrap();
    }
    let check = json!({"batchId":batch,"branch":"feat/alpha","check":"handsOn","passed":true});
    assert!(
        tool(&mut fixture, "alera.record_merge_check", check.clone())
            .await
            .is_err()
    );
    let mut check = check;
    check["note"] = json!("Opened the app and verified the file appeared.");
    tool(&mut fixture, "alera.record_merge_check", check)
        .await
        .unwrap();
    let state = tool(
        &mut fixture,
        "alera.get_merge_batch",
        json!({"batchId":batch}),
    )
    .await
    .unwrap();
    assert_eq!(state["branches"][0]["mergeable"], true);
    assert_eq!(state["branches"][1]["missing"], json!(["handsOn"]));
    let refused = tool(
        &mut fixture,
        "alera.merge_batch_branch",
        merge_of(batch, "feat/beta"),
    )
    .await
    .unwrap();
    assert_eq!(refused["merged"], false);
    assert_eq!(refused["missing"], json!(["handsOn"]));
}
