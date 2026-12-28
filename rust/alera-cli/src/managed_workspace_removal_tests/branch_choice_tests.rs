use super::*;
use crate::managed_workspace::UnmergedBranch;

fn git(directory: &Path, args: &[&str]) -> String {
    let output = StdCommand::new("git")
        .arg("-C")
        .arg(directory)
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(args)
        .output()
        .unwrap();
    assert!(output.status.success(), "{args:?}: {output:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

fn commit(directory: &Path) {
    git(directory, &["commit", "-qm", "work", "--allow-empty"]);
}

async fn remove(fixture: &RemovalFixture, confirmed: Option<String>) -> anyhow::Result<Workspace> {
    let request = ManagedWorkspaceRemoveRequest {
        id: fixture.workspace_id.clone(),
        expected_clean_path: None,
        delete_branch: Some(false),
        active_workspace_id: None,
        close_sessions: false,
        allow_external_worktree_removal: false,
        force_delete_branch: false,
        remove_branch: true,
        confirmed_unmerged_tip: confirmed,
    };
    validate_managed_workspace_removal(&fixture.store, &request).await?;
    remove_managed_workspace(&fixture.store, request).await
}

fn unmerged(result: anyhow::Result<Workspace>) -> UnmergedBranch {
    result.unwrap_err().downcast().unwrap()
}

fn gone(fixture: &RemovalFixture) -> bool {
    !fixture.worktree_path.exists() && !fixture.branch_exists()
}

#[tokio::test]
async fn a_merged_branch_goes_without_a_second_question() {
    // In the default branch.
    let fixture = RemovalFixture::new("merged").await;
    commit(&fixture.worktree_path);
    git(
        &fixture.repo,
        &["merge", "-q", "--ff-only", &fixture.branch],
    );
    remove(&fixture, None).await.unwrap();
    assert!(gone(&fixture) && fixture.workspace_record().await.is_none());
}

#[tokio::test]
async fn a_pushed_branch_counts_as_merged_until_it_is_ahead() {
    let fixture = RemovalFixture::new("pushed").await;
    let remote = fixture._root.path().join("remote.git");
    git(
        &fixture.repo,
        &["init", "-q", "--bare", &remote.to_string_lossy()],
    );
    git(
        &fixture.repo,
        &["remote", "add", "origin", &remote.to_string_lossy()],
    );
    commit(&fixture.worktree_path);
    assert_eq!(unmerged(remove(&fixture, None).await).commits, Some(1));
    git(
        &fixture.worktree_path,
        &["push", "-q", "origin", &fixture.branch],
    );
    commit(&fixture.worktree_path);
    commit(&fixture.worktree_path);
    let asked = unmerged(remove(&fixture, None).await);
    assert_eq!(
        (asked.branch.as_str(), asked.commits),
        (fixture.branch.as_str(), Some(2))
    );
    assert!(fixture.worktree_path.exists());
    git(
        &fixture.worktree_path,
        &["push", "-q", "origin", &fixture.branch],
    );
    remove(&fixture, None).await.unwrap();
    assert!(gone(&fixture));
    // The branch of the remote stays.
    assert!(git(&remote, &["branch", "--list", &fixture.branch]).contains(&fixture.branch));
}

#[tokio::test]
async fn an_unclear_branch_counts_as_unmerged() {
    let fixture = RemovalFixture::new("unclear").await;
    git(&fixture.repo, &["branch", "-m", "main", "trunk"]);
    let asked = unmerged(remove(&fixture, None).await);
    assert_eq!(asked.commits, None);
    assert!(asked.to_string().contains("cannot tell"));
    remove(&fixture, Some(asked.tip)).await.unwrap();
    assert!(gone(&fixture));
}

#[tokio::test]
async fn unsaved_work_is_refused_even_when_the_branch_is_confirmed() {
    let fixture = RemovalFixture::new("unsaved").await;
    commit(&fixture.worktree_path);
    let tip = git(&fixture.worktree_path, &["rev-parse", "HEAD"]);
    std::fs::write(fixture.worktree_path.join("new.txt"), "").unwrap();
    let error = remove(&fixture, Some(tip)).await.unwrap_err();
    assert!(error.to_string().contains("untracked files (1)"), "{error}");
    assert!(fixture.worktree_path.exists() && fixture.branch_exists());
}

#[tokio::test]
async fn a_branch_that_others_need_is_never_deleted() {
    // Checked out a second time.
    let fixture = RemovalFixture::new("shared").await;
    let second = fixture._root.path().join("second");
    git(
        &fixture.repo,
        &[
            "worktree",
            "add",
            "-q",
            "-f",
            &second.to_string_lossy(),
            &fixture.branch,
        ],
    );
    let error = remove(&fixture, None).await.unwrap_err();
    assert!(
        error.to_string().contains("also used by another worktree"),
        "{error}"
    );
    assert!(fixture.worktree_path.exists() && fixture.branch_exists());

    // The default branch of the project.
    let fixture = RemovalFixture::new("default").await;
    let head = format!("refs/remotes/origin/{}", fixture.branch);
    git(
        &fixture.repo,
        &["remote", "add", "origin", "https://example.invalid/x.git"],
    );
    git(&fixture.repo, &["update-ref", &head, "HEAD"]);
    git(
        &fixture.repo,
        &["symbolic-ref", "refs/remotes/origin/HEAD", &head],
    );
    let error = remove(&fixture, None).await.unwrap_err();
    assert!(error.to_string().contains("default branch"), "{error}");
    assert!(fixture.worktree_path.exists() && fixture.branch_exists());
}

/// The folder went in an earlier attempt, or by hand.
#[tokio::test]
async fn the_branch_can_still_be_deleted_without_the_folder() {
    let fixture = RemovalFixture::new("no-folder").await;
    commit(&fixture.worktree_path);
    fixture.remove_worktree();
    let asked = unmerged(remove(&fixture, None).await);
    remove(&fixture, Some(asked.tip)).await.unwrap();
    assert!(gone(&fixture) && fixture.workspace_record().await.is_none());
}
