//! Offline commit-message drafting from the exact staged index.
use super::{GitActions, GitCommitMessageDraft};
use git2::Delta;

impl GitActions {
    pub fn draft_commit_message(&self) -> Result<GitCommitMessageDraft, String> {
        if self.repo.state() != git2::RepositoryState::Clean {
            return Err("Resolve the in-progress Git operation before drafting a commit".into());
        }
        let head = self.repo.head().map_err(|error| error.to_string())?;
        if !head.is_branch() {
            return Err("Commit drafts require an active local branch".into());
        }
        let commit = head.peel_to_commit().map_err(|error| error.to_string())?;
        let tree = commit.tree().map_err(|error| error.to_string())?;
        let index = self.repo.index().map_err(|error| error.to_string())?;
        if index.has_conflicts() {
            return Err("Resolve staged conflicts before drafting a commit".into());
        }
        let diff = self
            .repo
            .diff_tree_to_index(Some(&tree), Some(&index), None)
            .map_err(|error| error.to_string())?;
        let mut changes = Vec::new();
        for change in diff.deltas() {
            if changes.len() == 256 {
                return Err("Offline commit draft supports at most 256 staged files".into());
            }
            let path = if change.status() == Delta::Deleted {
                change.old_file().path()
            } else {
                change.new_file().path()
            }
            .ok_or("Staged change has no usable path")?;
            let display = path
                .to_string_lossy()
                .chars()
                .map(|ch| if ch.is_control() { ' ' } else { ch })
                .take(80)
                .collect::<String>();
            changes.push((change.status(), display.trim().to_string()));
        }
        if changes.is_empty() {
            return Err("Stage at least one file before drafting a commit message".into());
        }
        let text = if changes.len() == 1 {
            let (status, path) = &changes[0];
            let action = match status {
                Delta::Added => "Add",
                Delta::Deleted => "Remove",
                Delta::Renamed => "Rename",
                _ => "Update",
            };
            format!("{action} {path}")
        } else {
            let verb = if changes.iter().all(|(status, _)| *status == Delta::Added) {
                "Add"
            } else if changes.iter().all(|(status, _)| *status == Delta::Deleted) {
                "Remove"
            } else {
                "Update"
            };
            format!("{verb} {} staged files", changes.len())
        };
        Ok(GitCommitMessageDraft {
            text,
            staged_files: changes.len(),
            head_oid: commit.id().to_string(),
        })
    }
}
