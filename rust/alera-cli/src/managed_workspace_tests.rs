use std::path::Path;
use std::process::Command as StdCommand;

use alera_core::git as core_git;
use alera_core::runtime::{
    Project, ProjectKind, RuntimeStore, Workspace, WorkspaceKind, WorkspaceStatus, LOCAL_HOST_ID,
};
use chrono::Utc;

use crate::managed_workspace::{
    create_managed_workspace, slugify, switch_managed_workspace_branch, switch_observed_managed_workspace_branch, workspace_folder_slug, ObservedWorkspaceBranch,
    ManagedWorkspaceCreateRequest, ManagedWorkspaceSwitchBranchRequest,
};
#[test]
fn slugify_matches_workspace_path_segments() {
    assert_eq!(slugify("Feature/Coverage").unwrap(), "feature-coverage");
    assert_eq!(slugify("  Fix UI  State  ").unwrap(), "fix-ui-state");
    assert!(slugify("///").is_err());
}

#[tokio::test]
async fn create_managed_workspace_rejects_existing_id_before_worktree_create() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    std::fs::create_dir(&repo).unwrap();
    init_git_repo(&repo);

    let store = RuntimeStore::open_for_test(&dir.path().join("runtime"))
        .await
        .unwrap();
    let now = Utc::now();
    store
        .upsert_project(Project {
            id: "project-1".to_string(),
            name: "Project".to_string(),
            repo_path: repo.to_string_lossy().into_owned(),
            created_at: now,
            updated_at: now,
            kind: ProjectKind::GitRepository,
        })
        .await
        .unwrap();
    store
        .upsert_workspace(Workspace {
            id: "workspace-1".to_string(),
            instance_id: "instance-1".to_string(),
            host_id: LOCAL_HOST_ID.to_string(),
            project_id: "project-1".to_string(),
            name: "Main".to_string(),
            branch: Some("main".to_string()),
            path: repo.to_string_lossy().into_owned(),
            created_at: now,
            updated_at: now,
            kind: WorkspaceKind::Main,
            status: WorkspaceStatus::Active,
            source_branch: None,
            reuses_existing_branch: false,
            is_pinned: false,
            tag_ids: Vec::new(),
            tag_names: Vec::new(),
            parent_workspace_id: None,
            section_id: None,
            child_count: 0,
            archived_at: None,
        })
        .await
        .unwrap();

    let worktree_path = dir.path().join("workspaces").join("feature-collide");
    let result = create_managed_workspace(
        &store,
        ManagedWorkspaceCreateRequest {
            id: Some("workspace-1".to_string()),
            project_id: "project-1".to_string(),
            name: Some("feature/collide".to_string()),
            branch: "feature/collide".to_string(),
            source_branch: Some("main".to_string()),
            source_commit_oid: None,
            reviewed_existing_branch: None,
            reuse_existing_branch: false,
            workspace_root: None,
            path: Some(worktree_path.to_string_lossy().into_owned()),
            parent_workspace_id: None,
            defer_setup: false,
            skip_setup: false,
            setup_script_directory: None,
        },
    )
    .await;

    let error = result.unwrap_err().to_string();
    assert!(error.contains("workspace-1"));
    assert!(!worktree_path.exists());
    let existing = store.find_workspace("workspace-1").await.unwrap().unwrap();
    assert_eq!(existing.kind, WorkspaceKind::Main);
    assert_eq!(existing.path, repo.to_string_lossy());
}

