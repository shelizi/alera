use super::*;

#[path = "../../../../test_support/git_stage_discard_contract.rs"]
mod shared_stage_discard_contract;

#[test]
fn mobile_git_stage_is_exact_file_and_unstage_preserves_working_copy() {
    let directory = tempfile::tempdir().unwrap();
    let repo = git2::Repository::init(directory.path()).unwrap();
    let path = Path::new("tracked.txt");
    std::fs::write(directory.path().join(path), b"old\n").unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(path).unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let author = git2::Signature::now("Mobile Test", "mobile@test.invalid").unwrap();
    repo.commit(Some("HEAD"), &author, &author, "init", &tree, &[])
        .unwrap();
    std::fs::write(directory.path().join(path), b"edited\n").unwrap();
    let root = dunce::canonicalize(directory.path()).unwrap();

    mutate_mobile_git_stage(&root, "tracked.txt", true).unwrap();
    let staged = git2::Repository::open(&root).unwrap();
    assert!(staged
        .status_file(path)
        .unwrap()
        .contains(git2::Status::INDEX_MODIFIED));
    mutate_mobile_git_stage(&root, "tracked.txt", false).unwrap();
    let unstaged = git2::Repository::open(&root).unwrap();
    let status = unstaged.status_file(path).unwrap();
    assert!(status.contains(git2::Status::WT_MODIFIED));
    assert!(!status.contains(git2::Status::INDEX_MODIFIED));
    assert_eq!(
        std::fs::read(directory.path().join(path)).unwrap(),
        b"edited\n"
    );

    std::fs::write(directory.path().join("new.txt"), b"new\n").unwrap();
    mutate_mobile_git_stage(&root, "new.txt", true).unwrap();
    mutate_mobile_git_stage(&root, "new.txt", false).unwrap();
    assert!(directory.path().join("new.txt").exists());
    assert!(git2::Repository::open(&root)
        .unwrap()
        .index()
        .unwrap()
        .get_path(Path::new("new.txt"), 0)
        .is_none());

    assert!(mutate_mobile_git_stage(&root, "../outside.txt", true).is_err());
    assert!(mutate_mobile_git_stage(&root, ".git/config", true).is_err());
    assert!(mutate_mobile_git_stage(&root, "untracked-directory", true).is_err());
}

#[test]
fn batch_stage_writes_once_and_preserves_worktree_on_unstage() {
    let dir = tempfile::tempdir().unwrap();
    let root = dunce::canonicalize(dir.path()).unwrap();
    let repo = git2::Repository::init(&root).unwrap();
    for path in ["a.txt", "b.txt"] {
        std::fs::write(root.join(path), "initial\n").unwrap();
    }
    let mut index = repo.index().unwrap();
    for path in ["a.txt", "b.txt"] {
        index.add_path(Path::new(path)).unwrap();
    }
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let sig = git2::Signature::now("Test", "test@example.invalid").unwrap();
    repo.commit(Some("HEAD"), &sig, &sig, "initial", &tree, &[])
        .unwrap();
    for path in ["a.txt", "b.txt"] {
        std::fs::write(root.join(path), "edited\n").unwrap();
    }
    let original = repo.head().unwrap().peel_to_tree().unwrap().id();
    let paths = vec!["a.txt".to_owned(), "b.txt".to_owned()];
    assert!(super::mutate_mobile_git_stage_batch(
        &root,
        &["a.txt".into(), "../outside".into()],
        true
    )
    .is_err());
    let fresh_repo = git2::Repository::open(&root).unwrap();
    let mut fresh = fresh_repo.index().unwrap();
    assert_eq!(fresh.write_tree().unwrap(), original);
    super::mutate_mobile_git_stage_batch(&root, &paths, true).unwrap();
    let changed = alera_core::git::staged_commit_snapshot(&root).unwrap();
    assert_eq!(changed.staged_files, 2);
    super::mutate_mobile_git_stage_batch(&root, &paths, false).unwrap();
    assert_eq!(
        alera_core::git::staged_commit_snapshot(&root)
            .unwrap()
            .staged_files,
        0
    );
    assert_eq!(
        std::fs::read_to_string(root.join("a.txt")).unwrap(),
        "edited\n"
    );
    assert_eq!(
        std::fs::read_to_string(root.join("b.txt")).unwrap(),
        "edited\n"
    );
}

