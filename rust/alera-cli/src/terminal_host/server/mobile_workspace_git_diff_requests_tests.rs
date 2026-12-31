use super::*;

#[test]
fn mobile_git_full_context_is_opt_in_bounded_and_exact_path_scoped() {
    assert!(!mobile_git_full_context(&json!({})).unwrap());
    assert!(mobile_git_full_context(&json!({"fullContext": true})).unwrap());
    assert!(mobile_git_full_context(&json!({"fullContext": 1000000})).is_err());

    let directory = tempfile::tempdir().unwrap();
    let repo = git2::Repository::init(directory.path()).unwrap();
    let signature = git2::Signature::now("Mobile Test", "mobile@test.invalid").unwrap();
    let root = dunce::canonicalize(directory.path()).unwrap();
    let path = Path::new("notes.txt");
    let before = format!(
        "FIRST\n{}before\n{}LAST\n",
        "context\n".repeat(12),
        "tail\n".repeat(12)
    );
    let after = before.replace("before", "after");
    std::fs::write(root.join(path), &before).unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(path).unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let first = repo
        .commit(Some("HEAD"), &signature, &signature, "first", &tree, &[])
        .unwrap();
    drop(tree);
    std::fs::write(root.join(path), &after).unwrap();

    let normal = workspace_git_patch(&root, "notes.txt").unwrap();
    assert_eq!(normal["fullContext"], false);
    assert!(!normal["patch"].as_str().unwrap().contains(" FIRST"));
    let full = workspace_git_patch_with_context(&root, "notes.txt", true).unwrap();
    assert_eq!(full["fullContext"], true);
    assert_eq!(full["truncated"], false);
    let text = full["patch"].as_str().unwrap();
    assert!(text.contains(" FIRST") && text.contains(" LAST"));
    assert!(text.contains("-before") && text.contains("+after"));
    assert!(workspace_git_patch_with_context(&root, "../outside.txt", true).is_err());
    assert!(workspace_git_patch_with_context(&root, ".git/config", true).is_err());

    index.add_path(path).unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let parent = repo.find_commit(first).unwrap();
    let second = repo
        .commit(
            Some("HEAD"),
            &signature,
            &signature,
            "second",
            &tree,
            &[&parent],
        )
        .unwrap();
    let revision = workspace_git_revision_patch_with_context(
        &root,
        Some(&first.to_string()),
        &second.to_string(),
        "notes.txt",
        true,
    )
    .unwrap();
    assert_eq!(revision["fullContext"], true);
    assert!(revision["patch"].as_str().unwrap().contains(" FIRST"));
    assert!(revision["patch"].as_str().unwrap().contains(" LAST"));

    // Expanding the context never increases the existing output budget.
    std::fs::write(
        root.join(path),
        format!("{}changed\n", "large context line\n".repeat(40000)),
    )
    .unwrap();
    let bounded = workspace_git_patch_with_context(&root, "notes.txt", true).unwrap();
    assert_eq!(bounded["truncated"], true);
    assert!(bounded["patch"].as_str().unwrap().len() <= MAX_MOBILE_GIT_DIFF_BYTES);
}

#[test]
fn mobile_git_diff_areas_keep_staged_unstaged_and_untracked_separate() {
    use super::{workspace_git_patch_scoped, MobileGitDiffArea};
    use MobileGitDiffArea::{Staged, Unstaged, Untracked};
    assert_eq!(MobileGitDiffArea::from_payload(&json!({})).unwrap(), None);
    assert_eq!(
        MobileGitDiffArea::from_payload(&json!({"area":"staged"})).unwrap(),
        Some(Staged)
    );
    assert!(MobileGitDiffArea::from_payload(&json!({"area":"all"})).is_err());
    assert!(MobileGitDiffArea::from_payload(&json!({"area":null})).is_err());
    let directory = tempfile::tempdir().unwrap();
    let root = dunce::canonicalize(directory.path()).unwrap();
    let repo = git2::Repository::init(&root).unwrap();
    let path = Path::new("change.txt");
    std::fs::write(root.join(path), "head version\n").unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(path).unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let signature = git2::Signature::now("Test", "test@example.com").unwrap();
    repo.commit(Some("HEAD"), &signature, &signature, "initial", &tree, &[])
        .unwrap();
    std::fs::write(root.join(path), "staged version\n").unwrap();
    index.add_path(path).unwrap();
    index.write().unwrap();
    std::fs::write(root.join(path), "worktree version\n").unwrap();
    std::fs::write(root.join("new.txt"), "untracked version\n").unwrap();
    let staged = workspace_git_patch_scoped(&root, "change.txt", false, Some(Staged)).unwrap();
    assert_eq!(staged["area"], "staged");
    let patch = staged["patch"].as_str().unwrap();
    assert!(patch.contains("-head version") && patch.contains("+staged version"));
    assert!(!patch.contains("worktree version"));
    let unstaged = workspace_git_patch_scoped(&root, "change.txt", true, Some(Unstaged)).unwrap();
    assert_eq!(unstaged["area"], "unstaged");
    let patch = unstaged["patch"].as_str().unwrap();
    assert!(patch.contains("-staged version") && patch.contains("+worktree version"));
    assert!(!patch.contains("head version"));
    let untracked = workspace_git_patch_scoped(&root, "new.txt", false, Some(Untracked)).unwrap();
    assert_eq!(untracked["area"], "untracked");
    assert!(untracked["patch"]
        .as_str()
        .unwrap()
        .contains("+untracked version"));
    assert_eq!(
        workspace_git_patch_scoped(&root, "change.txt", false, Some(Untracked)).unwrap()["patch"],
        ""
    );
    assert_eq!(
        workspace_git_patch_scoped(&root, "new.txt", false, Some(Unstaged)).unwrap()["patch"],
        ""
    );
    assert!(workspace_git_patch_scoped(&root, ".git/config", false, Some(Staged)).is_err());
    std::fs::create_dir(root.join("nested")).unwrap();
    std::fs::write(root.join("nested/private.txt"), "other file\n").unwrap();
    let directory_patch = workspace_git_patch_scoped(&root, "nested", false, Some(Untracked));
    assert!(directory_patch.is_err() || directory_patch.unwrap()["patch"] == "");
    let status = workspace_git_status(&root).unwrap();
    assert!(status["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["relativePath"] == "new.txt" && item["untracked"] == true));
}

#[test]
fn workspace_git_patch_is_scoped_to_one_tracked_file() {
    let directory = tempfile::tempdir().unwrap();
    let repo = git2::Repository::init(directory.path()).unwrap();
    let relative = Path::new("change.txt");
    std::fs::write(directory.path().join(relative), "before\n").unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(relative).unwrap();
    index.write().unwrap();
    let tree_id = index.write_tree().unwrap();
    let tree = repo.find_tree(tree_id).unwrap();
    let signature = git2::Signature::now("Test", "test@example.com").unwrap();
    repo.commit(Some("HEAD"), &signature, &signature, "initial", &tree, &[])
        .unwrap();
    std::fs::write(directory.path().join(relative), "after\n").unwrap();
    let root = dunce::canonicalize(directory.path()).unwrap();
    let result = workspace_git_patch(&root, "change.txt").unwrap();
    assert!(result["patch"].as_str().unwrap().contains("+after"));
    assert!(!result["truncated"].as_bool().unwrap());
    assert_eq!(result["relativePath"], "change.txt");
    assert!(workspace_git_patch(&root, "../outside.txt").is_err());
    assert!(workspace_git_patch(&root, ".git/config").is_err());
}
