use super::*;

#[tokio::test]
async fn mobile_git_status_root_candidates_use_path_only_and_preserve_active_filter() {
    use alera_core::runtime::{
        RuntimeStore, Workspace, WorkspaceKind, WorkspaceStatus, LOCAL_HOST_ID,
    };
    let directory = tempfile::tempdir().unwrap();
    let store = RuntimeStore::open_for_test(&directory.path().join("runtime"))
        .await
        .unwrap();
    let root = directory.path().join("repository");
    std::fs::create_dir(&root).unwrap();
    let root = dunce::canonicalize(&root).unwrap();
    let head = {
        let repo = git2::Repository::init(&root).unwrap();
        std::fs::write(root.join("tracked.txt"), "original\n").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(Path::new("tracked.txt")).unwrap();
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let signature = git2::Signature::now("Test", "test@example.invalid").unwrap();
        let head = repo
            .commit(
                Some("refs/heads/main"),
                &signature,
                &signature,
                "initial",
                &tree,
                &[],
            )
            .unwrap();
        repo.set_head("refs/heads/main").unwrap();
        head.to_string()
    };
    std::fs::write(root.join("tracked.txt"), "modified\n").unwrap();
    std::fs::write(root.join("new.txt"), "untracked\n").unwrap();
    let root_path = root.to_string_lossy().into_owned();
    let now = chrono::Utc::now();
    let removed = directory.path().join("removed");
    std::fs::create_dir(&removed).unwrap();
    git2::Repository::init(&removed).unwrap();
    let removed_path = removed.to_string_lossy().into_owned();
    for i in 0..99 {
        let id = format!("ws-{i:03}");
        let path = match i {
            0 => root_path.clone(),
            98 => removed_path.clone(),
            _ => directory
                .path()
                .join(format!("other-{i:03}"))
                .to_string_lossy()
                .into_owned(),
        };
        store
            .upsert_workspace(Workspace {
                id: id.clone(),
                instance_id: format!("instance-{id}"),
                host_id: LOCAL_HOST_ID.into(),
                project_id: "project".into(),
                name: id,
                branch: (i == 0).then(|| "main".into()),
                path,
                created_at: now,
                updated_at: now,
                kind: WorkspaceKind::Linked,
                status: if i == 98 {
                    WorkspaceStatus::Removed
                } else {
                    WorkspaceStatus::Active
                },
                source_branch: None,
                reuses_existing_branch: false,
                is_pinned: false,
                tag_ids: vec![],
                tag_names: vec![],
                section_id: None,
                parent_workspace_id: None,
                child_count: 0,
                archived_at: None,
            })
            .await
            .unwrap();
    }
    let mut legacy = super::known_workspace_paths(&store).await.unwrap();
    legacy.sort_unstable();
    assert_eq!(legacy.len(), 98);
    assert_eq!(
        store.git_status_root_candidates(&root_path).await.unwrap(),
        vec![root_path.clone()]
    );
    for candidate in [
        &removed_path,
        &format!("{root_path}/nested"),
        &root_path.to_ascii_uppercase(),
    ] {
        if candidate == &root_path {
            continue;
        }
        let mut paths = store.git_status_root_candidates(candidate).await.unwrap();
        paths.sort_unstable();
        assert_eq!(paths, legacy);
    }
    assert!(!legacy.contains(&removed_path));
    let full = super::read_mobile_workspace_git_status(&store, &json!({"workspaceId": "ws-000"}))
        .await
        .unwrap();
    assert_eq!(full["items"], workspace_git_status(&root).unwrap()["items"]);
    assert!(full["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["relativePath"] == "new.txt" && row["untracked"] == true));
    assert!(
        super::read_mobile_workspace_git_status(&store, &json!({"workspaceId": "ws-098"}))
            .await
            .is_err()
    );
    // A client with room for a longer list gets all of it. Others keep
    // the default, also right after such a read.
    for i in 0..230 {
        std::fs::write(root.join(format!("many-{i:03}.txt")), "x").unwrap();
    }
    let long = super::read_mobile_workspace_git_status(
        &store,
        &json!({"workspaceId": "ws-000", "maxItems": 5000}),
    )
    .await
    .unwrap();
    assert!(long["items"].as_array().unwrap().len() > 230);
    assert_eq!(long["truncated"], false);
    let short = super::read_mobile_workspace_git_status(
        &store,
        &json!({"workspaceId": "ws-000", "statusScope": "preview"}),
    )
    .await
    .unwrap();
    assert!(short["items"].as_array().unwrap().len() <= 200);
    let short = super::read_mobile_workspace_git_status(&store, &json!({"workspaceId": "ws-000"}))
        .await
        .unwrap();
    assert_eq!(short["items"].as_array().unwrap().len(), 200);
    assert_eq!(short["truncated"], true);
    for bad in [json!(0), json!(5001), json!("9")] {
        assert!(super::read_mobile_workspace_git_status(
            &store,
            &json!({"workspaceId": "ws-000", "maxItems": bad})
        )
        .await
        .is_err());
    }
    assert!(super::read_mobile_workspace_git_status(
        &store,
        &json!({"workspaceId": "ws-000", "maxItems": 300, "listDeltaV1": true})
    )
    .await
    .is_err());
    for i in 0..230 {
        std::fs::remove_file(root.join(format!("many-{i:03}.txt"))).unwrap();
    }
    // Run the real handlers, not just the root selection helper. A
    // removed workspace must not become readable through any new route.
    for workspace_id in ["ws-000", "ws-098"] {
        let diff_request = json!({"workspaceId": workspace_id, "relativePath": "tracked.txt"});
        let history_request = json!({"workspaceId": workspace_id, "limit": 10});
        let comparison_request = json!({"workspaceId": workspace_id, "targetCommit": head});
        let revision_request = json!({"workspaceId": workspace_id, "targetCommit": head, "relativePath": "tracked.txt"});
        let file_history_request =
            json!({"workspaceId": workspace_id, "relativePath": "tracked.txt", "limit": 10});
        let branch_compare_request =
            json!({"workspaceId": workspace_id, "relativePath": "tracked.txt", "mode": "branches"});
        let blame_request = json!({"workspaceId": workspace_id, "relativePath": "tracked.txt", "mode": "lines", "version": "head"});
        let branch_request = json!({"workspaceId": workspace_id});
        let results = [
            super::read_mobile_workspace_diff(&store, &diff_request).await,
            super::read_mobile_workspace_git_history(&store, &history_request).await,
            super::read_mobile_workspace_git_comparison(&store, &comparison_request).await,
            super::read_mobile_workspace_git_revision_patch(&store, &revision_request).await,
            super::mobile_workspace_git_file_history::read(&store, &file_history_request).await,
            super::mobile_workspace_git_file_compare::read(&store, &branch_compare_request).await,
            super::mobile_workspace_git_blame::read(&store, &blame_request).await,
            super::mobile_workspace_git_branches::handle(
                &store,
                MobileWorkspaceFileOperation::WorkspaceGitBranchList,
                &branch_request,
            )
            .await,
        ];
        if workspace_id == "ws-098" {
            assert!(results.iter().all(|result| result.is_err()));
            continue;
        }
        let [diff, history, comparison, revision, file_history, branch_compare, blame, branches] =
            results.map(|result| result.unwrap());
        assert_eq!(diff, workspace_git_patch(&root, "tracked.txt").unwrap());
        assert_eq!(
            history["commits"],
            workspace_git_history(&root, 10).unwrap()["commits"]
        );
        assert_eq!(
            comparison,
            workspace_git_compare(&root, None, &head).unwrap()
        );
        assert_eq!(
            revision,
            workspace_git_revision_patch(&root, None, &head, "tracked.txt").unwrap()
        );
        assert_eq!(file_history["commits"][0]["id"], head);
        assert_eq!(branch_compare["currentBranch"], "main");
        assert_eq!(blame["lines"][0]["commitId"], head);
        let main = branches["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["name"] == "main")
            .unwrap();
        assert_eq!(main["workspaceId"], "ws-000");
        assert_eq!(main["protected"], true);
    }
    let mut old_time = std::time::Duration::ZERO;
    let mut new_time = std::time::Duration::ZERO;
    for round in 0..5 {
        for exact in [round % 2 == 0, round % 2 != 0] {
            let start = std::time::Instant::now();
            if exact {
                assert_eq!(
                    store.git_status_root_candidates(&root_path).await.unwrap(),
                    vec![root_path.clone()]
                );
                new_time += start.elapsed();
            } else {
                assert_eq!(
                    super::known_workspace_paths(&store).await.unwrap().len(),
                    98
                );
                old_time += start.elapsed();
            }
        }
    }
    eprintln!(
        "Git status root catalog (98 active registrations, 5 rounds): legacy {:?}, path-only {:?}",
        old_time / 5,
        new_time / 5
    );
}

#[test]
fn workspace_git_status_index_preview_skips_worktree_and_untracked_scan() {
    let directory = tempfile::tempdir().unwrap();
    let root = dunce::canonicalize(directory.path()).unwrap();
    let repo = git2::Repository::init(&root).unwrap();
    let mut index = repo.index().unwrap();
    for name in ["staged.txt", "mixed.txt", "unstaged.txt", "deleted.txt"] {
        std::fs::write(root.join(name), "original\n").unwrap();
        index.add_path(Path::new(name)).unwrap();
    }
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let signature = git2::Signature::now("Test", "test@example.invalid").unwrap();
    repo.commit(Some("HEAD"), &signature, &signature, "initial", &tree, &[])
        .unwrap();
    for name in ["staged.txt", "mixed.txt"] {
        std::fs::write(root.join(name), "staged\n").unwrap();
        index.add_path(Path::new(name)).unwrap();
    }
    std::fs::remove_file(root.join("deleted.txt")).unwrap();
    index.remove_path(Path::new("deleted.txt")).unwrap();
    index.write().unwrap();
    std::fs::write(root.join("mixed.txt"), "worktree edit\n").unwrap();
    std::fs::write(root.join("unstaged.txt"), "worktree edit\n").unwrap();
    for folder in 0..25 {
        let nested = root.join(format!("zz-untracked/{folder:02}"));
        std::fs::create_dir_all(&nested).unwrap();
        for file in 0..40 {
            std::fs::write(nested.join(format!("{file:02}.txt")), "untracked\n").unwrap();
        }
    }
    let start = std::time::Instant::now();
    let preview = super::workspace_git_status_index_preview(&repo).unwrap();
    let preview_time = start.elapsed();
    let items = preview["items"].as_array().unwrap();
    assert_eq!(
        items
            .iter()
            .map(|item| item["relativePath"].as_str().unwrap())
            .collect::<Vec<_>>(),
        vec!["deleted.txt", "mixed.txt", "staged.txt"]
    );
    assert!(items.iter().all(|item| item["staged"] == true
        && item["unstaged"] == false
        && item["untracked"] == false));
    assert_eq!(preview["truncated"], false);
    let start = std::time::Instant::now();
    let full = workspace_git_status(&root).unwrap();
    let full_time = start.elapsed();
    let items = full["items"].as_array().unwrap();
    assert_eq!(full["truncated"], true);
    assert!(items.iter().any(|item| item["relativePath"] == "mixed.txt"
        && item["staged"] == true
        && item["unstaged"] == true));
    assert!(items
        .iter()
        .any(|item| item["relativePath"] == "unstaged.txt" && item["unstaged"] == true));
    assert!(items.iter().any(|item| item["untracked"] == true));
    eprintln!(
        "Git status first paint, 1000 untracked files: index {:?}, full {:?}",
        preview_time, full_time
    );
}

#[test]
fn workspace_git_status_reports_tracked_and_untracked_changes() {
    let directory = tempfile::tempdir().unwrap();
    let repo = git2::Repository::init(directory.path()).unwrap();
    let path = Path::new("tracked.txt");
    std::fs::write(directory.path().join(path), "old\n").unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(path).unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let signature = git2::Signature::now("Test", "test@example.com").unwrap();
    repo.commit(Some("HEAD"), &signature, &signature, "init", &tree, &[])
        .unwrap();
    std::fs::write(directory.path().join(path), "new\n").unwrap();
    std::fs::write(directory.path().join("added.txt"), "new file\n").unwrap();
    let root = dunce::canonicalize(directory.path()).unwrap();
    let result = workspace_git_status(&root).unwrap();
    let items = result["items"].as_array().unwrap();
    assert!(items
        .iter()
        .any(|item| { item["relativePath"] == "tracked.txt" && item["status"] == "modified" }));
    assert!(items
        .iter()
        .any(|item| { item["relativePath"] == "added.txt" && item["status"] == "added" }));
    assert_eq!(result["truncated"], false);
}
