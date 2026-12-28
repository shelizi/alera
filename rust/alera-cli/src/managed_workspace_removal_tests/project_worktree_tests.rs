//! What apps may remove: clean worktrees, also those a project keeps in its
//! own `.worktrees` folder, and never a branch.

use super::*;

/// Moves the worktree of the fixture and tells the runtime about it.
async fn place_worktree(fixture: &RemovalFixture, path: &Path) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    run_git(
        &fixture.repo,
        &[
            "worktree",
            "move",
            &fixture.worktree_path.to_string_lossy(),
            &path.to_string_lossy(),
        ],
    );
    record_path(fixture, path).await;
}

async fn record_path(fixture: &RemovalFixture, path: &Path) {
    let mut workspace = fixture.workspace_record().await.unwrap();
    workspace.path = path.to_string_lossy().into_owned();
    fixture.store.upsert_workspace(workspace).await.unwrap();
}

async fn refused(fixture: &RemovalFixture, reason: &str) {
    let error = fixture
        .remove_managed_workspace_with(None)
        .await
        .unwrap_err();
    assert!(format!("{error:#}").contains(reason), "{error:#}");
    assert!(fixture.workspace_record().await.is_some());
    assert!(fixture.branch_exists());
}

async fn blockers(fixture: &RemovalFixture) -> Vec<String> {
    measure_workspace_storage(&fixture.store, &fixture.workspace_id, Vec::new())
        .await
        .unwrap()
        .blockers
}

fn link_directory(target: &Path, link: &Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).unwrap();
    // A junction, which needs no privilege.
    #[cfg(windows)]
    {
        #[allow(clippy::disallowed_methods)]
        let output = StdCommand::new("cmd")
            .args(["/d", "/c", "mklink", "/J"])
            .args([link, target].map(|path| path.to_string_lossy().replace('/', "\\")))
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
    }
}

#[tokio::test]
async fn removes_a_clean_worktree_of_the_project_and_keeps_its_branch() {
    let fixture = RemovalFixture::new("own").await;
    let path = fixture.repo.join(".worktrees/own");
    place_worktree(&fixture, &path).await;
    assert_eq!(blockers(&fixture).await, Vec::<String>::new());

    fixture.remove_managed_workspace_with(None).await.unwrap();

    assert!(!path.exists());
    assert!(fixture.repo.join(".worktrees").exists());
    assert!(fixture.workspace_record().await.is_none());
    assert!(fixture.branch_exists());
}

#[tokio::test]
async fn forced_removal_of_a_project_worktree_stays_refused() {
    let fixture = RemovalFixture::new("forced").await;
    let path = fixture.repo.join(".worktrees/forced");
    place_worktree(&fixture, &path).await;
    let error = fixture.remove_managed_workspace().await.unwrap_err();
    assert!(error.to_string().contains("outside Alera-managed storage"));
    assert!(path.exists());
}

#[tokio::test]
async fn unsaved_files_are_counted_and_refused_but_ignored_ones_are_not() {
    let fixture = RemovalFixture::new("unsaved").await;
    let path = &fixture.worktree_path;
    std::fs::write(path.join("README.md"), "changed\n").unwrap();
    std::fs::create_dir(path.join("new")).unwrap();
    std::fs::write(path.join("new/one.txt"), "1").unwrap();
    std::fs::write(path.join("new/two.txt"), "2").unwrap();
    std::fs::write(path.join("ignored.log"), "log").unwrap();
    std::fs::write(fixture.repo.join(".git/info/exclude"), "*.log\n").unwrap();

    let reason = "Worktree has uncommitted or untracked files (3).";
    refused(&fixture, reason).await;
    assert!(blockers(&fixture).await[0].starts_with(reason));
    assert!(path.join("new/one.txt").exists());

    std::fs::remove_dir_all(path.join("new")).unwrap();
    run_git(path, &["checkout", "--", "README.md"]);
    assert_eq!(blockers(&fixture).await, Vec::<String>::new());
    fixture.remove_managed_workspace_with(None).await.unwrap();
    assert!(!path.exists() && fixture.branch_exists());
}

#[tokio::test]
async fn a_locked_worktree_is_refused() {
    let fixture = RemovalFixture::new("locked").await;
    let path = fixture.worktree_path.to_string_lossy().into_owned();
    run_git(&fixture.repo, &["worktree", "lock", &path]);
    refused(&fixture, "Worktree is locked by Git").await;
    assert_eq!(blockers(&fixture).await, ["Worktree is locked by Git"]);
    assert!(fixture.worktree_path.exists());
}

