use super::*;
use git2::Status;

#[test]
fn provisional_status_never_infers_remote_actions() {
    use GitPrimaryAction::*;
    let staged = snapshot(&[Status::INDEX_MODIFIED], Some((2, 3)), false);
    assert_eq!(status_first_primary_action(Some(&staged), "message", false, false), Some(Commit));
    assert_eq!(status_first_primary_action(Some(&staged), "", false, false), None);
    assert_eq!(status_first_primary_action(Some(&staged), "", false, true), Some(Sync));
    let changed = snapshot(&[Status::WT_MODIFIED], Some((2, 3)), false);
    assert_eq!(status_first_primary_action(Some(&changed), "", false, false), Some(StageAll));
    assert_eq!(status_first_primary_action(Some(&changed), "", true, false), None);
    let truncated = snapshot(&[Status::WT_MODIFIED], None, true);
    assert_eq!(status_first_primary_action(Some(&truncated), "", false, false), None);
    let conflicted = snapshot(&[Status::CONFLICTED, Status::INDEX_MODIFIED], None, false);
    assert_eq!(status_first_primary_action(Some(&conflicted), "message", false, false), None);
    let mut resolved_merge = snapshot(&[], None, false);
    resolved_merge.merge_in_progress = true;
    assert_eq!(status_first_primary_action(Some(&resolved_merge), "Merge branch 'feature'", false, false), Some(Commit));
    assert_eq!(status_first_primary_action(Some(&resolved_merge), "Merge branch 'feature'", false, true), Some(Commit));
    assert_eq!(status_first_primary_action(Some(&resolved_merge), "", false, true), Some(PublishBranch));
}

#[test]
fn split_status_publishes_without_metadata_and_preserves_rows_on_merge() {
    let dir = tempfile::tempdir().unwrap();
    let repo = git2::Repository::init(dir.path()).unwrap();
    let sig = git2::Signature::now("QA", "qa@example.invalid").unwrap();
    let tree = repo.find_tree(repo.index().unwrap().write_tree().unwrap()).unwrap();
    let oid = repo.commit(Some("HEAD"), &sig, &sig, "initial", &tree, &[]).unwrap();
    drop(tree);
    let name = repo.head().unwrap().shorthand().unwrap().to_owned();
    repo.branch("another", &repo.find_commit(oid).unwrap(), false).unwrap();
    fs::write(dir.path().join("new.txt"), "one").unwrap();
    let GitStatusRead { mut snapshot, identity } = GitSnapshot::load_status(dir.path()).unwrap();
    assert_eq!(snapshot.changed_files.len(), 1);
    assert!(snapshot.upstream_configured);
    assert!(!snapshot.has_stashes);
    let row_storage = snapshot.changed_files.as_ptr();
    let rows = snapshot.visible_rows("");
    // The metadata read neither rescans nor replaces the changed rows.
    fs::write(dir.path().join("later.txt"), "two").unwrap();
    let metadata = GitMetadataRead::load(dir.path()).unwrap();
    let branches = metadata.apply_to(&identity, &mut snapshot).unwrap();
    assert!(branches.contains(&name));
    assert!(branches.contains(&"another".into()));
    assert!(!snapshot.upstream_configured);
    assert_eq!(snapshot.changed_files.as_ptr(), row_storage);
    assert_eq!(snapshot.visible_rows(""), rows);
    assert_eq!(GitSnapshot::load(dir.path()).unwrap().changed_files.len(), 2);
}

#[test]
fn metadata_from_a_new_head_or_another_repository_cannot_merge() {
    let dir = tempfile::tempdir().unwrap();
    let repo = git2::Repository::init(dir.path()).unwrap();
    let sig = git2::Signature::now("QA", "qa@example.invalid").unwrap();
    let tree = repo.find_tree(repo.index().unwrap().write_tree().unwrap()).unwrap();
    let oid = repo.commit(Some("HEAD"), &sig, &sig, "initial", &tree, &[]).unwrap();
    let GitStatusRead { mut snapshot, identity } = GitSnapshot::load_status(dir.path()).unwrap();
    let parent = repo.find_commit(oid).unwrap();
    repo.commit(Some("HEAD"), &sig, &sig, "next", &tree, &[&parent]).unwrap();
    assert!(GitMetadataRead::load(dir.path()).unwrap().apply_to(&identity, &mut snapshot).is_err());
    assert!(snapshot.upstream_configured);
    let other = tempfile::tempdir().unwrap();
    let _other_repo = git2::Repository::init(other.path()).unwrap();
    assert!(GitMetadataRead::load(other.path()).unwrap().apply_to(&identity, &mut snapshot).is_err());
}

