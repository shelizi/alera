//! Deleting the local branch of a worktree that is removed, when the user asks
//! for it. Branches on a remote are never touched.

use alera_core::git as core_git;
use anyhow::{bail, Result};
use git2::{BranchType, Oid, Repository};

use super::path_equals;

/// The user has to confirm once more, because these commits are only here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnmergedBranch {
    pub branch: String,
    /// What the confirmation is for. New commits need a new one.
    pub tip: String,
    /// None when Git cannot tell, for example without a default branch.
    pub commits: Option<usize>,
}

impl std::fmt::Display for UnmergedBranch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let branch = &self.branch;
        match self.commits {
            Some(count) => write!(f, "Branch \"{branch}\" has unmerged commits ({count}). Confirm again to delete it."),
            None => write!(f, "Alera cannot tell whether branch \"{branch}\" is merged. Confirm again to delete it."),
        }
    }
}

impl std::error::Error for UnmergedBranch {}

/// A local branch that may be deleted as long as it points to `tip`.
pub(super) struct BranchToDelete {
    name: String,
    tip: Oid,
}

/// Whether the branch may go. None when it is gone already.
pub(super) fn check_branch(
    repo_path: &str,
    worktree_path: &str,
    branch: &str,
    confirmed_tip: Option<&str>,
) -> Result<Option<BranchToDelete>> {
    let repo = Repository::open(repo_path)?;
    let tip = match repo.find_branch(branch, BranchType::Local) {
        Ok(found) => found.get().peel_to_commit()?.id(),
        Err(error) if error.code() == git2::ErrorCode::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let default_branch = default_branch(&repo);
    if default_branch.as_deref() == Some(branch) {
        bail!("Branch \"{branch}\" is the default branch of the project and cannot be deleted. Keep it, then remove the worktree again.");
    }
    let elsewhere = core_git::list_worktrees(repo_path)?
        .into_iter()
        .find(|entry| entry.branch == branch && !path_equals(&entry.path, worktree_path));
    if let Some(entry) = elsewhere {
        bail!("Branch \"{branch}\" is also used by another worktree ({}). Keep it, then remove the worktree again.", entry.path);
    }
    let confirmed = confirmed_tip == Some(tip.to_string().as_str());
    if !confirmed {
        let commits = unmerged_commits(&repo, branch, tip, default_branch.as_deref());
        if commits != Some(0) {
            return Err(UnmergedBranch {
                branch: branch.to_owned(),
                tip: tip.to_string(),
                commits,
            }
            .into());
        }
    }
    Ok(Some(BranchToDelete {
        name: branch.to_owned(),
        tip,
    }))
}

/// Runs after the worktree is gone. A failure keeps the workspace in the list,
/// so that the user can remove it again with or without its branch.
pub(super) fn delete_branch(repo_path: &str, branch: &BranchToDelete) -> Result<()> {
    let name = &branch.name;
    let repo = Repository::open(repo_path)?;
    match repo.find_branch(name, BranchType::Local) {
        Ok(found) if found.get().target() == Some(branch.tip) => {}
        Ok(_) => bail!("The worktree folder is removed, but branch \"{name}\" has changed and was kept. Remove the worktree again."),
        Err(error) if error.code() == git2::ErrorCode::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    }
    if let Err(error) = core_git::delete_branch(repo_path, name, true) {
        bail!("The worktree folder is removed, but branch \"{name}\" could not be deleted. Remove the worktree again: {error}");
    }
    Ok(())
}

/// The branch the remote calls its default, else the usual names, which the
/// apps also offer first for a new worktree.
fn default_branch(repo: &Repository) -> Option<String> {
    let mut remotes: Vec<String> = remotes(repo);
    remotes.sort_by_key(|name| name != "origin");
    let told = remotes.iter().find_map(|remote| {
        let head = repo
            .find_reference(&format!("refs/remotes/{remote}/HEAD"))
            .ok()?;
        let target = head.symbolic_target().ok().flatten()?;
        target
            .strip_prefix(&format!("refs/remotes/{remote}/"))
            .map(str::to_owned)
    });
    told.or_else(|| {
        ["main", "master"]
            .into_iter()
            .find(|name| {
                repo.find_reference(&format!("refs/heads/{name}")).is_ok()
                    || remotes.iter().any(|remote| {
                        repo.find_reference(&format!("refs/remotes/{remote}/{name}"))
                            .is_ok()
                    })
            })
            .map(str::to_owned)
    })
}

fn remotes(repo: &Repository) -> Vec<String> {
    repo.remotes()
        .map(|names| {
            names
                .iter()
                .filter_map(|name| name.ok().flatten())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// Commits that are neither in the default branch nor pushed. It reads what the
/// last fetch left behind and never asks the remote.
fn unmerged_commits(
    repo: &Repository,
    branch: &str,
    tip: Oid,
    default_branch: Option<&str>,
) -> Option<usize> {
    let find = |name: String| {
        repo.find_reference(&name)
            .ok()?
            .peel_to_commit()
            .ok()
            .map(|commit| commit.id())
    };
    let remotes = remotes(repo);
    let in_default: Vec<Oid> = default_branch
        .into_iter()
        .flat_map(|name| {
            std::iter::once(format!("refs/heads/{name}")).chain(
                remotes
                    .iter()
                    .map(move |remote| format!("refs/remotes/{remote}/{name}")),
            )
        })
        .filter_map(find)
        .collect();
    let mut kept = in_default.clone();
    kept.extend(
        remotes
            .iter()
            .filter_map(|remote| find(format!("refs/remotes/{remote}/{branch}"))),
    );
    let upstream = repo
        .find_branch(branch, BranchType::Local)
        .and_then(|local| local.upstream());
    if let Ok(upstream) = upstream {
        if upstream.get().is_remote() {
            kept.extend(upstream.get().target());
        }
    }
    let mut walk = repo.revwalk().ok()?;
    walk.push(tip).ok()?;
    for commit in kept {
        walk.hide(commit).ok()?;
    }
    let mut count = 0;
    for commit in walk {
        commit.ok()?;
        count += 1;
    }
    // Without a default branch the number would be a guess.
    (count == 0 || !in_default.is_empty()).then_some(count)
}
