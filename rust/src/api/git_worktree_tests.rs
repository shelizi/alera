use super::*;

#[test]
fn creates_lists_and_removes_worktree() {
    let repo = init_repo();
    let worktree_base = tempfile::tempdir().expect("tempdir");
    let worktree_path = path_str(&worktree_base.path().join("feature"));

    create_worktree(
        path_str(repo.path()),
        "feature".to_string(),
        worktree_path.clone(),
        "main".to_string(),
        false,
    )
    .unwrap();

    assert!(branch_exists(path_str(repo.path()), "feature".to_string()).unwrap());
    let worktrees = list_worktrees(path_str(repo.path())).unwrap();
    assert!(worktrees.iter().any(|entry| entry.branch == "feature"));
    assert!(worktrees.iter().any(|entry| entry.branch == "main"));

    remove_worktree(path_str(repo.path()), worktree_path.clone(), true).unwrap();
    let worktrees = list_worktrees(path_str(repo.path())).unwrap();
    assert!(!worktrees.iter().any(|entry| entry.branch == "feature"));

    delete_branch(path_str(repo.path()), "feature".to_string(), true).unwrap();
    assert!(!branch_exists(path_str(repo.path()), "feature".to_string()).unwrap());
}

#[cfg(windows)]
#[test]
fn removing_worktree_keeps_a_junction_target() {
    let repo = init_repo();
    let worktree_base = tempfile::tempdir().expect("tempdir");
    let target = tempfile::tempdir().expect("junction target");
    let worktree_path = worktree_base.path().join("feature");
    let linked_path = worktree_path.join("linked-content");
    let target_file = target.path().join("keep.txt");
    std::fs::write(&target_file, b"outside worktree data").unwrap();

    create_worktree(
        path_str(repo.path()),
        "feature".to_string(),
        path_str(&worktree_path),
        "main".to_string(),
        false,
    )
    .unwrap();
    create_junction(&linked_path, target.path());

    remove_worktree(path_str(repo.path()), path_str(&worktree_path), true).unwrap();

    assert_eq!(
        std::fs::read(&target_file).unwrap(),
        b"outside worktree data"
    );
    assert!(std::fs::symlink_metadata(&linked_path).is_err());
}

#[cfg(windows)]
#[test]
fn locked_worktree_keeps_its_junction_until_removal_is_allowed() {
    let repo = init_repo();
    std::fs::write(repo.path().join(".gitignore"), "linked-content/\n").unwrap();
    run_git(repo.path(), &["add", ".gitignore"]);
    run_git(repo.path(), &["commit", "-m", "ignore junction fixture"]);
    let worktree_base = tempfile::tempdir().expect("tempdir");
    let target = tempfile::tempdir().expect("junction target");
    let worktree_path = worktree_base.path().join("feature");
    let linked_path = worktree_path.join("linked-content");
    let target_file = target.path().join("keep.txt");
    std::fs::write(&target_file, b"outside worktree data").unwrap();
    create_worktree(
        path_str(repo.path()),
        "feature".to_string(),
        path_str(&worktree_path),
        "main".to_string(),
        false,
    )
    .unwrap();
    create_junction(&linked_path, target.path());
    Repository::open(repo.path())
        .unwrap()
        .find_worktree("feature")
        .unwrap()
        .lock(Some("fixture lock"))
        .unwrap();

    assert!(remove_worktree(path_str(repo.path()), path_str(&worktree_path), false).is_err());
    assert!(std::fs::symlink_metadata(&linked_path).is_ok());
    assert_eq!(
        std::fs::read(&target_file).unwrap(),
        b"outside worktree data"
    );
    std::fs::remove_dir(&linked_path).unwrap();
}