#[test]
fn blocked_metadata_lane_coalesces_latest_status_and_retires_old_completions() {
    let identity = GitStatusIdentity { root: PathBuf::from("repo"), branch: "main".into(), head_oid: None };
    let mut queue = GitMetadataQueue::default();
    queue.invalidate();
    queue.enqueue(identity.clone());
    let blocked = queue.next().unwrap();
    assert!(!queue.ready());
    // A thousand status completions while metadata is blocked leave
    // only one newest request. No stale result can enable remote actions.
    for i in 0..1000 {
        queue.invalidate();
        queue.enqueue(GitStatusIdentity { branch: format!("branch-{i}"), ..identity.clone() });
        assert!(queue.next().is_none());
    }
    assert!(!queue.is_current(&blocked));
    queue.complete(&blocked, true);
    assert!(!queue.ready());
    let latest = queue.next().unwrap();
    assert_eq!(latest.identity.branch, "branch-999");
    assert!(queue.is_current(&latest));
    queue.complete(&latest, true);
    assert!(queue.ready());
    queue.reset();
    queue.enqueue(identity);
    let new = queue.next().unwrap();
    queue.complete(&latest, true);
    assert!(queue.is_current(&new));
    assert!(!queue.ready());
    queue.complete(&new, false);
    assert!(!queue.ready());
    assert!(queue.next().is_none());
}

fn snapshot(
    statuses: &[Status],
    tracking: Option<(usize, usize)>,
    truncated: bool,
) -> GitSnapshot {
    GitSnapshot {
        branch: "main".into(),
        upstream_configured: tracking.is_some(),
        has_stashes: false,
        has_head_commit: true,
        merge_in_progress: false,
        merge_message: None,
        upstream: tracking.map(|(ahead, behind)| GitUpstreamState {
            name: "origin/main".into(),
            ahead,
            behind,
        }),
        changed_files: statuses
            .iter()
            .enumerate()
            .map(|(index, status)| GitChange {
                relative: PathBuf::from(format!("file-{index}.txt")),
                label: "M",
                status: *status,
                ..GitChange::new(PathBuf::new(), git2::Status::CURRENT)
            })
            .collect(),
        truncated,
        repository_root: PathBuf::from("test-repo"),
    }
}

#[test]
fn adaptive_actions_follow_classic_sync_label_and_safe_upstream_actions() {
    use GitPrimaryAction::*;
    assert_eq!(classic_primary_action(None, "message", false), None);
    let staged = snapshot(&[Status::INDEX_MODIFIED], None, false);
    assert_eq!(classic_primary_action(Some(&staged), "  ", false), Some(PublishBranch));
    assert_eq!(classic_primary_action(Some(&staged), "message", false), Some(Commit));
    assert_eq!(classic_primary_action(Some(&staged), "message", true), None);
    let conflicts = snapshot(&[Status::CONFLICTED, Status::INDEX_MODIFIED], None, false);
    assert_eq!(classic_primary_action(Some(&conflicts), "message", false), Some(Fetch));
    let stageable = snapshot(&[Status::WT_MODIFIED, Status::WT_NEW], None, false);
    assert_eq!(classic_primary_action(Some(&stageable), "", false), Some(PublishBranch));
    let limited = snapshot(&[Status::WT_MODIFIED], None, true);
    assert_eq!(classic_primary_action(Some(&limited), "", false), Some(PublishBranch));
    let mut stale = stageable.clone();
    stale.upstream_configured = true;
    assert_eq!(classic_primary_action(Some(&stale), "", false), Some(Fetch));
    let mut no_branch = stageable.clone();
    no_branch.branch = "(detached or unborn HEAD)".into();
    assert_eq!(classic_primary_action(Some(&no_branch), "", false), Some(StageAll));
    let mut detached = staged.clone();
    detached.branch = "HEAD".into();
    assert_eq!(classic_primary_action(Some(&detached), "", false), Some(Fetch));
    // A tracked branch without upstream changes can Stage All, not Publish.
    let tracked_stageable = snapshot(&[Status::WT_MODIFIED], Some((0, 0)), false);
    assert_eq!(classic_primary_action(Some(&tracked_stageable), "", false), Some(StageAll));
    for (ahead, behind, expected) in [
        (0, 0, Fetch),
        (0, 3, Pull),
        (2, 0, Push),
        (2, 3, Sync),
    ] {
        let repo = snapshot(&[], Some((ahead, behind)), false);
        assert_eq!(classic_primary_action(Some(&repo), "", false), Some(expected));
    }
}

