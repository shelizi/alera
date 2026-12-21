//! Reviewed local creation for the status picker. No shell, focus changes,
//! upstream, overwrite, or stash is part of this operation.
use alera_gpui_desktop::git_actions::{GitActions, GitCommitRefKind, GitGraphNamedOperation};
use git2::{Oid, Repository, RepositoryState, StatusOptions};
use std::path::Path;

pub const DEFAULT_SWITCH_AFTER_CREATE: bool = true;

pub fn valid_new_branch(name: &str) -> bool {
    GitGraphNamedOperation::Branch.valid_name(name)
}

fn branch_tip(repo: &Repository, expected_branch: &str) -> Result<Oid, String> {
    if repo.state() != RepositoryState::Clean {
        return Err("Finish the current Git operation before creating a branch".into());
    }
    let head = repo
        .head()
        .map_err(|_| "A branch requires an existing commit")?;
    if head.shorthand().ok() != Some(expected_branch) {
        return Err("Current branch changed; reopen the branch menu".into());
    }
    head.peel_to_commit()
        .map(|commit| commit.id())
        .map_err(|error| error.to_string())
}

pub fn create_local_branch(
    root: &Path,
    expected_branch: &str,
    name: &str,
    switch_after: bool,
) -> Result<String, String> {
    if !valid_new_branch(name) {
        return Err("Enter a valid local branch name".into());
    }
    // The normal writer refuses subdirectories, bare repos, noncanonical
    // paths and replacements whose worktree root does not match.
    let actions = GitActions::open(root)?;
    let repo = Repository::open(root).map_err(|error| error.to_string())?;
    let oid = branch_tip(&repo, expected_branch)?;
    if switch_after {
        let mut options = StatusOptions::new();
        options.include_untracked(true).recurse_untracked_dirs(true);
        if !repo
            .statuses(Some(&mut options))
            .map_err(|error| error.to_string())?
            .is_empty()
        {
            return Err("Save, commit, or stash working tree/index changes before switching, or clear “Switch after creating”".into());
        }
    }
    if branch_tip(&repo, expected_branch)? != oid {
        return Err("Current commit changed; reopen the branch menu".into());
    }
    let result =
        actions.create_ref_at_commit(GitCommitRefKind::LocalBranch, &oid.to_string(), name)?;
    if !switch_after {
        return Ok(result);
    }
    // A late conflict may occur after the branch was created. Keep the
    // branch, but never describe that partial outcome as a checkout.
    let switched = branch_tip(&repo, expected_branch).and_then(|current| {
        if current != oid {
            return Err("Current commit changed after creation".into());
        }
        actions.switch_reviewed_branch(name, &oid.to_string())
    });
    match switched {
        Ok(()) => Ok(format!("Created and switched to local branch {name}")),
        Err(error) => Err(format!(
            "Created local branch {name}, but did not switch: {error}"
        )),
    }
}
