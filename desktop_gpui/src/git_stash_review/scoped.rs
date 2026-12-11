//! Reviewed Stash operations bound to an exact Source Control worktree.
use super::{StashRestoreMode, StashTarget};
use crate::git_inspect::{GitChangeArea, GitChangeRow, GitSnapshot, GitSourceControlScope};
use alera_core::git::{
    git_stash_apply_args, git_stash_check_drop, git_stash_drop_exact,
    git_stash_save_tracked, git_stash_state, GitStashPreview, GitStashState,
};
use alera_core::git_cli::git_in_dir;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScopedStashRepository {
    scope: GitSourceControlScope,
    metadata: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScopedStashSavePlan {
    repository: ScopedStashRepository,
    branch: String,
    head_oid: String,
    rows: Vec<GitChangeRow>,
}

impl ScopedStashSavePlan {
    pub fn repository(&self) -> &ScopedStashRepository { &self.repository }
    pub fn rows(&self) -> &[GitChangeRow] { &self.rows }
}

impl ScopedStashRepository {
    pub fn new(scope: &GitSourceControlScope) -> Result<Self, String> {
        let repo = scope.open_repository()?;
        let metadata = dunce::canonicalize(repo.path()).map_err(|e| e.to_string())?;
        Ok(Self { scope: scope.clone(), metadata })
    }

    pub fn scope(&self) -> &GitSourceControlScope { &self.scope }

    fn root(&self) -> &Path { self.scope.repository_root() }

    fn validate(&self) -> Result<(), String> {
        let repo = self.scope.open_repository()?;
        if dunce::canonicalize(repo.path()).ok().as_ref() != Some(&self.metadata) {
            return Err("Git metadata changed; reopen Stash".into());
        }
        Ok(())
    }

    pub fn state(&self) -> Result<GitStashState, String> {
        self.validate()?;
        git_stash_state(self.root()).map_err(|e| e.to_string())
    }

    pub fn preview(&self, target: &StashTarget) -> Result<GitStashPreview, String> {
        self.validate()?;
        target.preview(self.root())
    }

    /// Repository-wide save reviews the full, unfiltered tracked row set,
    /// never the currently visible filter or selected subset.
    pub fn prepare_save(&self) -> Result<ScopedStashSavePlan, String> {
        let state = self.state()?;
        if state.operation_in_progress || !state.tracked_changes {
            return Err("Finish the current Git operation; tracked changes are required".into());
        }
        let branch = state.branch.ok_or("Select a local branch before stashing")?;
        let head_oid = state.head_oid.ok_or("The current branch has no commit")?;
        let snapshot = GitSnapshot::load_scoped(&self.scope)?;
        let all = snapshot.visible_rows("");
        if snapshot.truncated || snapshot.branch != branch
            || all.iter().any(|r| r.area == GitChangeArea::Conflicts) {
            return Err("Refresh a complete, conflict-free Source Control snapshot first".into());
        }
        let rows: Vec<_> = all.into_iter().filter(|r| r.area != GitChangeArea::Untracked).collect();
        if rows.is_empty() {
            return Err("No reviewed tracked changes".into());
        }
        Ok(ScopedStashSavePlan { repository: self.clone(), branch, head_oid, rows })
    }

    pub fn save(&self, plan: &ScopedStashSavePlan, message: &str) -> Result<String, String> {
        if &self.prepare_save()? != plan {
            return Err("Tracked changes, branch or repository changed; review Stash again".into());
        }
        self.validate()?;
        let message = if message.trim().is_empty() { "Alera Native tracked changes" } else { message };
        let oid = git_stash_save_tracked(self.root(), &plan.branch, &plan.head_oid, message)
            .map_err(|e| e.to_string())?;
        Ok(format!("Saved tracked changes to stash {} (untracked files kept)", &oid[..8]))
    }

    /// Apply exact immutable OID with the saved index; use explicit metadata
    /// and worktree arguments rather than letting Git discover a parent.
    /// Pop uses the shared lock-protected exact-OID removal only after apply.
    pub fn restore(&self, target: &StashTarget, mode: StashRestoreMode) -> Result<String, String> {
        self.validate()?;
        if mode == StashRestoreMode::Pop {
            git_stash_check_drop(self.root(), &target.branch, &target.head_oid, &target.oid)
                .map_err(|e| e.to_string())?;
        }
        let args = git_stash_apply_args(self.root(), &target.branch, &target.head_oid, &target.oid)
            .map_err(|e| e.to_string())?;
        self.validate()?;
        let metadata = self.metadata.to_str().ok_or("Non-Unicode Git metadata path")?;
        let root = self.root().to_str().ok_or("Non-Unicode Git worktree path")?;
        let mut exact = vec!["--git-dir", metadata, "--work-tree", root];
        exact.extend(args.iter().map(String::as_str));
        git_in_dir(self.root(), &exact)
            .map_err(|e| format!("Apply failed; stash was not removed. Review Git status for conflicts: {e}"))?;
        if mode == StashRestoreMode::Apply {
            return Ok(format!("Applied stash {}; original retained and index restored", target.oid));
        }
        let removal = self.validate().and_then(|()| {
            git_stash_drop_exact(self.root(), &target.branch, &target.head_oid, &target.oid)
                .map_err(|e| e.to_string())
        });
        match removal {
            Ok(()) => Ok(format!("Restored and popped stash {}", target.oid)),
            Err(e) => Ok(format!("Applied stash {}, but removal could not be confirmed: {e}. Refresh before further actions; do not apply again.", target.oid)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn fixture_repo(root: &Path) {
        fs::create_dir_all(root).unwrap();
        let git = |args: &[&str]| git_in_dir(root, args).unwrap();
        git(&["init", "--initial-branch=main"]);
        git(&["config", "user.name", "Fixture"]);
        git(&["config", "user.email", "fixture@example.invalid"]);
        git(&["config", "core.autocrlf", "false"]);
        git(&["config", "commit.gpgsign", "false"]);
        fs::write(root.join("same.txt"), "base\n").unwrap();
        fs::write(root.join("extra.txt"), "base\n").unwrap();
        git(&["add", "--", "same.txt", "extra.txt"]);
        git(&["commit", "-m", "initial"]);
    }

    fn fixture() -> (tempfile::TempDir, PathBuf, PathBuf, ScopedStashRepository) {
        let dir = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        fixture_repo(&root);
        let child = root.join("nested");
        fixture_repo(&child);
        let scope = GitSourceControlScope::new(&root, Some(Path::new("nested"))).unwrap();
        let repository = ScopedStashRepository::new(&scope).unwrap();
        (dir, root, child, repository)
    }

    fn save(repo: &ScopedStashRepository, file: &Path, message: &str) -> String {
        fs::write(file, format!("{message}\n")).unwrap();
        let plan = repo.prepare_save().unwrap();
        repo.save(&plan, message).unwrap();
        repo.state().unwrap().items[0].oid.clone()
    }

    #[test]
    fn scoped_stash_save_preview_apply_preserves_parent_and_untracked() {
        let (_dir, root, child, repo) = fixture();
        let parent = ScopedStashRepository::new(&GitSourceControlScope::new(&root, None).unwrap()).unwrap();
        let parent_oid = save(&parent, &root.join("same.txt"), "parent stash");
        fs::write(root.join("same.txt"), "parent dirty\n").unwrap();
        let parent_index = fs::read(root.join(".git/index")).unwrap();
        fs::write(child.join("same.txt"), "staged\n").unwrap();
        git_in_dir(&child, &["add", "same.txt"]).unwrap();
        fs::write(child.join("same.txt"), "working\n").unwrap();
        fs::write(child.join("private.txt"), "keep\n").unwrap();
        let plan = repo.prepare_save().unwrap();
        assert_eq!(plan.rows().len(), 2);
        assert!(plan.rows().iter().all(|r| r.relative == Path::new("same.txt")));
        repo.save(&plan, "first").unwrap();
        let first = repo.state().unwrap().items[0].oid.clone();
        assert_eq!(fs::read_to_string(child.join("same.txt")).unwrap(), "base\n");
        let second = save(&repo, &child.join("same.txt"), "second");
        let target = StashTarget::from_listing(&repo.state().unwrap(), &first).unwrap();
        let preview = repo.preview(&target).unwrap();
        assert!(preview.staged_patch.contains("+staged"));
        assert!(preview.unstaged_patch.contains("+working"));
        assert!(repo.restore(&target, StashRestoreMode::Apply).unwrap().contains("retained"));
        assert_eq!(fs::read_to_string(child.join("same.txt")).unwrap(), "working\n");
        assert_eq!(git_in_dir(&child, &["show", ":same.txt"]).unwrap(), "staged\n");
        assert_eq!(fs::read_to_string(child.join("private.txt")).unwrap(), "keep\n");
        assert_eq!(repo.state().unwrap().items.iter().map(|i| i.oid.as_str()).collect::<Vec<_>>(), vec![second.as_str(), first.as_str()]);
        assert_eq!(parent.state().unwrap().items[0].oid, parent_oid);
        assert_eq!(fs::read(root.join(".git/index")).unwrap(), parent_index);
        assert_eq!(fs::read_to_string(root.join("same.txt")).unwrap(), "parent dirty\n");
    }

    #[test]
    fn scoped_stash_pop_exact_older_oid_after_list_shifts() {
        let (_dir, root, child, repo) = fixture();
        let first = save(&repo, &child.join("same.txt"), "first");
        let second = save(&repo, &child.join("same.txt"), "second");
        let target = StashTarget::from_listing(&repo.state().unwrap(), &first).unwrap();
        let third = save(&repo, &child.join("same.txt"), "third");
        assert!(repo.restore(&target, StashRestoreMode::Pop).unwrap().contains("popped"));
        assert_eq!(fs::read_to_string(child.join("same.txt")).unwrap(), "first\n");
        assert_eq!(repo.state().unwrap().items.into_iter().map(|i| i.oid).collect::<Vec<_>>(), vec![third, second]);
        assert_eq!(fs::read_to_string(root.join("same.txt")).unwrap(), "base\n");
    }

    #[test]
    fn scoped_stash_refuses_stale_save_dirty_restore_and_removed_root() {
        let (_dir, root, child, repo) = fixture();
        let first = save(&repo, &child.join("same.txt"), "first");
        let target = StashTarget::from_listing(&repo.state().unwrap(), &first).unwrap();
        fs::write(child.join("same.txt"), "keep edits\n").unwrap();
        let plan = repo.prepare_save().unwrap();
        fs::write(child.join("extra.txt"), "new dirty\n").unwrap();
        assert!(repo.save(&plan, "stale").is_err());
        assert!(repo.restore(&target, StashRestoreMode::Pop).is_err());
        assert_eq!(repo.state().unwrap().items.len(), 1);
        assert_eq!(fs::read_to_string(child.join("same.txt")).unwrap(), "keep edits\n");
        fs::rename(child.join(".git"), child.join(".retired-git")).unwrap();
        assert!(repo.state().is_err());
        assert!(repo.preview(&target).is_err());
        assert!(repo.restore(&target, StashRestoreMode::Pop).is_err());
        assert!(repo.save(&plan, "missing").is_err());
        assert_eq!(fs::read_to_string(root.join("same.txt")).unwrap(), "base\n");
        assert_eq!(fs::read_to_string(child.join("extra.txt")).unwrap(), "new dirty\n");
    }
}