#[tokio::test]
async fn a_clean_worktree_with_submodules_can_be_removed() {
    let fixture = RemovalFixture::new("modules").await;
    let library = fixture._root.path().join("library");
    std::fs::create_dir(&library).unwrap();
    init_git_repo(&library);
    run_git(
        &fixture.worktree_path,
        &[
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "add",
            &library.to_string_lossy(),
            "library",
        ],
    );
    run_git(&fixture.worktree_path, &["commit", "-m", "add library"]);
    let inside = fixture.worktree_path.join("library/new.txt");
    std::fs::write(&inside, "new").unwrap();
    refused(&fixture, "uncommitted or untracked files (1)").await;
    std::fs::remove_file(inside).unwrap();

    fixture.remove_managed_workspace_with(None).await.unwrap();

    assert!(!fixture.worktree_path.exists());
    assert!(fixture.branch_exists());
}

#[tokio::test]
async fn the_main_checkout_is_refused_under_every_spelling() {
    let fixture = RemovalFixture::new("main-alias").await;
    std::fs::create_dir_all(fixture.repo.join(".worktrees/x")).unwrap();
    for path in [
        fixture.repo.clone(),
        fixture.repo.join(".worktrees/.."),
        fixture.repo.join(".worktrees/x/../.."),
    ] {
        record_path(&fixture, &path).await;
        refused(&fixture, "project source repository").await;
    }
    record_path(&fixture, &fixture.repo.join(".worktrees")).await;
    refused(&fixture, "outside Alera-managed storage").await;
    assert!(fixture.repo.join("README.md").exists());
}

#[tokio::test]
async fn a_path_that_leaves_the_worktrees_folder_is_refused() {
    let fixture = RemovalFixture::new("escape").await;
    let outside = fixture._root.path().join("elsewhere/escape");
    place_worktree(&fixture, &outside).await;
    std::fs::create_dir(fixture.repo.join(".worktrees")).unwrap();

    record_path(
        &fixture,
        &fixture.repo.join(".worktrees/../../elsewhere/escape"),
    )
    .await;
    refused(&fixture, "outside Alera-managed storage").await;

    // A link to the worktree itself, then one to the folder above it.
    let link = fixture.repo.join(".worktrees/link");
    link_directory(&outside, &link);
    record_path(&fixture, &link).await;
    refused(&fixture, "symlink").await;
    let parent_link = fixture.repo.join(".worktrees/parent");
    link_directory(outside.parent().unwrap(), &parent_link);
    record_path(&fixture, &parent_link.join("escape")).await;
    refused(&fixture, "outside Alera-managed storage").await;
    assert!(outside.join("README.md").exists());
}

#[tokio::test]
async fn a_linked_worktrees_folder_is_refused() {
    let fixture = RemovalFixture::new("linked-storage").await;
    let outside = fixture._root.path().join("elsewhere/linked-storage");
    place_worktree(&fixture, &outside).await;
    let link = fixture.repo.join(".worktrees");
    link_directory(outside.parent().unwrap(), &link);
    record_path(&fixture, &link.join("linked-storage")).await;
    refused(&fixture, "outside Alera-managed storage").await;
    assert!(outside.join("README.md").exists());
}

#[tokio::test]
async fn worktrees_of_another_project_and_unknown_folders_are_refused() {
    let fixture = RemovalFixture::new("foreign").await;
    let other = fixture._root.path().join("other");
    std::fs::create_dir(&other).unwrap();
    init_git_repo(&other);
    let foreign = other.join(".worktrees/foreign");
    run_git(
        &other,
        &[
            "worktree",
            "add",
            "-b",
            "feature/foreign",
            &foreign.to_string_lossy(),
        ],
    );
    record_path(&fixture, &foreign).await;
    refused(&fixture, "outside Alera-managed storage").await;
    assert!(foreign.join("README.md").exists());

    let plain = fixture.repo.join(".worktrees/plain");
    std::fs::create_dir_all(&plain).unwrap();
    std::fs::write(plain.join("keep.txt"), "keep").unwrap();
    record_path(&fixture, &plain).await;
    refused(&fixture, "not a registered Git worktree").await;
    assert_eq!(
        blockers(&fixture).await,
        ["Workspace path is not a registered Git worktree"]
    );
    assert!(plain.join("keep.txt").exists());
}