#[test]
fn mobile_git_batch_unstage_reuses_head_tree_and_preserves_mixed_worktree() {
    let directory = tempfile::tempdir().unwrap();
    let root = dunce::canonicalize(directory.path()).unwrap();
    let repo = git2::Repository::init(&root).unwrap();
    let mut index = repo.index().unwrap();
    for i in 0..256 {
        let name = format!("file-{i:03}.txt");
        std::fs::write(root.join(&name), "initial\n").unwrap();
        index.add_path(Path::new(&name)).unwrap();
    }
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let signature = git2::Signature::now("Test", "test@example.invalid").unwrap();
    repo.commit(Some("HEAD"), &signature, &signature, "initial", &tree, &[])
        .unwrap();
    let initial_tree = tree.id();
    let mut paths = Vec::new();
    for i in 0..120 {
        let name = format!("file-{i:03}.txt");
        std::fs::write(root.join(&name), "staged\n").unwrap();
        index.add_path(Path::new(&name)).unwrap();
        paths.push(name);
    }
    std::fs::remove_file(root.join("file-120.txt")).unwrap();
    index.remove_path(Path::new("file-120.txt")).unwrap();
    paths.push("file-120.txt".into());
    std::fs::write(root.join("new.txt"), "new\n").unwrap();
    index.add_path(Path::new("new.txt")).unwrap();
    paths.push("new.txt".into());
    index.write().unwrap();
    let staged_tree = index.write_tree().unwrap();
    std::fs::write(root.join("file-000.txt"), "worktree only\n").unwrap();
    let observed = git2::Repository::open(&root).unwrap();
    let start = std::time::Instant::now();
    let individual = paths
        .iter()
        .map(|path| observed.status_file(Path::new(path)).unwrap())
        .collect::<Vec<_>>();
    let individual_time = start.elapsed();
    let start = std::time::Instant::now();
    let batched = super::mobile_git_stage_statuses(&observed, &paths).unwrap();
    let batch_time = start.elapsed();
    assert_eq!(batched, individual);
    eprintln!(
        "Git selected status: {} paths, individual {:?}, batch {:?}",
        paths.len(),
        individual_time,
        batch_time
    );
    let mut invalid = paths.clone();
    invalid.push("file-255.txt".into());
    assert!(super::mutate_mobile_git_stage_batch(&root, &invalid, false).is_err());
    let fresh = git2::Repository::open(&root).unwrap();
    assert_eq!(fresh.index().unwrap().write_tree().unwrap(), staged_tree);
    super::mutate_mobile_git_stage_batch(&root, &paths, false).unwrap();
    let fresh = git2::Repository::open(&root).unwrap();
    assert_eq!(fresh.index().unwrap().write_tree().unwrap(), initial_tree);
    assert_eq!(
        std::fs::read_to_string(root.join("file-000.txt")).unwrap(),
        "worktree only\n"
    );
    assert_eq!(
        std::fs::read_to_string(root.join("file-119.txt")).unwrap(),
        "staged\n"
    );
    assert!(!root.join("file-120.txt").exists());
    assert_eq!(
        std::fs::read_to_string(root.join("new.txt")).unwrap(),
        "new\n"
    );
    let status = workspace_git_status(&root).unwrap();
    let rows = status["items"].as_array().unwrap();
    assert_eq!(rows.len(), paths.len());
    assert!(rows
        .iter()
        .all(|row| row["staged"] == false && row["unstaged"] == true));
    assert_eq!(status["truncated"], false);
    eprintln!(
        "Batch unstage: {} changed paths, {} HEAD tree entries; one shared baseline",
        paths.len(),
        256
    );

    let unborn_dir = tempfile::tempdir().unwrap();
    let unborn_root = dunce::canonicalize(unborn_dir.path()).unwrap();
    let unborn = git2::Repository::init(&unborn_root).unwrap();
    let mut index = unborn.index().unwrap();
    for name in ["a.txt", "b.txt"] {
        std::fs::write(unborn_root.join(name), "new\n").unwrap();
        index.add_path(Path::new(name)).unwrap();
    }
    index.write().unwrap();
    super::mutate_mobile_git_stage_batch(&unborn_root, &["a.txt".into(), "b.txt".into()], false)
        .unwrap();
    assert!(git2::Repository::open(&unborn_root)
        .unwrap()
        .index()
        .unwrap()
        .is_empty());
    assert!(unborn_root.join("a.txt").is_file() && unborn_root.join("b.txt").is_file());
}