#[tokio::test]
async fn create_managed_workspace_rejects_missing_parent_before_worktree_create() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    std::fs::create_dir(&repo).unwrap();
    init_git_repo(&repo);
    let store = RuntimeStore::open_for_test(&dir.path().join("runtime"))
        .await
        .unwrap();
    let now = Utc::now();
    store
        .upsert_project(Project {
            id: "project-1".to_string(),
            name: "Project".to_string(),
            repo_path: repo.to_string_lossy().into_owned(),
            created_at: now,
            updated_at: now,
            kind: ProjectKind::GitRepository,
        })
        .await
        .unwrap();
    let worktree_path = dir.path().join("workspaces").join("feature-child");

    let result = create_managed_workspace(
        &store,
        ManagedWorkspaceCreateRequest {
            id: Some("workspace-child".to_string()),
            project_id: "project-1".to_string(),
            name: Some("feature/child".to_string()),
            branch: "feature/child".to_string(),
            source_branch: Some("main".to_string()),
            source_commit_oid: None,
            reviewed_existing_branch: None,
            reuse_existing_branch: false,
            workspace_root: None,
            path: Some(worktree_path.to_string_lossy().into_owned()),
            parent_workspace_id: Some("missing-parent".to_string()),
            defer_setup: false,
            skip_setup: false,
            setup_script_directory: None,
        },
    )
    .await;

    assert!(result.unwrap_err().to_string().contains("missing-parent"));
    assert!(!worktree_path.exists());
    assert!(store
        .find_workspace("workspace-child")
        .await
        .unwrap()
        .is_none());
}

#[tokio::test]
async fn create_managed_workspace_returns_the_linked_parent() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    std::fs::create_dir(&repo).unwrap();
    init_git_repo(&repo);
    let store = RuntimeStore::open_for_test(&dir.path().join("runtime"))
        .await
        .unwrap();
    let now = Utc::now();
    store
        .upsert_project(Project {
            id: "project-1".to_string(),
            name: "Project".to_string(),
            repo_path: repo.to_string_lossy().into_owned(),
            created_at: now,
            updated_at: now,
            kind: ProjectKind::GitRepository,
        })
        .await
        .unwrap();
    store
        .upsert_workspace(Workspace {
            id: "parent".to_string(),
            instance_id: "parent-instance".to_string(),
            host_id: LOCAL_HOST_ID.to_string(),
            project_id: "project-1".to_string(),
            name: "Parent".to_string(),
            branch: Some("main".to_string()),
            path: repo.to_string_lossy().into_owned(),
            created_at: now,
            updated_at: now,
            kind: WorkspaceKind::Main,
            status: WorkspaceStatus::Active,
            source_branch: None,
            reuses_existing_branch: false,
            is_pinned: false,
            tag_ids: Vec::new(),
            tag_names: Vec::new(),
            parent_workspace_id: None,
            section_id: None,
            child_count: 0,
            archived_at: None,
        })
        .await
        .unwrap();
    let worktree_path = dir.path().join("workspaces").join("feature-child");

    let result = create_managed_workspace(
        &store,
        ManagedWorkspaceCreateRequest {
            id: Some("child".to_string()),
            project_id: "project-1".to_string(),
            name: Some("feature/child".to_string()),
            branch: "feature/child".to_string(),
            source_branch: Some("main".to_string()),
            source_commit_oid: None,
            reviewed_existing_branch: None,
            reuse_existing_branch: false,
            workspace_root: None,
            path: Some(worktree_path.to_string_lossy().into_owned()),
            parent_workspace_id: Some("parent".to_string()),
            defer_setup: false,
            skip_setup: false,
            setup_script_directory: None,
        },
    )
    .await
    .unwrap();

    assert_eq!(
        result.workspace.parent_workspace_id.as_deref(),
        Some("parent")
    );
}

#[tokio::test]

