//! Drop a stash by its immutable OID, resolving the reflog position only
//! after acquiring the shared stash reference lock.
use super::{conflict, open_exact, verify};
use crate::git::GitError;
use git2::{Oid, Reflog, Repository};
use std::path::Path;

const STASH_REF: &str = "refs/stash";

fn exact_oid(value: &str) -> Result<Oid, GitError> {
    let oid = Oid::from_str(value).map_err(|_| conflict("Invalid stash identity"))?;
    if oid.to_string() != value {
        return Err(conflict("Invalid stash identity"));
    }
    Ok(oid)
}

fn find_unique_entry(repo: &Repository, oid: Oid) -> Result<(Reflog, usize), GitError> {
    let log = repo.reflog(STASH_REF).map_err(GitError::from_git2)?;
    let head = repo.refname_to_id(STASH_REF).map_err(GitError::from_git2)?;
    if log.get(0).map(|entry| entry.id_new()) != Some(head) {
        return Err(conflict(
            "Stash reference and reflog disagree; review on desktop",
        ));
    }
    let mut found = None;
    for (position, entry) in log.iter().enumerate() {
        if entry.id_new() == oid {
            if found.is_some() {
                return Err(conflict("Duplicate stash identity; review on desktop"));
            }
            found = Some(position);
        }
    }
    let position = found.ok_or_else(|| conflict("Stash no longer exists; refresh first"))?;
    let commit = repo.find_commit(oid).map_err(GitError::from_git2)?;
    if commit.parent_count() < 2 {
        return Err(conflict("Invalid stash snapshots"));
    }
    Ok((log, position))
}

/// Preflight for Pop; the same identity is checked again under the lock
/// after a successful apply. This does not change the stash or worktree.
pub fn git_stash_check_drop(
    root: &Path,
    branch: &str,
    head: &str,
    oid: &str,
) -> Result<(), GitError> {
    let mut repo = open_exact(root)?;
    verify(&mut repo, branch, head)?;
    find_unique_entry(&repo, exact_oid(oid)?)?;
    Ok(())
}

/// Drop only the selected stash. The reflog can be shared by multiple
/// worktrees, so an externally shifted stash@{N} must never be trusted.
/// Use the same ref/reflog transaction mechanism as libgit2 stash_drop,
/// resolving the OID under its ref lock instead of passing a stale index.
/// On an I/O failure the caller must refresh; libgit2 reference/reflog
/// transactions do not promise rollback of every completed write.
pub fn git_stash_drop_exact(
    root: &Path,
    branch: &str,
    head: &str,
    oid: &str,
) -> Result<(), GitError> {
    let mut repo = open_exact(root)?;
    verify(&mut repo, branch, head)?;
    let id = exact_oid(oid)?;
    let mut tx = repo.transaction().map_err(GitError::from_git2)?;
    tx.lock_ref(STASH_REF)
        .map_err(|_| conflict("Stash list is busy; refresh before removing"))?;
    let (mut log, position) = find_unique_entry(&repo, id)?;
    log.remove(position, true).map_err(GitError::from_git2)?;
    let next_head = log.get(0).map(|entry| entry.id_new());
    tx.set_reflog(STASH_REF, log).map_err(GitError::from_git2)?;
    if let Some(next) = next_head {
        if position == 0 {
            let signature =
                git2::Signature::now("Alera", "alera@example.com").map_err(GitError::from_git2)?;
            tx.set_target(STASH_REF, next, Some(&signature), "stash drop")
                .map_err(GitError::from_git2)?;
        }
    } else {
        tx.remove(STASH_REF).map_err(GitError::from_git2)?;
    }
    tx.commit().map_err(GitError::from_git2)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::{git_stash_save_tracked, git_stash_state};
    use crate::git_cli::git_in_dir;
    use std::fs;

    #[test]
    fn stash_drop_exact_handles_shift_duplicate_lock_and_last_entry() {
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
        let stash = |message: &str| {
            fs::write(root.join("a.txt"), message).unwrap();
            git_stash_save_tracked(root, "main", &head, message).unwrap()
        };
        let first = stash("first");
        let second = stash("second");
        git_stash_check_drop(root, "main", &head, &first).unwrap();
        let third = stash("third");
        let list = || {
            git_stash_state(root)
                .unwrap()
                .items
                .into_iter()
                .map(|item| item.oid)
                .collect::<Vec<_>>()
        };
        git(&["stash", "store", "-m", "duplicate", &first]);
        assert!(git_stash_check_drop(root, "main", &head, &first).is_err());
        assert!(git_stash_drop_exact(root, "main", &head, &first).is_err());
        git(&["stash", "drop", "stash@{0}"]);
        assert_eq!(list(), vec![third.clone(), second.clone(), first.clone()]);
        let repo = open_exact(root).unwrap();
        let mut competing = repo.transaction().unwrap();
        competing.lock_ref(STASH_REF).unwrap();
        assert!(git_stash_drop_exact(root, "main", &head, &first).is_err());
        drop(competing);
        fs::write(root.join("a.txt"), "working\n").unwrap();
        fs::write(root.join("untracked.txt"), "keep\n").unwrap();
        assert!(git_stash_drop_exact(root, "other", &head, &first).is_err());
        git_stash_drop_exact(root, "main", &head, &first).unwrap();
        assert_eq!(list(), vec![third.clone(), second.clone()]);
        assert!(git_stash_drop_exact(root, "main", &head, &first).is_err());
        git_stash_drop_exact(root, "main", &head, &third).unwrap();
        assert_eq!(list(), vec![second.clone()]);
        git_stash_drop_exact(root, "main", &head, &second).unwrap();
        assert!(list().is_empty());
        assert_eq!(fs::read_to_string(root.join("a.txt")).unwrap(), "working\n");
        assert_eq!(
            fs::read_to_string(root.join("untracked.txt")).unwrap(),
            "keep\n"
        );
        assert_eq!(git(&["show", ":a.txt"]), "original\n");
    }
}