#[cfg(windows)]
#[test]
fn dirty_worktree_keeps_its_ignored_junction_until_removal_is_allowed() {
    let repo = init_repo();
    std::fs::write(repo.path().join(".gitignore"), "linked-content/\n").unwrap();
    run_git(repo.path(), &["add", ".gitignore"]);
    run_git(repo.path(), &["commit", "-m", "ignore junction fixture"]);
    let worktree_base = tempfile::tempdir().expect("tempdir");
    let target = tempfile::tempdir().expect("junction target");
    let worktree_path = worktree_base.path().join("feature");
    let linked_path = worktree_path.join("linked-content");
    let target_file = target.path().join("keep.txt");
    std::fs::write(&target_file, b"outside worktree data").unwrap();
    create_worktree(
        path_str(repo.path()),
        "feature".to_string(),
        path_str(&worktree_path),
        "main".to_string(),
        false,
    )
    .unwrap();
    create_junction(&linked_path, target.path());
    std::fs::write(worktree_path.join("unsaved.txt"), b"keep me").unwrap();

    assert!(remove_worktree(path_str(repo.path()), path_str(&worktree_path), false).is_err());
    assert!(std::fs::symlink_metadata(&linked_path).is_ok());
    assert_eq!(
        std::fs::read(&target_file).unwrap(),
        b"outside worktree data"
    );
    std::fs::remove_dir(&linked_path).unwrap();
}

