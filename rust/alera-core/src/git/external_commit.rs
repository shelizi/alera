//! The commit an external Agent asks for: chosen paths of the working tree,
//! on one branch, without hooks or signing.

use std::path::Path;

use git2::{AttrCheckFlags, AttrValue, Repository, RepositoryState, Status, StatusOptions};

use super::GitError;
use crate::workspace_files::{HeldFile, SingleLinkError};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExternalCommit {
    pub commit: String,
    pub files: usize,
}

#[derive(Debug)]
pub enum ExternalCommitError {
    /// Another operation, another branch, or staged work that is not ours.
    RepoBusy,
    SigningRequired,
    /// A file that a Git filter rewrites, which libgit2 would store as it is.
    FilteredFile,
    /// A chosen file has more than one name, so its content may not be ours.
    LinkedFile,
    /// `publish` refused just before the branch would have moved.
    Withdrawn,
    NothingToCommit,
    Git(GitError),
}

impl From<git2::Error> for ExternalCommitError {
    fn from(error: git2::Error) -> Self {
        Self::Git(GitError::from_git2(error))
    }
}

fn staged() -> Status {
    Status::INDEX_NEW
        | Status::INDEX_MODIFIED
        | Status::INDEX_DELETED
        | Status::INDEX_RENAMED
        | Status::INDEX_TYPECHANGE
}

/// Commits the changed paths that `visible` accepts, narrowed to `requested`
/// (files or folders) when given. `workspace` is the worktree root itself.
pub fn commit_external_changes(
    workspace: &Path,
    branch: &str,
    message: &str,
    requested: Option<&[String]>,
    visible: &dyn Fn(&str) -> bool,
    publish: &dyn Fn() -> bool,
) -> Result<ExternalCommit, ExternalCommitError> {
    let repo = Repository::open(workspace)?;
    if repo.is_bare() || repo.state() != RepositoryState::Clean {
        return Err(ExternalCommitError::RepoBusy);
    }
    let reference = format!("refs/heads/{branch}");
    if !git2::Reference::is_valid_name(&reference) {
        return Err(ExternalCommitError::RepoBusy);
    }
    match repo.config()?.get_bool("commit.gpgsign") {
        Ok(true) => return Err(ExternalCommitError::SigningRequired),
        Ok(false) => {}
        Err(error) if error.code() == git2::ErrorCode::NotFound => {}
        Err(error) => return Err(error.into()),
    }

    // Asked before locking, because the assigned branch may not even exist.
    if !is_on(&repo, &reference)? {
        return Err(ExternalCommitError::RepoBusy);
    }
    let mut transaction = repo.transaction()?;
    transaction.lock_ref("HEAD")?;
    transaction.lock_ref(&reference)?;
    // Checked before the ref moves, so the index can still be written after.
    if !is_on(&repo, &reference)? || repo.path().join("index.lock").exists() {
        return Err(ExternalCommitError::RepoBusy);
    }
    let head = repo.find_reference(&reference)?.peel_to_commit()?;

    let mut options = StatusOptions::new();
    options
        .include_untracked(true)
        .recurse_untracked_dirs(true)
        .include_ignored(false)
        .exclude_submodules(true);
    let statuses = repo.statuses(Some(&mut options))?;
    let mut chosen = Vec::new();
    for entry in statuses.iter() {
        let status = entry.status();
        if status.contains(Status::CONFLICTED) {
            return Err(ExternalCommitError::RepoBusy);
        }
        let path = entry.path().ok();
        let in_scope = path.filter(|path| visible(path) && is_requested(path, requested));
        match in_scope {
            Some(path) => chosen.push(path.to_owned()),
            None if status.intersects(staged()) => return Err(ExternalCommitError::RepoBusy),
            None => {}
        }
    }
    if chosen.is_empty() {
        return Err(ExternalCommitError::NothingToCommit);
    }

    let mut index = repo.index()?;
    for path in &chosen {
        let relative = Path::new(path);
        let on_disk = std::fs::symlink_metadata(workspace.join(relative));
        match on_disk {
            Ok(metadata) if metadata.is_file() => {
                if is_filtered(&repo, relative)? {
                    return Err(ExternalCommitError::FilteredFile);
                }
                let file = workspace.join(relative);
                let held = HeldFile::open(&file).map_err(|error| match error {
                    SingleLinkError::Linked => ExternalCommitError::LinkedFile,
                    SingleLinkError::Unreadable(_) => ExternalCommitError::RepoBusy,
                })?;
                index.add_path(relative)?;
                // Nothing of a file that was swapped meanwhile reaches a commit.
                if !held.is_still(&file) {
                    return Err(ExternalCommitError::LinkedFile);
                }
            }
            // Gone, or replaced by a folder whose files are listed themselves.
            _ => {
                if index.get_path(relative, 0).is_some() {
                    index.remove_path(relative)?;
                }
            }
        }
    }
    let tree = repo.find_tree(index.write_tree()?)?;
    if tree.id() == head.tree_id() {
        return Err(ExternalCommitError::NothingToCommit);
    }
    let signature = repo.signature()?;
    let oid = repo.commit(None, &signature, &signature, message, &tree, &[&head])?;
    if !publish() {
        return Err(ExternalCommitError::Withdrawn);
    }
    // Before the branch moves: an error then always means nothing was
    // committed, and a retry finds the same paths staged and in its scope.
    index.write()?;
    transaction.set_target(&reference, oid, Some(&signature), "commit: external agent")?;
    transaction.commit()?;
    Ok(ExternalCommit {
        commit: oid.to_string(),
        files: chosen.len(),
    })
}

fn is_on(repo: &Repository, reference: &str) -> Result<bool, git2::Error> {
    Ok(repo.find_reference("HEAD")?.symbolic_target()? == Some(reference))
}

fn is_requested(path: &str, requested: Option<&[String]>) -> bool {
    requested.is_none_or(|requested| {
        requested.iter().any(|wanted| {
            path.strip_prefix(wanted.as_str())
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        })
    })
}

/// LFS and encryption tools both work through `filter`.
fn is_filtered(repo: &Repository, path: &Path) -> Result<bool, git2::Error> {
    let value = repo.get_attr(path, "filter", AttrCheckFlags::FILE_THEN_INDEX)?;
    Ok(!matches!(
        AttrValue::from_string(value),
        AttrValue::Unspecified | AttrValue::False
    ))
}
