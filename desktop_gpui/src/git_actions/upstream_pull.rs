//! Classic's Pull: the user's own `git pull`, which may create a merge commit
//! and may stop with conflicts for the merge resolver.

use super::GitActions;
use alera_core::git_cli::git_in_dir;

pub const PULL_CONFLICTS: &str = "Pull stopped with merge conflicts. Resolve them to finish the merge.";

impl GitActions {
    /// Git itself refuses to overwrite local edits, so a dirty working tree
    /// only blocks the Pull when an incoming file would replace one of them.
    pub fn pull_current_upstream(&self) -> Result<String, String> {
        let (current, remote, upstream) = self.current_tracking()?;
        let root = self.root.to_str().ok_or("Git worktree path is not Unicode")?;
        let metadata = dunce::canonicalize(self.repo.path()).map_err(|_| "Git metadata directory is unavailable")?;
        let metadata = metadata.to_str().ok_or("Git metadata path is not Unicode")?;
        let mut args = vec!["--git-dir", metadata, "--work-tree", root, "pull", "--no-edit"];
        if !self.pull_strategy_configured(&current)? {
            // Git refuses to reconcile diverged branches until one is chosen.
            args.push("--no-rebase");
        }
        let Err(error) = git_in_dir(&self.root, &args) else {
            return Ok(format!("Pulled {remote}/{upstream} into {current}"));
        };
        let conflicts = self.repo.index().and_then(|mut index| {
            index.read(true)?;
            Ok(index.has_conflicts())
        }).unwrap_or(false);
        if conflicts {
            return Err(PULL_CONFLICTS.into());
        }
        // Git's own output may name a remote URL that embeds a credential.
        let detail = error.to_string();
        Err(if detail.contains("would be overwritten") {
            "Pull would overwrite local changes; commit, stash or discard them first"
        } else if detail.contains("Not possible to fast-forward") {
            "Pull failed: branches diverged and Git is configured for fast-forward only"
        } else {
            "Pull failed; check the network, upstream access and Git credentials"
        }.into())
    }

    /// Classic's `git push -u`: a branch without an upstream is published.
    pub fn push_or_publish_current(&self) -> Result<String, String> {
        let head = self.repo.head().map_err(|error| error.to_string())?;
        let branch = head.shorthand().map_err(|error| error.to_string())?;
        let config = self.repo.config().map_err(|error| error.to_string())?;
        if config.get_string(&format!("branch.{branch}.merge")).is_ok() {
            self.push_current_upstream()
        } else {
            self.publish_current_branch()
        }
    }

    fn pull_strategy_configured(&self, branch: &str) -> Result<bool, String> {
        let config = self.repo.config().and_then(|mut config| config.snapshot()).map_err(|error| error.to_string())?;
        Ok(["pull.rebase".to_owned(), "pull.ff".to_owned(), format!("branch.{branch}.rebase")]
            .iter()
            .any(|key| config.get_string(key).is_ok()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    fn git(root: &Path, args: &[&str]) {
        git_in_dir(root, args).unwrap();
    }

    fn commit(root: &Path, file: &str, text: &str) {
        std::fs::write(root.join(file), text).unwrap();
        git(root, &["add", "--", file]);
        git(root, &["commit", "-m", text]);
    }

    /// Two clones of one bare remote, with one commit each on top of the base.
    fn diverged(theirs: &str, ours: &str) -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let base = dunce::canonicalize(dir.path()).unwrap();
        git(&base, &["init", "--bare", "--initial-branch=main", "remote.git"]);
        for clone in ["one", "two"] {
            git(&base, &["clone", "remote.git", clone]);
            let root = base.join(clone);
            for (key, value) in [("user.name", "Test"), ("user.email", "test@example.invalid"), ("commit.gpgsign", "false")] {
                git(&root, &["config", key, value]);
            }
            if clone == "one" {
                commit(&root, "shared.txt", "base");
                git(&root, &["push", "-u", "origin", "HEAD:main"]);
            }
        }
        commit(&base.join("two"), theirs, "theirs");
        git(&base.join("two"), &["push", "origin", "HEAD:main"]);
        commit(&base.join("one"), ours, "ours");
        let root = base.join("one");
        (dir, root)
    }

    #[test]
    fn a_diverged_pull_merges_and_keeps_unrelated_local_edits() {
        let (_dir, root) = diverged("theirs.txt", "ours.txt");
        std::fs::write(root.join("shared.txt"), "unfinished").unwrap();
        let actions = GitActions::open(&root).unwrap();
        let result = actions.pull_current_upstream();
        if actions.pull_strategy_configured("main").unwrap() {
            return; // The machine's own pull settings decide the outcome.
        }
        assert_eq!(result.unwrap(), "Pulled origin/main into main");
        assert!(root.join("theirs.txt").exists());
        assert_eq!(std::fs::read_to_string(root.join("shared.txt")).unwrap(), "unfinished");
        assert_eq!(actions.repo.head().unwrap().peel_to_commit().unwrap().parent_count(), 2);
        assert!(actions.push_current_upstream().is_ok());
    }

    #[test]
    fn a_conflicting_pull_leaves_the_merge_for_the_resolver() {
        let (_dir, root) = diverged("shared.txt", "shared.txt");
        let actions = GitActions::open(&root).unwrap();
        if actions.pull_strategy_configured("main").unwrap() {
            return;
        }
        assert_eq!(actions.pull_current_upstream().unwrap_err(), PULL_CONFLICTS);
        assert_eq!(actions.repo.state(), git2::RepositoryState::Merge);
    }
}