#[cfg(windows)]
fn create_junction(link: &std::path::Path, target: &std::path::Path) {
    let output = alera_core::child_process::windowless_command("cmd.exe")
        .args(["/D", "/C", "mklink", "/J"])
        .arg(link)
        .arg(target)
        .output()
        .expect("create junction");
    assert!(
        output.status.success(),
        "junction setup failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn creates_worktree_from_existing_branch() {
    let repo = init_repo();
    run_git(repo.path(), &["branch", "feature/existing"]);
    let worktree_base = tempfile::tempdir().expect("tempdir");
    let worktree_path = path_str(&worktree_base.path().join("existing"));

    create_worktree(
        path_str(repo.path()),
        "feature/existing".to_string(),
        worktree_path.clone(),
        "main".to_string(),
        true,
    )
    .unwrap();

    assert_eq!(current_branch(worktree_path).unwrap(), "feature/existing");
}

#[test]
fn rejects_missing_existing_branch_for_reused_worktree() {
    let repo = init_repo();
    let worktree_base = tempfile::tempdir().expect("tempdir");
    let worktree_path = path_str(&worktree_base.path().join("missing"));

    let error = create_worktree(
        path_str(repo.path()),
        "feature/missing".to_string(),
        worktree_path,
        "main".to_string(),
        true,
    )
    .unwrap_err();

    assert!(matches!(error.kind, GitErrorKind::BranchNotFound));
}

#[test]
fn removes_worktree_metadata_when_checkout_directory_is_missing() {
    let repo = init_repo();
    let worktree_base = tempfile::tempdir().expect("tempdir");
    let worktree_path = path_str(&worktree_base.path().join("feature-missing-dir"));

    create_worktree(
        path_str(repo.path()),
        "feature/missing-dir".to_string(),
        worktree_path.clone(),
        "main".to_string(),
        false,
    )
    .unwrap();
    std::fs::remove_dir_all(&worktree_path).expect("remove checkout dir");

    remove_worktree(path_str(repo.path()), worktree_path, true).unwrap();

    let worktrees = list_worktrees(path_str(repo.path())).unwrap();
    assert!(!worktrees
        .iter()
        .any(|entry| entry.branch == "feature/missing-dir"));
}

#[test]
fn removes_missing_worktree_without_status_preflight() {
    let repo = init_repo();
    let worktree_base = tempfile::tempdir().expect("tempdir");
    let worktree_path = worktree_base.path().join("feature-missing-dir");
    let worktree_path_string = path_str(&worktree_path);

    create_worktree(
        path_str(repo.path()),
        "feature/missing-dir".to_string(),
        worktree_path_string.clone(),
        "main".to_string(),
        false,
    )
    .unwrap();
    std::fs::remove_dir_all(&worktree_path).expect("remove checkout dir");

    remove_worktree(path_str(repo.path()), worktree_path_string, false).unwrap();

    let worktrees = list_worktrees(path_str(repo.path())).unwrap();
    assert!(!worktrees
        .iter()
        .any(|entry| entry.branch == "feature/missing-dir"));
}

#[test]
fn rejects_duplicate_branch() {
    let repo = init_repo();
    run_git(repo.path(), &["branch", "feature"]);
    let worktree_base = tempfile::tempdir().expect("tempdir");
    let worktree_path = path_str(&worktree_base.path().join("dupe"));
    let error = create_worktree(
        path_str(repo.path()),
        "feature".to_string(),
        worktree_path,
        "main".to_string(),
        false,
    )
    .unwrap_err();
    assert!(matches!(error.kind, GitErrorKind::BranchAlreadyExists));
}

#[test]
fn creates_worktree_from_remote_tracking_branch() {
    let repo = init_repo();
    run_git(
        repo.path(),
        &["remote", "add", "origin", "https://example.com/repo.git"],
    );
    run_git(
        repo.path(),
        &["update-ref", "refs/remotes/origin/feature", "HEAD"],
    );

    let worktree_base = tempfile::tempdir().expect("tempdir");
    let worktree_path = path_str(&worktree_base.path().join("from-remote"));
    create_worktree(
        path_str(repo.path()),
        "local-feature".to_string(),
        worktree_path,
        "origin/feature".to_string(),
        false,
    )
    .unwrap();

    assert!(branch_exists(path_str(repo.path()), "local-feature".to_string()).unwrap());
    let repo_handle = Repository::open(repo.path()).unwrap();
    let config = repo_handle.config().unwrap();
    assert_eq!(
        config.get_string("branch.local-feature.remote").unwrap(),
        "origin"
    );
    assert_eq!(
        config.get_string("branch.local-feature.merge").unwrap(),
        "refs/heads/feature"
    );
}

#[test]
fn rolls_back_branch_when_worktree_fails() {
    let repo = init_repo();
    let worktree_base = tempfile::tempdir().expect("tempdir");
    let blocked = worktree_base.path().join("blocked");
    std::fs::create_dir_all(&blocked).expect("create blocker dir");
    std::fs::write(blocked.join("busy.txt"), "x").expect("write blocker");
    let worktree_path = path_str(&blocked);

    let error = create_worktree(
        path_str(repo.path()),
        "feature".to_string(),
        worktree_path.clone(),
        "main".to_string(),
        false,
    )
    .unwrap_err();
    assert!(!matches!(error.kind, GitErrorKind::BranchAlreadyExists));
    assert!(!branch_exists(path_str(repo.path()), "feature".to_string()).unwrap());

    std::fs::remove_dir_all(&worktree_path).expect("remove blocker dir");
    create_worktree(
        path_str(repo.path()),
        "feature".to_string(),
        worktree_path,
        "main".to_string(),
        false,
    )
    .unwrap();
    assert!(branch_exists(path_str(repo.path()), "feature".to_string()).unwrap());
}

#[test]
fn creates_same_basename_worktrees_under_different_parents() {
    let repo = init_repo();
    let parent_a = tempfile::tempdir().expect("tempdir");
    let parent_b = tempfile::tempdir().expect("tempdir");
    let path_a = path_str(&parent_a.path().join("shared"));
    let path_b = path_str(&parent_b.path().join("shared"));

    create_worktree(
        path_str(repo.path()),
        "feature-a".to_string(),
        path_a.clone(),
        "main".to_string(),
        false,
    )
    .unwrap();
    create_worktree(
        path_str(repo.path()),
        "feature-b".to_string(),
        path_b.clone(),
        "main".to_string(),
        false,
    )
    .unwrap();

    assert!(Path::new(&path_a).join(".git").exists());
    assert!(Path::new(&path_b).join(".git").exists());

    let worktrees = list_worktrees(path_str(repo.path())).unwrap();
    let target_a = canonical(&path_a);
    let target_b = canonical(&path_b);
    assert!(worktrees
        .iter()
        .any(|entry| canonical(&entry.path) == target_a && entry.branch == "feature-a"));
    assert!(worktrees
        .iter()
        .any(|entry| canonical(&entry.path) == target_b && entry.branch == "feature-b"));
}