#[test]
fn configured_but_unfetched_upstream_shows_fetch_not_publish() {
    let dir = tempfile::tempdir().unwrap();
    let repo = git2::Repository::init(dir.path()).unwrap();
    let signature = git2::Signature::now("QA", "qa@example.invalid").unwrap();
    let tree_oid = repo.index().unwrap().write_tree().unwrap();
    let tree = repo.find_tree(tree_oid).unwrap();
    repo.commit(Some("HEAD"), &signature, &signature, "initial", &tree, &[]).unwrap();
    drop(tree);
    let branch = repo.head().unwrap().shorthand().unwrap().to_owned();
    let mut config = repo.config().unwrap();
    config.set_str(&format!("branch.{branch}.remote"), "origin").unwrap();
    config.set_str(&format!("branch.{branch}.merge"), &format!("refs/heads/{branch}")).unwrap();
    let snapshot = GitSnapshot::load(dir.path()).unwrap();
    assert!(snapshot.upstream.is_none());
    assert!(snapshot.upstream_configured);
    assert_eq!(classic_primary_action(Some(&snapshot), "", false), Some(GitPrimaryAction::Fetch));
}

#[test]
fn fetched_local_upstream_ahead_status_is_read_only() {
    let dir = tempfile::tempdir().unwrap();
    let repo = git2::Repository::init(dir.path()).unwrap();
    let relative = Path::new("tracked.txt");
    fs::write(dir.path().join(relative), "first\n").unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(relative).unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let sig = git2::Signature::now("QA", "qa@example.invalid").unwrap();
    let initial = repo.commit(Some("HEAD"), &sig, &sig, "initial", &tree, &[]).unwrap();
    drop(tree);
    drop(index);
    let branch_name = repo.head().unwrap().shorthand().unwrap().to_owned();
    repo.remote("origin", "https://example.invalid/repo").unwrap();
    repo.reference(&format!("refs/remotes/origin/{branch_name}"), initial, true, "QA remote")
        .unwrap();
    repo.find_branch(&branch_name, git2::BranchType::Local).unwrap()
        .set_upstream(Some(&format!("origin/{branch_name}"))).unwrap();
    let before_head = repo.head().unwrap().target();
    let before_index = fs::read(repo.path().join("index")).unwrap();
    let state = GitSnapshot::load(dir.path()).unwrap();
    assert_eq!(state.upstream.as_ref().map(|track| (track.ahead, track.behind)), Some((0, 0)));
    assert_eq!(repo.head().unwrap().target(), before_head);
    assert_eq!(fs::read(repo.path().join("index")).unwrap(), before_index);
    fs::write(dir.path().join(relative), "second\n").unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(relative).unwrap();
    index.write().unwrap();
    let next_tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let parent = repo.find_commit(initial).unwrap();
    repo.commit(Some("HEAD"), &sig, &sig, "second", &next_tree, &[&parent]).unwrap();
    drop(next_tree);
    drop(index);
    let ahead = GitSnapshot::load(dir.path()).unwrap();
    assert_eq!(ahead.upstream.as_ref().map(|track| (track.ahead, track.behind)), Some((1, 0)));
}

#[test]
fn all_changes_preview_is_bounded_and_never_writes_git_or_worktree() {
    let dir = tempfile::tempdir().unwrap();
    let repo = git2::Repository::init(dir.path()).unwrap();
    let file = dir.path().join("a.txt");
    fs::write(&file, "base\n").unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(Path::new("a.txt")).unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let sig = git2::Signature::now("QA", "qa@example.invalid").unwrap();
    repo.commit(Some("HEAD"), &sig, &sig, "base", &tree, &[]).unwrap();
    drop(tree);
    drop(index);
    fs::write(&file, "modified\n").unwrap();
    fs::write(dir.path().join("untracked.txt"), "new\n").unwrap();
    let before_head = repo.head().unwrap().target();
    let before_index = fs::read(repo.path().join("index")).unwrap();
    let before_file = fs::read(&file).unwrap();
    let result = read_all_changes_diff(dir.path()).unwrap();
    assert!(result.text.contains("a.txt"));
    assert!(result.text.contains("untracked.txt"));
    assert!(result.text.contains("read-only"));
    assert!(result.text.len() <= MAX_ALL_CHANGES_BYTES + 200);
    assert_eq!(repo.head().unwrap().target(), before_head);
    assert_eq!(fs::read(repo.path().join("index")).unwrap(), before_index);
    assert_eq!(fs::read(&file).unwrap(), before_file);
}
