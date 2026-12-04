//! Stash exact tracked worktree changes without deleting untracked files.
use super::{GitError, GitErrorKind};
use git2::{Oid, Repository, RepositoryState, Status, StatusOptions};
use serde::Serialize;
use std::path::Path;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitStashItem {
    pub oid: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitStashState {
    pub branch: Option<String>,
    pub head_oid: Option<String>,
    pub tracked_changes: bool,
    pub operation_in_progress: bool,
    pub items: Vec<GitStashItem>,
    pub truncated: bool,
}

fn conflict(message: &str) -> GitError {
    GitError::new(GitErrorKind::Conflict, message)
}

fn open_exact(root: &Path) -> Result<Repository, GitError> {
    let repo = Repository::open(root).map_err(GitError::from_git2)?;
    if repo.workdir().and_then(|p| dunce::canonicalize(p).ok())
        != Some(dunce::canonicalize(root).map_err(|_| conflict("Workspace unavailable"))?)
    {
        return Err(conflict("Workspace is not the Git worktree root"));
    }
    Ok(repo)
}

fn state(repo: &mut Repository) -> Result<GitStashState, GitError> {
    let (branch, head_oid) = {
        let head = repo.head().ok();
        (
            head.as_ref()
                .filter(|head| head.is_branch())
                .and_then(|head| head.shorthand().ok())
                .map(str::to_owned),
            head.as_ref()
                .and_then(|head| head.target())
                .map(|oid| oid.to_string()),
        )
    };
    let mut options = StatusOptions::new();
    options.include_untracked(false).include_ignored(false);
    let tracked_changes = repo
        .statuses(Some(&mut options))
        .map_err(GitError::from_git2)?
        .iter()
        .any(|entry| entry.status() != Status::CURRENT);
    let mut items = Vec::new();
    let mut truncated = false;
    repo.stash_foreach(|_, message, oid| {
        if items.len() == 100 {
            truncated = true;
            return false;
        }
        items.push(GitStashItem {
            oid: oid.to_string(),
            message: message.chars().take(1024).collect(),
        });
        true
    })
    .map_err(GitError::from_git2)?;
    Ok(GitStashState {
        branch,
        head_oid,
        tracked_changes,
        operation_in_progress: repo.state() != RepositoryState::Clean,
        items,
        truncated,
    })
}

pub fn git_stash_state(root: &Path) -> Result<GitStashState, GitError> {
    state(&mut open_exact(root)?)
}

fn verify(repo: &mut Repository, branch: &str, head: &str) -> Result<GitStashState, GitError> {
    let observed = state(repo)?;
    if observed.branch.as_deref() != Some(branch)
        || observed.head_oid.as_deref() != Some(head)
        || observed.operation_in_progress
    {
        return Err(conflict(
            "Branch or HEAD changed, or a Git operation is in progress; refresh first",
        ));
    }
    Ok(observed)
}

pub fn git_stash_save_tracked(
    root: &Path,
    branch: &str,
    head: &str,
    message: &str,
) -> Result<String, GitError> {
    if message.len() > 512
        || message.contains('\0')
        || message.contains('\n')
        || message.contains('\r')
    {
        return Err(conflict(
            "Stash description must be a single line of at most 512 bytes",
        ));
    }
    let mut repo = open_exact(root)?;
    if !verify(&mut repo, branch, head)?.tracked_changes {
        return Err(conflict("No tracked changes to stash"));
    }
    let signature =
        git2::Signature::now("Alera", "alera@example.com").map_err(GitError::from_git2)?;
    let message = if message.trim().is_empty() {
        "Alera mobile"
    } else {
        message.trim()
    };
    repo.stash_save(&signature, message, Some(git2::StashFlags::DEFAULT))
        .map(|oid| oid.to_string())
        .map_err(GitError::from_git2)
}

/// Apply by immutable object ID rather than stash@{N}, which can change in a
/// different worktree. Retain the original stash even after successful apply.
pub fn git_stash_apply_args(
    root: &Path,
    branch: &str,
    head: &str,
    oid: &str,
) -> Result<Vec<String>, GitError> {
    let mut repo = open_exact(root)?;
    if verify(&mut repo, branch, head)?.tracked_changes {
        return Err(conflict(
            "Stash or commit tracked changes before applying another stash",
        ));
    }
    let id = Oid::from_str(oid).map_err(|_| conflict("Invalid stash identity"))?;
    if id.to_string() != oid {
        return Err(conflict("Invalid stash identity"));
    }
    let mut exists = false;
    repo.stash_foreach(|_, _, candidate| {
        if candidate == &id {
            exists = true;
            false
        } else {
            true
        }
    })
    .map_err(GitError::from_git2)?;
    if !exists {
        return Err(conflict("Stash no longer exists; refresh before applying"));
    }
    Ok(vec![
        "stash".into(),
        "apply".into(),
        "--index".into(),
        oid.into(),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git_cli::git_in_dir;
    use std::fs;
    #[test]
    fn stash_preserves_untracked_and_applies_exact_oid_with_index() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let git = |args: &[&str]| git_in_dir(root, args).unwrap();
        git(&["init", "--initial-branch=main"]);
        git(&["config", "user.name", "Fixture"]);
        git(&["config", "user.email", "fixture@example.invalid"]);
        git(&["config", "core.autocrlf", "false"]);
        git(&["config", "commit.gpgsign", "false"]);
        fs::write(root.join("a.txt"), "original\n").unwrap();
        git(&["add", "a.txt"]);
        git(&["commit", "-m", "initial"]);
        let head = git_stash_state(root).unwrap().head_oid.unwrap();
        fs::write(root.join("a.txt"), "staged\n").unwrap();
        git(&["add", "a.txt"]);
        fs::write(root.join("a.txt"), "working\n").unwrap();
        fs::write(root.join("untracked.txt"), "keep\n").unwrap();
        assert!(git_stash_save_tracked(root, "other", &head, "wrong branch").is_err());
        let first = git_stash_save_tracked(root, "main", &head, "first").unwrap();
        assert_eq!(
            fs::read_to_string(root.join("a.txt")).unwrap(),
            "original\n"
        );
        assert_eq!(
            fs::read_to_string(root.join("untracked.txt")).unwrap(),
            "keep\n"
        );
        fs::write(root.join("a.txt"), "second stash\n").unwrap();
        let second = git_stash_save_tracked(root, "main", &head, "second").unwrap();
        let list = git_stash_state(root).unwrap();
        assert_eq!(list.items[0].oid, second);
        assert_eq!(list.items[1].oid, first);
        assert!(!list.tracked_changes);
        assert!(git_stash_apply_args(root, "main", &head, &"f".repeat(40)).is_err());
        let args = git_stash_apply_args(root, "main", &head, &first).unwrap();
        git(&args.iter().map(String::as_str).collect::<Vec<_>>());
        assert_eq!(fs::read_to_string(root.join("a.txt")).unwrap(), "working\n");
        assert_eq!(git(&["show", ":a.txt"]), "staged\n");
        assert_eq!(git_stash_state(root).unwrap().items.len(), 2);
        assert!(git_stash_apply_args(root, "main", &head, &second).is_err());
        assert_eq!(
            fs::read_to_string(root.join("untracked.txt")).unwrap(),
            "keep\n"
        );
    }
}