async fn create_managed_workspace_succeeds_when_source_branch_refresh_fails() {
    let dir = tempfile::tempdir().unwrap();
    let remote_bare = dir.path().join("bare.git");
    run_git(dir.path(), &["init", "--bare", "bare.git"]);

    let repo = dir.path().join("repo");
    std::fs::create_dir(&repo).unwrap();
    init_git_repo(&repo);
    run_git(
        &repo,
        &["remote", "add", "origin", remote_bare.to_str().unwrap()],
    );
    run_git(&repo, &["push", "-u", "origin", "main"]);
    run_git(&remote_bare, &["symbolic-ref", "HEAD", "refs/heads/main"]);

    let other = dir.path().join("other");
    run_git(
        dir.path(),
        &[
            "clone",
            "-b",
            "main",
            remote_bare.to_str().unwrap(),
            "other",
        ],
    );
    run_git(&other, &["config", "user.email", "other@example.com"]);
    run_git(&other, &["config", "user.name", "Other"]);
    std::fs::write(other.join("remote.txt"), "from remote\n").unwrap();
    run_git(&other, &["add", "remote.txt"]);
    run_git(&other, &["commit", "-m", "remote commit"]);
    run_git(&other, &["push", "origin", "main"]);

    std::fs::write(repo.join("local.txt"), "from local\n").unwrap();
    run_git(&repo, &["add", "local.txt"]);
    run_git(&repo, &["commit", "-m", "local commit"]);

    let store = seed_project(dir.path(), &repo).await;
    let worktree_path = dir.path().join("workspaces").join("feature-diverged");
    let result = create_managed_workspace(
        &store,
        ManagedWorkspaceCreateRequest {
            id: Some("workspace-diverged".to_string()),
            project_id: "project-1".to_string(),
            name: Some("feature/diverged".to_string()),
            branch: "feature/diverged".to_string(),
            source_branch: Some("main".to_string()),
            source_commit_oid: None,
            reviewed_existing_branch: None,
            reuse_existing_branch: false,
            workspace_root: None,
            path: Some(worktree_path.to_string_lossy().into_owned()),
            parent_workspace_id: None,
            defer_setup: true,
            skip_setup: true,
            setup_script_directory: None,
        },
    )
    .await
    .unwrap();

    assert_eq!(result.workspace.branch.as_deref(), Some("feature/diverged"));
    assert!(worktree_path.join("local.txt").exists());
}

#[tokio::test]
async fn switch_managed_workspace_branch_updates_checkout_and_runtime_metadata() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    std::fs::create_dir(&repo).unwrap();
    init_git_repo(&repo);
    run_git(&repo, &["branch", "feature/existing"]);
    let store = seed_project(dir.path(), &repo).await;
    let worktree_path = dir.path().join("workspaces").join("feature-current");
    let created = create_managed_workspace(
        &store,
        ManagedWorkspaceCreateRequest {
            id: Some("workspace-switch".to_string()),
            project_id: "project-1".to_string(),
            name: Some("feature/current".to_string()),
            branch: "feature/current".to_string(),
            source_branch: Some("main".to_string()),
            source_commit_oid: None,
            reviewed_existing_branch: None,
            reuse_existing_branch: false,
            workspace_root: None,
            path: Some(worktree_path.to_string_lossy().into_owned()),
            parent_workspace_id: None,
            defer_setup: true,
            skip_setup: true,
            setup_script_directory: None,
        },
    )
    .await
    .unwrap();
    assert!(!created.workspace.reuses_existing_branch);
    let observed = ObservedWorkspaceBranch {
        expected_project_id: created.workspace.project_id.clone(),
        expected_path: created.workspace.path.clone(),
        expected_branch: "feature/current".into(),
    };
    let request = || ManagedWorkspaceSwitchBranchRequest {
        id:created.workspace.id.clone(), branch:"feature/existing".into(),
    };
    let mut stale = observed.clone();
    stale.expected_branch = "main".into();
    assert!(switch_observed_managed_workspace_branch(&store, request(), Some(&stale)).await.is_err());
    stale = observed.clone();
    stale.expected_project_id = "other".into();
    assert!(switch_observed_managed_workspace_branch(&store, request(), Some(&stale)).await.is_err());
    stale = observed.clone();
    stale.expected_path = repo.to_string_lossy().into_owned();
    assert!(switch_observed_managed_workspace_branch(&store, request(), Some(&stale)).await.is_err());
    assert_eq!(core_git::current_branch(&created.workspace.path).unwrap(), "feature/current");
    store.set_workspace_archived(&created.workspace.id,true).await.unwrap();
    assert!(switch_observed_managed_workspace_branch(&store, request(), Some(&observed)).await.is_err());
    store.set_workspace_archived(&created.workspace.id,false).await.unwrap();
    run_git(&worktree_path,&["checkout","feature/existing"]);
    assert!(switch_observed_managed_workspace_branch(&store, request(), Some(&observed)).await.is_err());
    run_git(&worktree_path,&["checkout","feature/current"]);

    let switched = switch_observed_managed_workspace_branch(
        &store,
        ManagedWorkspaceSwitchBranchRequest {
            id: created.workspace.id.clone(),
            branch: "feature/existing".to_string(),
        },
        Some(&observed),
    )
    .await
    .unwrap();
    assert!(switch_observed_managed_workspace_branch(&store, request(), Some(&observed)).await.is_err());
    assert_eq!(switch_managed_workspace_branch(&store,request()).await.unwrap().id, switched.id);

    assert_eq!(switched.branch.as_deref(), Some("feature/existing"));
    assert!(switched.source_branch.is_none());
    assert!(switched.reuses_existing_branch);
    assert_eq!(
        core_git::current_branch(&switched.path).unwrap(),
        "feature/existing"
    );
    let persisted = store
        .find_workspace(&switched.id)
        .await
        .unwrap()
        .expect("persisted workspace");
    assert_eq!(persisted.branch.as_deref(), Some("feature/existing"));
    assert!(persisted.reuses_existing_branch);
}

