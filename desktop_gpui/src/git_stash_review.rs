//! GPUI stash review using the same exact-OID operations as the mobile Host.
use alera_core::git::{
    git_stash_apply_args, git_stash_check_drop, git_stash_drop_exact,
    git_stash_preview, git_stash_state, GitStashPreview, GitStashState,
};
use alera_core::git_cli::git_in_dir;
use std::path::Path;

mod scoped;
pub use scoped::{ScopedStashRepository, ScopedStashSavePlan};

#[derive(Clone, Debug)]
pub struct StashTarget {
    pub branch: String,
    pub head_oid: String,
    pub oid: String,
}

impl StashTarget {
    pub fn from_listing(list: &GitStashState, oid: &str) -> Result<Self, String> {
        if !list.items.iter().any(|entry| entry.oid == oid) {
            return Err("Stash is not in the reviewed list; refresh first".into());
        }
        let branch = list.branch.clone().ok_or("Select a local branch before restoring a stash")?;
        let head_oid = list.head_oid.clone().ok_or("The current branch has no commit")?;
        Ok(Self { branch, head_oid, oid: oid.to_owned() })
    }

    pub fn preview(&self, root: &Path) -> Result<GitStashPreview, String> {
        let current = git_stash_state(root).map_err(|error| error.to_string())?;
        if current.branch.as_deref() != Some(self.branch.as_str())
            || current.head_oid.as_deref() != Some(self.head_oid.as_str())
        {
            return Err("Branch or HEAD changed; reopen the stash list".into());
        }
        git_stash_preview(root, &self.oid).map_err(|error| error.to_string())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StashRestoreMode {
    Apply,
    Pop,
}

/// Apply by immutable commit ID with --index. Pop removes the exact stash
/// only after successful apply. A removal failure is partial success.
pub fn restore_reviewed_stash(root: &Path, target: &StashTarget, mode: StashRestoreMode) -> Result<String, String> {
    if mode == StashRestoreMode::Pop {
        git_stash_check_drop(root, &target.branch, &target.head_oid, &target.oid)
            .map_err(|error| error.to_string())?;
    }
    let args = git_stash_apply_args(root, &target.branch, &target.head_oid, &target.oid)
        .map_err(|error| error.to_string())?;
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    git_in_dir(root, &args)
        .map_err(|error| format!("Apply failed; stash was not removed. Review Git status for conflicts: {error}"))?;
    if mode == StashRestoreMode::Apply {
        return Ok(format!("Applied stash {}; original retained and index restored", target.oid));
    }
    match git_stash_drop_exact(root, &target.branch, &target.head_oid, &target.oid) {
        Ok(()) => Ok(format!("Restored and popped stash {}", target.oid)),
        Err(error) => Ok(format!(
            "Applied stash {}, but removal could not be confirmed: {error}. Refresh before further actions; do not apply again.",
            target.oid
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alera_core::git::git_stash_save_tracked;
    use std::{fs, path::PathBuf};

    fn fixture() -> (tempfile::TempDir, PathBuf, String) {
        let dir = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        let git = |args: &[&str]| git_in_dir(&root, args).unwrap();
        git(&["init", "--initial-branch=main"]);
        git(&["config", "user.name", "Fixture"]);
        git(&["config", "user.email", "fixture@example.invalid"]);
        git(&["config", "core.autocrlf", "false"]);
        git(&["config", "commit.gpgsign", "false"]);
        fs::write(root.join("a.txt"), "original\n").unwrap();
        git(&["add", "a.txt"]);
        git(&["commit", "-m", "initial"]);
        let head = git_stash_state(&root).unwrap().head_oid.unwrap();
        (dir, root, head)
    }

    fn save(root: &Path, head: &str, message: &str) -> String {
        fs::write(root.join("a.txt"), format!("{message}\n")).unwrap();
        git_stash_save_tracked(root, "main", head, message).unwrap()
    }

    #[test]
    fn stash_review_apply_selected_older_entry_preserves_index_and_untracked() {
        let (_dir, root, head) = fixture();
        fs::write(root.join("a.txt"), "staged\n").unwrap();
        git_in_dir(&root, &["add", "a.txt"]).unwrap();
        fs::write(root.join("a.txt"), "unstaged\n").unwrap();
        let first = git_stash_save_tracked(&root, "main", &head, "first").unwrap();
        let second = save(&root, &head, "second");
        let target = StashTarget::from_listing(&git_stash_state(&root).unwrap(), &first).unwrap();
        let preview = target.preview(&root).unwrap();
        assert!(preview.staged_patch.contains("+staged"));
        assert!(preview.unstaged_patch.contains("+unstaged"));
        assert_eq!(fs::read_to_string(root.join("a.txt")).unwrap(), "original\n");
        let third = save(&root, &head, "third");
        fs::write(root.join("private.txt"), "keep\n").unwrap();
        assert!(restore_reviewed_stash(&root, &target, StashRestoreMode::Apply).unwrap().contains("retained"));
        assert_eq!(fs::read_to_string(root.join("a.txt")).unwrap(), "unstaged\n");
        assert_eq!(git_in_dir(&root, &["show", ":a.txt"]).unwrap(), "staged\n");
        assert_eq!(fs::read_to_string(root.join("private.txt")).unwrap(), "keep\n");
        let entries: Vec<_> = git_stash_state(&root).unwrap().items.into_iter().map(|entry| entry.oid).collect();
        assert_eq!(entries, vec![third, second, first]);
    }

    #[test]
    fn stash_review_pop_removes_only_selected_oid_after_list_shifts() {
        let (_dir, root, head) = fixture();
        let first = save(&root, &head, "first");
        let second = save(&root, &head, "second");
        let target = StashTarget::from_listing(&git_stash_state(&root).unwrap(), &first).unwrap();
        let third = save(&root, &head, "third");
        assert!(restore_reviewed_stash(&root, &target, StashRestoreMode::Pop).unwrap().contains("popped"));
        assert_eq!(fs::read_to_string(root.join("a.txt")).unwrap(), "first\n");
        let entries: Vec<_> = git_stash_state(&root).unwrap().items.into_iter().map(|entry| entry.oid).collect();
        assert_eq!(entries, vec![third, second]);
    }

    #[test]
    fn stash_review_refuses_dirty_stale_or_removed_target_without_consuming_stash() {
        let (_dir, root, head) = fixture();
        let first = save(&root, &head, "first");
        let second = save(&root, &head, "second");
        let list = git_stash_state(&root).unwrap();
        let target = StashTarget::from_listing(&list, &first).unwrap();
        assert!(StashTarget::from_listing(&list, &"f".repeat(40)).is_err());
        fs::write(root.join("a.txt"), "keep edits\n").unwrap();
        assert!(restore_reviewed_stash(&root, &target, StashRestoreMode::Pop).is_err());
        assert_eq!(fs::read_to_string(root.join("a.txt")).unwrap(), "keep edits\n");
        git_in_dir(&root, &["add", "a.txt"]).unwrap();
        git_in_dir(&root, &["commit", "-m", "advance"]).unwrap();
        assert!(target.preview(&root).is_err());
        assert!(restore_reviewed_stash(&root, &target, StashRestoreMode::Pop).is_err());
        let entries: Vec<_> = git_stash_state(&root).unwrap().items.into_iter().map(|entry| entry.oid).collect();
        assert_eq!(entries, vec![second, first]);
        git_in_dir(&root, &["stash", "drop", "stash@{1}"]).unwrap();
        let updated = git_stash_state(&root).unwrap();
        let removed = StashTarget { branch: "main".into(), head_oid: updated.head_oid.unwrap(), oid: target.oid };
        assert!(restore_reviewed_stash(&root, &removed, StashRestoreMode::Pop).is_err());
        assert_eq!(git_stash_state(&root).unwrap().items.len(), 1);
    }
}
