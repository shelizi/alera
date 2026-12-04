//! Stash exact tracked worktree changes without deleting untracked files.
use super::{GitError, GitErrorKind};
use git2::{Diff, DiffFormat, Oid, Repository, RepositoryState, Status, StatusOptions};
use serde::Serialize;
use std::path::Path;

#[path = "mobile_stash_drop.rs"]
mod mobile_stash_drop;
pub use mobile_stash_drop::{git_stash_check_drop, git_stash_drop_exact};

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

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitStashPreview {
    pub oid: String,
    pub staged_patch: String,
    pub unstaged_patch: String,
    pub staged_truncated: bool,
    pub unstaged_truncated: bool,
}

const MAX_STASH_PATCH_BYTES: usize = 256 * 1024;

fn bounded_patch(diff: &Diff<'_>) -> Result<(String, bool), GitError> {
    let mut patch = Vec::new();
    let mut truncated = false;
    let result = diff.print(DiffFormat::Patch, |_, _, line| {
        let prefix = matches!(line.origin(), ' ' | '+' | '-');
        if line.content().len().saturating_add(usize::from(prefix))
            > MAX_STASH_PATCH_BYTES.saturating_sub(patch.len())
        {
            truncated = true;
            return false;
        }
        if prefix {
            patch.push(line.origin() as u8);
        }
        patch.extend_from_slice(line.content());
        true
    });
    if !truncated {
        result.map_err(GitError::from_git2)?;
    }
    Ok((String::from_utf8_lossy(&patch).into_owned(), truncated))
}

/// Inspect a currently listed stash by exact object ID. Separate the index
/// and worktree snapshots so staged changes are not hidden by later edits.
/// Never apply the stash or read/write the current worktree or index.
pub fn git_stash_preview(root: &Path, oid: &str) -> Result<GitStashPreview, GitError> {
    let mut repo = open_exact(root)?;
    let id = Oid::from_str(oid).map_err(|_| conflict("Invalid stash identity"))?;
    if id.to_string() != oid {
        return Err(conflict("Invalid stash identity"));
    }
    let mut exists = false;
    repo.stash_foreach(|_, _, candidate| {
        if candidate == &id {
            exists = true;
            return false;
        }
        true
    })
    .map_err(GitError::from_git2)?;
    if !exists {
        return Err(conflict(
            "Stash no longer exists; refresh before previewing",
        ));
    }
    let stash = repo.find_commit(id).map_err(GitError::from_git2)?;
    if stash.parent_count() < 2 {
        return Err(conflict("Invalid stash snapshots"));
    }
    let base = stash
        .parent(0)
        .and_then(|c| c.tree())
        .map_err(GitError::from_git2)?;
    let index = stash
        .parent(1)
        .and_then(|c| c.tree())
        .map_err(GitError::from_git2)?;
    let worktree = stash.tree().map_err(GitError::from_git2)?;
    let staged = repo
        .diff_tree_to_tree(Some(&base), Some(&index), None)
        .map_err(GitError::from_git2)?;
    let unstaged = repo
        .diff_tree_to_tree(Some(&index), Some(&worktree), None)
        .map_err(GitError::from_git2)?;
    let (staged_patch, staged_truncated) = bounded_patch(&staged)?;
    let (unstaged_patch, unstaged_truncated) = bounded_patch(&unstaged)?;
    Ok(GitStashPreview {
        oid: oid.to_owned(),
        staged_patch,
        unstaged_patch,
        staged_truncated,
        unstaged_truncated,
    })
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
        let preview = git_stash_preview(root, &first).unwrap();
        assert_eq!(preview.oid, first);
        assert!(preview.staged_patch.contains("-original"));
        assert!(preview.staged_patch.contains("+staged"));
        assert!(preview.unstaged_patch.contains("-staged"));
        assert!(preview.unstaged_patch.contains("+working"));
        assert!(!preview.staged_truncated && !preview.unstaged_truncated);
        assert!(!git_stash_state(root).unwrap().tracked_changes);
        assert_eq!(git_stash_state(root).unwrap().items.len(), 2);
        assert!(git_stash_preview(root, &head).is_err());
        assert!(git_stash_preview(root, "stash@{0}").is_err());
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
