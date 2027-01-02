use super::super::bot_merge_batches_tests::{
    branch_tip_id, checked_batch, create_branch_with_commit, hold_lane, init_repo, merge_of,
    next_result, setup_lead, start,
};
use crate::terminal_host::server::ServerCommand;
use alera_core::runtime::{BotReminderKind, MergeRunRecord};
use chrono::Utc;
use serde_json::json;
use std::time::Duration;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};

async fn woken(commands: &mut UnboundedReceiver<ServerCommand>) {
    let found =
        async { while !matches!(commands.recv().await.unwrap(), ServerCommand::BotWakeTick) {} };
    tokio::time::timeout(Duration::from_secs(30), found)
        .await
        .unwrap();
}

#[tokio::test]
async fn a_long_merge_answers_a_receipt_runs_once_and_tells_the_lead() {
    let repo_dir = tempfile::tempdir().unwrap();
    let (repo, base) = init_repo(repo_dir.path());
    let tip = create_branch_with_commit(&repo, "feat/one", &base, "one.txt", "1\n", "one");
    let (mut fixture, _) = setup_lead(repo_dir.path()).await;
    let batch = checked_batch(&mut fixture, &[("feat/one", &tip)]).await;
    fixture.actor.rooms.merges.receipt_after = Duration::from_millis(20);

    let running = hold_lane(&fixture).await;
    let (inbox, mut commands) = unbounded_channel();
    fixture.actor.inbox = inbox;
    let merge = merge_of(&batch, "feat/one");
    start(&mut fixture, 1, "alera.merge_batch_branch", merge.clone())
        .await
        .unwrap();
    let receipt = next_result(&mut commands).await.1.unwrap();
    assert_eq!(receipt["kind"], "mergeBatchBranchMerging");

    start(&mut fixture, 2, "alera.merge_batch_branch", merge)
        .await
        .unwrap();
    let again = next_result(&mut commands).await.1.unwrap();
    assert_eq!(again["startedAt"], receipt["startedAt"]);
    start(
        &mut fixture,
        3,
        "alera.get_merge_batch",
        json!({"batchId":batch}),
    )
    .await
    .unwrap();
    let seen = next_result(&mut commands).await.1.unwrap();
    assert_eq!(
        seen["branches"][0]["merging"]["startedAt"],
        receipt["startedAt"]
    );

    drop(running);
    woken(&mut commands).await;
    assert_eq!(branch_tip_id(&repo, "integration"), tip);
    let store = &fixture.actor.runtime_store;
    assert!(store.merge_runs().await.unwrap().is_empty());
    let told = store.queued_bot_reminders().await.unwrap();
    assert_eq!(told.len(), 1);
    assert_eq!(told[0].kind, BotReminderKind::MergeBatch);
    assert_eq!(told[0].title, "feat/one: merged");
    assert!(fixture
        .actor
        .rooms
        .merges
        .running
        .of(&batch, "feat/one")
        .is_none());
}

#[tokio::test]
async fn a_quick_merge_tells_the_lead_nothing_more() {
    let repo_dir = tempfile::tempdir().unwrap();
    let (repo, base) = init_repo(repo_dir.path());
    let tip = create_branch_with_commit(&repo, "feat/one", &base, "one.txt", "1\n", "one");
    let (mut fixture, _) = setup_lead(repo_dir.path()).await;
    let batch = checked_batch(&mut fixture, &[("feat/one", &tip)]).await;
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
    assert_eq!(next_result(&mut commands).await.1.unwrap()["merged"], true);
    let store = &fixture.actor.runtime_store;
    assert!(store.merge_runs().await.unwrap().is_empty());
    assert!(store.queued_bot_reminders().await.unwrap().is_empty());
}

#[tokio::test]
async fn the_next_host_judges_a_left_merge_from_git() {
    let repo_dir = tempfile::tempdir().unwrap();
    let (repo, base) = init_repo(repo_dir.path());
    let tip = create_branch_with_commit(&repo, "feat/one", &base, "one.txt", "1\n", "one");
    let (mut fixture, lead) = setup_lead(repo_dir.path()).await;
    let batch = checked_batch(&mut fixture, &[("feat/one", &tip)]).await;
    let mut run = MergeRunRecord {
        id: "run-1".into(),
        batch_id: batch.clone(),
        branch: "feat/one".into(),
        integration_branch: "integration".into(),
        repository_path: repo_dir.path().to_string_lossy().into_owned(),
        source_commit: tip.clone(),
        bot_id: lead,
        chat_id: "chat".into(),
        started_at: Utc::now(),
    };
    let lock = repo.path().join("refs/heads/integration.lock");
    std::fs::write(&lock, "").unwrap();
    fixture
        .actor
        .runtime_store
        .save_merge_run(&run)
        .await
        .unwrap();
    let (inbox, mut commands) = unbounded_channel();
    fixture.actor.inbox = inbox;
    // A look asked for so far went to the inbox that was replaced.
    fixture.actor.bot_wakes.tick.began();

    fixture.actor.settle_merge_runs().await;
    woken(&mut commands).await;
    fixture.actor.bot_wakes.tick.began();
    let store = fixture.actor.runtime_store.clone();
    let told = store.queued_bot_reminders().await.unwrap();
    assert_eq!(told[0].title, "feat/one: not merged");
    assert!(told[0].body.contains("integration.lock"));
    assert!(lock.exists());
    assert!(store.merge_runs().await.unwrap().is_empty());

    // Cut off after the branch had moved.
    std::fs::remove_file(&lock).unwrap();
    repo.reference(
        "refs/heads/integration",
        git2::Oid::from_str(&tip).unwrap(),
        true,
        "moved",
    )
    .unwrap();
    run.id = "run-2".into();
    store.save_merge_run(&run).await.unwrap();
    fixture.actor.settle_merge_runs().await;
    woken(&mut commands).await;
    let told = store.queued_bot_reminders().await.unwrap();
    assert_eq!(told[1].title, "feat/one: merged");
    let entry = store.merge_batch_branch(&batch, "feat/one").await.unwrap();
    assert_eq!(entry.unwrap().merged_commit_id, Some(tip));
}

#[test]
fn a_long_merge_is_told_by_its_parts_and_changed_files() {
    let repo_dir = tempfile::tempdir().unwrap();
    let (repo, base) = init_repo(repo_dir.path());
    let tip = create_branch_with_commit(&repo, "feat/one", &base, "one.txt", "1\n", "one");
    let tree = |id: &str| {
        let id = git2::Oid::from_str(id).unwrap();
        repo.find_commit(id).unwrap().tree().unwrap()
    };
    let files = super::super::link_safety::ensure_checkout_paths_do_not_traverse_links(
        &repo,
        &tree(&base),
        tree(&tip).id(),
    )
    .unwrap();
    assert_eq!(files, 1);

    let mut phases = super::Phases::start();
    phases.mark("mergeTrees");
    assert!(!phases.line().contains("files="));
    phases.changes(files);
    phases.mark("linkCheck");
    let line = phases.line();
    assert!(line.starts_with("mergeTrees="), "{line}");
    assert!(line.contains(" linkCheck="), "{line}");
    assert!(line.ends_with(" files=1"), "{line}");
}
