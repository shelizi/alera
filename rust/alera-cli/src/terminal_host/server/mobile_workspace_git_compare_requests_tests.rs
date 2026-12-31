use super::*;

#[test]
fn mobile_git_compare_returns_changed_files_and_rejects_unreachable_commits() {
    let directory = tempfile::tempdir().unwrap();
    let repo = git2::Repository::init(directory.path()).unwrap();
    let signature = git2::Signature::now("Mobile Test", "mobile@test.invalid").unwrap();
    let file = Path::new("notes.txt");
    std::fs::write(directory.path().join(file), "before\n").unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(file).unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let first = repo
        .commit(Some("HEAD"), &signature, &signature, "first", &tree, &[])
        .unwrap();
    drop(tree);
    std::fs::write(directory.path().join(file), "after\n").unwrap();
    std::fs::write(directory.path().join("extra.txt"), "new\n").unwrap();
    index.add_path(file).unwrap();
    index.add_path(Path::new("extra.txt")).unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let previous = repo.find_commit(first).unwrap();
    let second = repo
        .commit(
            Some("HEAD"),
            &signature,
            &signature,
            "second",
            &tree,
            &[&previous],
        )
        .unwrap();
    let root = dunce::canonicalize(directory.path()).unwrap();
    let changed =
        workspace_git_compare(&root, Some(&first.to_string()), &second.to_string()).unwrap();
    let files = changed["items"].as_array().unwrap();
    assert_eq!(files.len(), 2);
    assert!(
        files
            .iter()
            .any(|file| file["relativePath"] == "notes.txt" && file["status"] == "modified")
    );
    assert!(
        files
            .iter()
            .any(|file| file["relativePath"] == "extra.txt" && file["status"] == "added")
    );
    assert_eq!(changed["truncated"], false);
    let first_changes = workspace_git_compare(&root, None, &first.to_string()).unwrap();
    assert_eq!(first_changes["items"][0]["status"], "added");
    let reversed =
        workspace_git_compare(&root, Some(&second.to_string()), &first.to_string()).unwrap();
    assert!(
        reversed["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|file| file["status"] == "deleted")
    );

    let patch = workspace_git_revision_patch(
        &root,
        Some(&first.to_string()),
        &second.to_string(),
        "notes.txt",
    )
    .unwrap();
    assert!(patch["patch"].as_str().unwrap().contains("-before"));
    assert!(patch["patch"].as_str().unwrap().contains("+after"));
    assert_eq!(patch["truncated"], false);
    let root_patch =
        workspace_git_revision_patch(&root, None, &first.to_string(), "notes.txt").unwrap();
    assert!(root_patch["patch"].as_str().unwrap().contains("+before"));
    assert!(
        workspace_git_revision_patch(
            &root,
            Some(&first.to_string()),
            &second.to_string(),
            "../notes.txt"
        )
        .is_err()
    );
    assert!(
        workspace_git_revision_patch(
            &root,
            Some(&first.to_string()),
            &second.to_string(),
            ".git/config"
        )
        .is_err()
    );
    assert!(
        workspace_git_revision_patch(
            &root,
            Some(&first.to_string()),
            &second.to_string(),
            "notes*.txt"
        )
        .is_err()
    );

    let unattached = repo
        .commit(None, &signature, &signature, "unreachable", &tree, &[])
        .unwrap();
    assert!(
        workspace_git_compare(&root, Some(&unattached.to_string()), &second.to_string())
            .is_err()
    );
    assert!(
        workspace_git_compare(&root, Some("refs/heads/main"), &second.to_string()).is_err()
    );
    assert!(workspace_git_compare(&root, Some(&first.to_string()), "deadbeef").is_err());
    assert!(
        workspace_git_revision_patch(
            &root,
            Some(&unattached.to_string()),
            &second.to_string(),
            "notes.txt"
        )
        .is_err()
    );
}