#[test]
fn mobile_git_batch_status_matches_literal_paths_and_rejects_invalid_selection() {
    let directory = tempfile::tempdir().unwrap();
    let root = dunce::canonicalize(directory.path()).unwrap();
    let repo = git2::Repository::init(&root).unwrap();
    std::fs::create_dir(root.join("nested")).unwrap();
    std::fs::write(root.join(".gitignore"), "ignored.txt\n").unwrap();
    for name in ["nested/[literal].txt", "nested/l.txt", "clean.txt"] {
        std::fs::write(root.join(name), "initial\n").unwrap();
    }
    let mut index = repo.index().unwrap();
    for name in [
        ".gitignore",
        "nested/[literal].txt",
        "nested/l.txt",
        "clean.txt",
    ] {
        index.add_path(Path::new(name)).unwrap();
    }
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let signature = git2::Signature::now("Test", "test@example.invalid").unwrap();
    repo.commit(Some("HEAD"), &signature, &signature, "initial", &tree, &[])
        .unwrap();
    let original_tree = tree.id();
    std::fs::write(root.join("nested/[literal].txt"), "literal change\n").unwrap();
    std::fs::write(root.join("nested/l.txt"), "unselected change\n").unwrap();
    std::fs::write(root.join("nested/new.txt"), "new\n").unwrap();
    std::fs::write(root.join("ignored.txt"), "ignored\n").unwrap();
    let paths = vec!["nested/[literal].txt".into(), "nested/new.txt".into()];
    let expected = paths
        .iter()
        .map(|name: &String| repo.status_file(Path::new(name)).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        super::mobile_git_stage_statuses(&repo, &paths).unwrap(),
        expected
    );
    for invalid in [
        "nested",
        "clean.txt",
        "ignored.txt",
        "missing.txt",
        "../outside.txt",
        ".git/config",
        "nested/[literal].txt",
        "bad\0name",
    ] {
        let selected = vec![paths[0].clone(), invalid.into()];
        assert!(
            super::mutate_mobile_git_stage_batch(&root, &selected, true).is_err(),
            "accepted {invalid:?}"
        );
        let fresh = git2::Repository::open(&root).unwrap();
        assert_eq!(fresh.index().unwrap().write_tree().unwrap(), original_tree);
    }
    super::mutate_mobile_git_stage_batch(&root, &paths, true).unwrap();
    let fresh = git2::Repository::open(&root).unwrap();
    assert!(fresh
        .status_file(Path::new(&paths[0]))
        .unwrap()
        .contains(git2::Status::INDEX_MODIFIED));
    assert!(fresh
        .status_file(Path::new(&paths[1]))
        .unwrap()
        .contains(git2::Status::INDEX_NEW));
    let unselected = fresh.status_file(Path::new("nested/l.txt")).unwrap();
    assert!(unselected.contains(git2::Status::WT_MODIFIED));
    assert!(!unselected.contains(git2::Status::INDEX_MODIFIED));
}

#[test]
fn reviewed_staged_patch_excludes_worktree_edits_and_rejects_stale_or_directory_paths() {
    let directory = tempfile::tempdir().unwrap();
    let repo = git2::Repository::init(directory.path()).unwrap();
    let path = Path::new("tracked.txt");
    std::fs::write(directory.path().join(path), "initial\n").unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(path).unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let signature = git2::Signature::now("Test", "test@example.invalid").unwrap();
    repo.commit(Some("HEAD"), &signature, &signature, "init", &tree, &[])
        .unwrap();
    let root = dunce::canonicalize(directory.path()).unwrap();
    std::fs::write(root.join(path), "staged version\n").unwrap();
    mutate_mobile_git_stage(&root, "tracked.txt", true).unwrap();
    let preview = alera_core::git::staged_commit_snapshot(&root).unwrap();
    std::fs::write(root.join(path), "working-only secret\n").unwrap();
    let read = |path: &str| {
        workspace_reviewed_staged_patch(
            &root,
            &preview.branch,
            &preview.head_oid,
            &preview.index_tree_oid,
            path,
        )
    };
    let patch = read("tracked.txt").unwrap();
    assert!(patch["patch"].as_str().unwrap().contains("+staged version"));
    assert!(!patch["patch"]
        .as_str()
        .unwrap()
        .contains("working-only secret"));
    assert!(read(".git/config").is_err());
    assert!(read("../tracked.txt").is_err());
    assert!(read("missing.txt").is_err());
    mutate_mobile_git_stage(&root, "tracked.txt", true).unwrap();
    assert!(read("tracked.txt").is_err());
}

#[test]
fn shared_stage_unstage_contract_preserves_worktree_and_ignored_files() {
    use shared_stage_discard_contract as contract;

    contract::run_stage_unstage_batch_contract(|root, paths, stage| {
        mutate_mobile_git_stage_batch(root, paths, stage).unwrap();
    });
}

#[test]
fn shared_single_file_stage_unstage_contract_preserves_worktree_and_ignored_files() {
    use shared_stage_discard_contract as contract;

    contract::run_stage_unstage_single_contract(|root, relative_path, stage| {
        mutate_mobile_git_stage(root, relative_path, stage).unwrap();
    });
}

#[test]
fn shared_unborn_stage_unstage_contract_preserves_new_files() {
    use shared_stage_discard_contract as contract;

    contract::run_unborn_stage_unstage_contract(|root, relative_path, stage| {
        mutate_mobile_git_stage(root, relative_path, stage).unwrap();
    });
}

#[test]
fn shared_rename_autocrlf_submodule_and_conflict_contracts() {
    use shared_stage_discard_contract as contract;

    contract::run_rename_contract(|root, paths, stage| {
        mutate_mobile_git_stage_batch(root, paths, stage).unwrap();
    });
    contract::run_autocrlf_contract(|root, relative_path, stage| {
        mutate_mobile_git_stage(root, relative_path, stage).unwrap();
    });
    contract::run_submodule_unstage_contract(|root, relative_path| {
        mutate_mobile_git_stage(root, relative_path, false).unwrap();
    });
    contract::run_conflict_unstage_contract(|root, relative_path| {
        mutate_mobile_git_stage(root, relative_path, false).is_ok()
    });
}
