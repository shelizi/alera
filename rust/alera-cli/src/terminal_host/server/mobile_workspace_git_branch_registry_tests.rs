use super::*;
use alera_core::runtime::{WorkspaceKind, LOCAL_HOST_ID};

#[tokio::test]
async fn mobile_branch_registry_projection_preserves_full_catalog_and_protection() {
    let directory = tempfile::tempdir().unwrap();
    let store = RuntimeStore::open_for_test(&directory.path().join("runtime")).await.unwrap();
    let root = directory.path().join("repository");
    std::fs::create_dir(&root).unwrap();
    let root = dunce::canonicalize(&root).unwrap();
    let root_path = root.to_string_lossy().into_owned();
    {
        let repo = Repository::init(&root).unwrap();
        let mut builder = repo.treebuilder(None).unwrap();
        builder.insert("tracked.txt", repo.blob(b"original\n").unwrap(), 0o100644).unwrap();
        let tree = repo.find_tree(builder.write().unwrap()).unwrap();
        let signature = git2::Signature::now("Test", "test@example.invalid").unwrap();
        let oid = repo.commit(Some("refs/heads/main"), &signature, &signature, "initial", &tree, &[]).unwrap();
        repo.set_head("refs/heads/main").unwrap();
        let commit = repo.find_commit(oid).unwrap();
        for name in ["duplicate", "archived", "source-only", "single", "foreign", "removed"] {
            repo.branch(name, &commit, false).unwrap();
        }
    }
    let now = chrono::Utc::now();
    for i in 0..100 {
        let id = format!("ws-{i:03}");
        let path = if i == 0 { root_path.clone() } else {
            directory.path().join(format!("other-{i:03}")).to_string_lossy().into_owned()
        };
        store.upsert_workspace(Workspace {
            id: id.clone(), instance_id: format!("instance-{id}"), host_id: LOCAL_HOST_ID.into(),
            project_id: (if i == 99 { "other-project" } else { "project" }).into(),
            name: id,
            branch: match i {
                0 => Some("main".into()),
                1 | 2 => Some("duplicate".into()),
                3 => Some("archived".into()),
                5 => Some("single".into()),
                7 => Some(String::new()),
                98 => Some("removed".into()),
                99 => Some("foreign".into()),
                _ => None,
            },
            path, created_at: now, updated_at: now,
            kind: WorkspaceKind::Linked,
            status: if i == 98 { WorkspaceStatus::Removed } else { WorkspaceStatus::Active },
            source_branch: (i == 4).then(|| "source-only".into()),
            reuses_existing_branch: false, is_pinned: false,
            tag_ids: vec![], tag_names: vec![], section_id: None, parent_workspace_id: None,
            child_count: 0, archived_at: (i == 3).then_some(now),
        }).await.unwrap();
    }
    let full = store.list_workspaces("project").await.unwrap();
    let narrow = store.list_git_read_workspaces("project").await.unwrap();
    assert_eq!(full.len(), 98);
    assert_eq!(full.len(), narrow.len());
    for (full, narrow) in full.iter().zip(&narrow) {
        assert_eq!(full.id, narrow.id);
        assert_eq!(full.instance_id, narrow.instance_id);
        assert_eq!(full.project_id, narrow.project_id);
        assert_eq!(full.name, narrow.name);
        assert_eq!(full.path, narrow.path);
        assert_eq!(full.branch, narrow.branch);
        assert_eq!(full.source_branch, narrow.source_branch);
        assert_eq!(full.status, narrow.status);
        assert_eq!(full.archived_at.is_some(), narrow.archived);
        assert_eq!(store.find_git_read_workspace(&full.id).await.unwrap().as_ref(), Some(narrow));
    }
    assert!(store.find_git_read_workspace("missing").await.unwrap().is_none());
    assert_eq!(store.find_git_read_workspace("ws-098").await.unwrap().unwrap().status, WorkspaceStatus::Removed);
    assert!(store.find_git_read_workspace("ws-007").await.unwrap().unwrap().branch.is_none());

    let result = handle(&store, MobileWorkspaceFileOperation::WorkspaceGitBranchList,
        &json!({"workspaceId": "ws-000"})).await.unwrap();
    let registered = full.iter().flat_map(|w| [w.branch.clone(), w.source_branch.clone()])
        .flatten().collect::<HashSet<_>>();
    let mut expected = catalog(&Repository::open(&root).unwrap(), &registered).unwrap();
    expected["workspaceId"] = json!("ws-000");
    expected["projectId"] = json!("project");
    expected["instanceId"] = json!("instance-ws-000");
    expected["remoteActions"] = json!(true);
    append_workspace_targets(&mut expected, full.iter()
        .filter(|w| w.status == WorkspaceStatus::Active && w.archived_at.is_none())
        .filter_map(|w| Some((w.branch.as_deref()?, w.id.as_str(), w.name.as_str()))));
    assert_eq!(result, expected);
    for (name, protected, target) in [
        ("main", true, Some("ws-000")),
        ("duplicate", true, None),
        ("archived", true, None),
        ("source-only", true, None),
        ("single", true, Some("ws-005")),
        ("foreign", false, None),
        ("removed", false, None),
    ] {
        let row = result["items"].as_array().unwrap().iter().find(|row| row["name"] == name).unwrap();
        assert_eq!(row["protected"], protected, "{name}");
        assert_eq!(row["workspaceId"].as_str(), target, "{name}");
    }
    for id in ["ws-003", "ws-098", "missing"] {
        assert!(handle(&store, MobileWorkspaceFileOperation::WorkspaceGitBranchList,
            &json!({"workspaceId": id})).await.is_err());
    }
    let mut old_identity = std::time::Duration::ZERO;
    let mut new_identity = std::time::Duration::ZERO;
    let mut old_catalog = std::time::Duration::ZERO;
    let mut new_catalog = std::time::Duration::ZERO;
    for round in 0..5 {
        for narrow in [round % 2 == 0, round % 2 != 0] {
            let start = std::time::Instant::now();
            if narrow {
                assert_eq!(store.find_git_read_workspace("ws-000").await.unwrap().unwrap().path, root_path);
                new_identity += start.elapsed();
            } else {
                assert_eq!(store.find_workspace("ws-000").await.unwrap().unwrap().path, root_path);
                old_identity += start.elapsed();
            }
            let start = std::time::Instant::now();
            if narrow {
                assert_eq!(store.find_git_read_workspace("ws-000").await.unwrap().unwrap().id, "ws-000");
                assert_eq!(store.list_git_read_workspaces("project").await.unwrap().len(), 98);
                assert_eq!(store.find_git_read_workspace("ws-000").await.unwrap().unwrap().id, "ws-000");
                new_catalog += start.elapsed();
            } else {
                assert_eq!(store.find_workspace("ws-000").await.unwrap().unwrap().id, "ws-000");
                assert_eq!(store.list_workspaces("project").await.unwrap().len(), 98);
                assert_eq!(store.find_workspace("ws-000").await.unwrap().unwrap().id, "ws-000");
                old_catalog += start.elapsed();
            }
        }
    }
    eprintln!("Git selected workspace identity (5 rounds): legacy {:?}, narrow {:?}", old_identity / 5, new_identity / 5);
    eprintln!("Git branch registry reads (98 active project registrations, 5 rounds): legacy {:?}, narrow {:?}", old_catalog / 5, new_catalog / 5);
    // Recycled identity and changed branch must be seen on the next read.
    let mut selected = store.find_workspace("ws-000").await.unwrap().unwrap();
    selected.instance_id = "recycled-instance".into();
    store.upsert_workspace(selected.clone()).await.unwrap();
    let refreshed = handle(&store, MobileWorkspaceFileOperation::WorkspaceGitBranchList,
        &json!({"workspaceId": "ws-000"})).await.unwrap();
    assert_eq!(refreshed["instanceId"], "recycled-instance");
    selected.branch = Some("single".into());
    store.upsert_workspace(selected).await.unwrap();
    assert!(handle(&store, MobileWorkspaceFileOperation::WorkspaceGitBranchList,
        &json!({"workspaceId": "ws-000"})).await.is_err());
}