async fn seed_project(root: &Path, repo: &Path) -> RuntimeStore {
    let store = RuntimeStore::open_for_test(&root.join("runtime")).await.unwrap();
    let now = Utc::now();
    store
        .upsert_project(Project {
            id: "project-1".to_string(),
            name: "Project".to_string(),
            repo_path: repo.to_string_lossy().into_owned(),
            created_at: now,
            updated_at: now,
            kind: ProjectKind::GitRepository,
        })
        .await
        .unwrap();
    store
}

fn init_git_repo(repo: &Path) {
    run_git(repo, &["init"]);
    run_git(repo, &["config", "user.email", "test@example.com"]);
    run_git(repo, &["config", "user.name", "Test"]);
    std::fs::write(repo.join("README.md"), "hello\n").unwrap();
    run_git(repo, &["add", "README.md"]);
    run_git(repo, &["commit", "-m", "initial"]);
    run_git(repo, &["branch", "-M", "main"]);
}

// Test fixture: it runs from a console, so the console-window suppression in
// `alera_core::child_process` does not apply.
#[allow(clippy::disallowed_methods)]
fn run_git(repo: &Path, args: &[&str]) {
    let output = StdCommand::new("git")
        .args(args)
        .current_dir(repo)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {} failed\nstdout:\n{}\nstderr:\n{}",
        args.join(" "),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[tokio::test]
async fn create_managed_workspace_at_exact_commit_does_not_move_main() {
    let dir = tempfile::tempdir().unwrap();
    let repo_path = dir.path().join("repo");
    std::fs::create_dir(&repo_path).unwrap();
    init_git_repo(&repo_path);
    let repo = git2::Repository::open(&repo_path).unwrap();
    let earlier = repo.head().unwrap().target().unwrap();
    std::fs::write(repo_path.join("new.txt"), "later").unwrap();
    run_git(&repo_path, &["add", "new.txt"]);
    run_git(&repo_path, &["commit", "-m", "later"]);
    let latest = repo.head().unwrap().target().unwrap();
    let store = seed_project(dir.path(), &repo_path).await;
    let worktree = dir.path().join("workspaces").join("exact");
    let request = |commit: String, branch: &str, path: &std::path::Path| ManagedWorkspaceCreateRequest {
        id: None,
        project_id: "project-1".into(),
        name: None,
        branch: branch.into(),
        source_branch: None,
        source_commit_oid: Some(commit),
        reviewed_existing_branch: None,
        reuse_existing_branch: false,
        workspace_root: None,
        path: Some(path.to_string_lossy().into_owned()),
        parent_workspace_id: None,
        defer_setup: true,
        skip_setup: true,
        setup_script_directory: None,
    };
    let invalid_path = dir.path().join("invalid");
    assert!(create_managed_workspace(&store, request("HEAD".into(), "bad", &invalid_path)).await.is_err());
    assert!(!invalid_path.exists());
    let result = create_managed_workspace(&store, request(earlier.to_string(), "from/exact", &worktree)).await.unwrap();
    assert_eq!(result.workspace.branch.as_deref(), Some("from/exact"));
    assert!(!result.workspace.reuses_existing_branch);
    let linked = git2::Repository::open(&worktree).unwrap();
    assert_eq!(linked.head().unwrap().target(), Some(earlier));
    assert_eq!(repo.head().unwrap().target(), Some(latest));
    assert!(!worktree.join("new.txt").exists());
    assert!(repo_path.join("new.txt").exists());
    assert!(create_managed_workspace(&store, request(earlier.to_string(), "from/exact", &dir.path().join("duplicate"))).await.is_err());
}

#[tokio::test]
async fn reviewed_existing_branch_worktree_preserves_current_checkout() {
    use crate::managed_workspace::ReviewedExistingBranch;

    let dir = tempfile::tempdir().unwrap();
    let repo_path = dir.path().join("repo");
    std::fs::create_dir(&repo_path).unwrap();
    init_git_repo(&repo_path);
    let repo = git2::Repository::open(&repo_path).unwrap();
    let target = repo.head().unwrap().target().unwrap();
    run_git(&repo_path, &["branch", "topic"]);
    std::fs::write(repo_path.join("main.txt"), "main only").unwrap();
    run_git(&repo_path, &["add", "main.txt"]);
    run_git(&repo_path, &["commit", "-m", "main advances"]);
    let head = repo.head().unwrap().target().unwrap();
    let store = seed_project(dir.path(), &repo_path).await;
    let now = Utc::now();
    store.upsert_workspace(Workspace {
        id: "review-source".into(),
        instance_id: "review-instance".into(),
        host_id: LOCAL_HOST_ID.into(),
        project_id: "project-1".into(),
        name: "Main".into(),
        branch: Some("main".into()),
        path: repo_path.to_string_lossy().into_owned(),
        created_at: now,
        updated_at: now,
        kind: WorkspaceKind::Main,
        status: WorkspaceStatus::Active,
        source_branch: None,
        reuses_existing_branch: false,
        is_pinned: false,
        tag_ids: Vec::new(),
        tag_names: Vec::new(),
        parent_workspace_id: None,
        section_id: None,
        child_count: 0,
        archived_at: None,
    }).await.unwrap();

    let worktree = dir.path().join("workspaces").join("topic");
    let request = |instance: &str, reviewed_head: git2::Oid, reviewed_target: git2::Oid| ManagedWorkspaceCreateRequest {
        id: None,
        project_id: "project-1".into(),
        name: None,
        branch: "topic".into(),
        source_branch: None,
        source_commit_oid: None,
        reviewed_existing_branch: Some(ReviewedExistingBranch {
            workspace_id: "review-source".into(),
            instance_id: instance.into(),
            current_branch: "main".into(),
            head_oid: reviewed_head.to_string(),
            target_oid: reviewed_target.to_string(),
            remote_source: None,
        }),
        reuse_existing_branch: true,
        workspace_root: None,
        path: Some(worktree.to_string_lossy().into_owned()),
        parent_workspace_id: None,
        defer_setup: true,
        skip_setup: true,
        setup_script_directory: None,
    };
    for invalid in [
        request("replaced", head, target),
        request("review-instance", target, target),
        request("review-instance", head, head),
    ] {
        assert!(create_managed_workspace(&store, invalid).await.is_err());
        assert!(!worktree.exists());
    }
    let external = dir.path().join("external");
    run_git(&repo_path, &["worktree", "add", external.to_str().unwrap(), "topic"]);
    assert!(create_managed_workspace(&store, request("review-instance", head, target)).await.is_err());
    assert!(!worktree.exists());
    run_git(&repo_path, &["worktree", "remove", external.to_str().unwrap()]);

    std::fs::write(repo_path.join("pending.txt"), "keep this").unwrap();
    let result = create_managed_workspace(&store, request("review-instance", head, target)).await.unwrap();
    assert_eq!(result.workspace.branch.as_deref(), Some("topic"));
    assert!(result.workspace.reuses_existing_branch);
    assert!(result.workspace.source_branch.is_none());
    let linked = git2::Repository::open(&worktree).unwrap();
    assert_eq!(linked.head().unwrap().name().ok(), Some("refs/heads/topic"));
    assert_eq!(linked.head().unwrap().target(), Some(target));
    assert_eq!(repo.head().unwrap().name().ok(), Some("refs/heads/main"));
    assert_eq!(repo.head().unwrap().target(), Some(head));
    assert_eq!(std::fs::read_to_string(repo_path.join("pending.txt")).unwrap(), "keep this");
    assert!(!worktree.join("main.txt").exists());
    assert!(create_managed_workspace(&store, request("review-instance", head, target)).await.is_err());
}

#[tokio::test]
async fn reviewed_remote_branch_worktree_creates_exact_tracking_branch_without_fetch() {
    use crate::managed_workspace::ReviewedExistingBranch;
    let dir = tempfile::tempdir().unwrap();
    let repo_path = dir.path().join("repo");
    std::fs::create_dir(&repo_path).unwrap();
    init_git_repo(&repo_path);
    let repo = git2::Repository::open(&repo_path).unwrap();
    let target = repo.head().unwrap().target().unwrap();
    // The remote is deliberately unavailable: reviewed creation never fetches.
    run_git(&repo_path, &["remote", "add", "origin", "../missing-remote"]);
    repo.reference("refs/remotes/origin/topic", target, false, "test remote").unwrap();
    repo.reference_symbolic("refs/remotes/origin/HEAD", "refs/remotes/origin/topic", false, "test symbolic").unwrap();
    std::fs::write(repo_path.join("main.txt"), "main only").unwrap();
    run_git(&repo_path, &["add", "main.txt"]);
    run_git(&repo_path, &["commit", "-m", "main advances"]);
    let head = repo.head().unwrap().target().unwrap();
    // A local ref with the same short name must not be selected.
    run_git(&repo_path, &["branch", "origin/topic"]);
    let store = seed_project(dir.path(), &repo_path).await;
    let now = Utc::now();
    store.upsert_workspace(Workspace {
        id: "remote-source".into(),
        instance_id: "remote-instance".into(),
        host_id: LOCAL_HOST_ID.into(),
        project_id: "project-1".into(),
        name: "Main".into(),
        branch: Some("main".into()),
        path: repo_path.to_string_lossy().into_owned(),
        created_at: now,
        updated_at: now,
        kind: WorkspaceKind::Main,
        status: WorkspaceStatus::Active,
        source_branch: None,
        reuses_existing_branch: false,
        is_pinned: false,
        tag_ids: Vec::new(),
        tag_names: Vec::new(),
        parent_workspace_id: None,
        section_id: None,
        child_count: 0,
        archived_at: None,
    }).await.unwrap();
    let worktree = dir.path().join("workspaces").join("tracking");
    let request = |instance: &str, source: &str, dest: &str, reviewed_oid: git2::Oid| ManagedWorkspaceCreateRequest {
        id: None,
        project_id: "project-1".into(),
        name: None,
        branch: dest.into(),
        source_branch: Some(source.into()),
        source_commit_oid: None,
        reviewed_existing_branch: Some(ReviewedExistingBranch {
            workspace_id: "remote-source".into(),
            instance_id: instance.into(),
            current_branch: "main".into(),
            head_oid: head.to_string(),
            target_oid: reviewed_oid.to_string(),
            remote_source: Some(source.into()),
        }),
        reuse_existing_branch: false,
        workspace_root: None,
        path: Some(worktree.to_string_lossy().into_owned()),
        parent_workspace_id: None,
        defer_setup: true,
        skip_setup: true,
        setup_script_directory: None,
    };
    for invalid in [
        request("replaced", "origin/topic", "local/topic", target),
        request("remote-instance", "origin/topic", "local/topic", head),
        request("remote-instance", "origin/HEAD", "local/topic", target),
        request("remote-instance", "origin/topic", "main", target),
    ] {
        assert!(create_managed_workspace(&store, invalid).await.is_err());
        assert!(!worktree.exists());
        assert!(repo.find_branch("local/topic", git2::BranchType::Local).is_err());
    }
    run_git(&repo_path, &["config", "--add", "remote.origin.fetch", "^refs/heads/topic"]);
    assert!(create_managed_workspace(&store, request("remote-instance", "origin/topic", "local/topic", target)).await.is_err());
    assert!(!worktree.exists());
    assert!(repo.find_branch("local/topic", git2::BranchType::Local).is_err());
    run_git(&repo_path, &["config", "--unset-all", "remote.origin.fetch"]);
    run_git(&repo_path, &["config", "--add", "remote.origin.fetch", "+refs/heads/*:refs/remotes/origin/*"]);
    std::fs::write(repo_path.join("pending.txt"), "keep this").unwrap();
    let result = create_managed_workspace(&store, request("remote-instance", "origin/topic", "local/topic", target)).await.unwrap();
    assert_eq!(result.workspace.branch.as_deref(), Some("local/topic"));
    assert!(!result.workspace.reuses_existing_branch);
    assert_eq!(result.workspace.source_branch.as_deref(), Some("origin/topic"));
    let linked = git2::Repository::open(&worktree).unwrap();
    assert_eq!(linked.head().unwrap().name().ok(), Some("refs/heads/local/topic"));
    assert_eq!(linked.head().unwrap().target(), Some(target));
    assert_eq!(linked.find_branch("local/topic", git2::BranchType::Local).unwrap().upstream().unwrap().name().unwrap(), Some("origin/topic"));
    assert_eq!(repo.head().unwrap().name().ok(), Some("refs/heads/main"));
    assert_eq!(repo.head().unwrap().target(), Some(head));
    assert_eq!(repo.find_reference("refs/heads/origin/topic").unwrap().target(), Some(head));
    assert_eq!(std::fs::read_to_string(repo_path.join("pending.txt")).unwrap(), "keep this");
    assert!(!worktree.join("main.txt").exists());
    assert!(create_managed_workspace(&store, request("remote-instance", "origin/topic", "local/topic", target)).await.is_err());
}

#[test]
fn a_folder_of_a_name_in_another_script_stays_apart() {
    assert_eq!(
        workspace_folder_slug("feature/coverage").unwrap(),
        "feature-coverage"
    );
    let chinese = workspace_folder_slug("功能/登入").unwrap();
    assert!(chinese.starts_with("workspace-"), "{chinese}");
    let first = workspace_folder_slug("feature/中文").unwrap();
    let second = workspace_folder_slug("feature/日本").unwrap();
    assert!(first.starts_with("feature-"), "{first}");
    assert_ne!(first, second);
    assert!(workspace_folder_slug("///").is_err());
}
