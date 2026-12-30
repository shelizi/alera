//! Classic's Discard for one reviewed selection: tracked edits go back to the
//! index, untracked files leave the working tree. Unlike Classic, untracked
//! files move to the OS trash, so a mistaken Discard stays recoverable.

use super::{send_file_to_os_trash, GitActions};
use git2::Status;
use std::collections::BTreeSet;
use std::path::PathBuf;

/// Windows limits one command line to 32,767 characters.
const RESTORE_ARGUMENT_BYTES: usize = 24_000;

impl GitActions {
    /// Every path is checked before the first change, so a stale selection
    /// never leaves half of a batch discarded.
    pub fn discard_changes(&self, tracked: &[PathBuf], untracked: &[PathBuf]) -> Result<usize, String> {
        if tracked.is_empty() && untracked.is_empty() {
            return Err("Select at least one change to discard".into());
        }
        let untracked = self.discardable_untracked(untracked)?;
        let mut count = 0;
        let index = self.repo.index().map_err(|error| error.to_string())?;
        let (submodules, files): (Vec<_>, Vec<_>) = tracked.iter().cloned()
            .partition(|path| path.components().all(|part| matches!(part, std::path::Component::Normal(_)))
                && index.get_path(path, 0).is_some_and(|entry| entry.mode & 0o170000 == 0o160000));
        for path in &submodules {
            crate::git_submodules::reset_submodule_to_index(&self.repo, path)?;
            count += 1;
        }
        if !files.is_empty() {
            count += self.discard_unstaged_tracked(&files)?;
        }
        for path in &untracked {
            send_file_to_os_trash(&self.root.join(path)).map_err(|error| {
                format!("Discard stopped after {count} file(s); the rest are unchanged: {error}")
            })?;
            count += 1;
        }
        Ok(count)
    }

    fn discardable_untracked(&self, paths: &[PathBuf]) -> Result<BTreeSet<PathBuf>, String> {
        let mut unique = BTreeSet::new();
        let index = self.repo.index().map_err(|error| error.to_string())?;
        for path in paths {
            // A link is discarded as itself and never followed.
            let link = std::fs::symlink_metadata(self.root.join(path)).is_ok_and(|entry| entry.file_type().is_symlink());
            let path = if link { self.index_relative(path, &index)? } else { self.relative(path, false)? };
            let status = self.repo.status_file(&path).map_err(|error| error.to_string())?;
            if status != Status::WT_NEW {
                return Err(format!("{} is no longer untracked; refresh Source Control", path.display()));
            }
            let metadata = std::fs::symlink_metadata(self.root.join(&path)).map_err(|error| error.to_string())?;
            if !metadata.file_type().is_file() && !metadata.file_type().is_symlink() {
                return Err(format!("{} is not a regular file", path.display()));
            }
            unique.insert(path);
        }
        Ok(unique)
    }
}

/// Split exact pathspecs so that no single Git command exceeds the OS limit.
pub(super) fn restore_batches(paths: &[String]) -> Vec<&[String]> {
    let mut batches = Vec::new();
    let mut start = 0;
    let mut bytes = 0;
    for (index, path) in paths.iter().enumerate() {
        // Quotes and the separating space count toward the command line.
        let size = path.len() + 3;
        if bytes + size > RESTORE_ARGUMENT_BYTES && index > start {
            batches.push(&paths[start..index]);
            start = index;
            bytes = 0;
        }
        bytes += size;
    }
    if start < paths.len() {
        batches.push(&paths[start..]);
    }
    batches
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn repository() -> (tempfile::TempDir, PathBuf, git2::Repository) {
        let dir = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        let repo = git2::Repository::init(&root).unwrap();
        repo.config().unwrap().set_bool("core.autocrlf", false).unwrap();
        fs::write(root.join("tracked.txt"), "old\n").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(std::path::Path::new("tracked.txt")).unwrap();
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let author = git2::Signature::now("Test", "test@example.invalid").unwrap();
        repo.commit(Some("HEAD"), &author, &author, "base", &tree, &[]).unwrap();
        drop(tree);
        (dir, root, repo)
    }

    #[test]
    fn a_stale_untracked_path_leaves_the_tracked_edit_alone() {
        let (_dir, root, _repo) = repository();
        fs::write(root.join("tracked.txt"), "new\n").unwrap();
        let actions = GitActions::open(&root).unwrap();
        assert!(actions.discard_changes(&["tracked.txt".into()], &["gone.txt".into()]).is_err());
        assert!(actions.discard_changes(&[], &["tracked.txt".into()]).is_err());
        assert_eq!(fs::read_to_string(root.join("tracked.txt")).unwrap(), "new\n");
        assert_eq!(actions.discard_changes(&["tracked.txt".into()], &[]).unwrap(), 1);
        assert_eq!(fs::read_to_string(root.join("tracked.txt")).unwrap(), "old\n");
    }

    /// Only the check runs here: a test must not fill the user's trash.
    #[test]
    fn an_untracked_link_can_be_discarded_but_nothing_behind_it() {
        let (_dir, root, _repo) = repository();
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("file.txt"), "x").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(outside.path(), root.join("link")).unwrap();
        #[cfg(windows)]
        assert!(
            alera_core::child_process::windowless_command("cmd")
                .args(["/d", "/c", "mklink", "/J"])
                .arg(root.join("link"))
                .arg(outside.path())
                .output()
                .unwrap()
                .status
                .success()
        );
        let actions = GitActions::open(&root).unwrap();
        let shown = crate::git_inspect::read_file_diff_page_for_area(
            &root, std::path::Path::new("link"), crate::git_inspect::GitChangeArea::Untracked, 0).unwrap();
        assert!(shown.text.contains('\u{2192}'), "{shown:?}");
        assert_eq!(actions.discardable_untracked(&["link".into()]).unwrap().len(), 1);
        assert!(actions.discardable_untracked(&["link/file.txt".into()]).is_err());
        assert!(actions.discardable_untracked(&["../outside".into()]).is_err());
    }

    #[test]
    fn restore_batches_keep_every_path_in_order_within_the_limit() {
        let paths = (0..900).map(|index| format!("src/{index:0>60}.rs")).collect::<Vec<_>>();
        let batches = restore_batches(&paths);
        assert!(batches.len() > 1);
        assert_eq!(batches.concat(), paths);
        for batch in batches {
            assert!(batch.iter().map(|path| path.len() + 3).sum::<usize>() <= RESTORE_ARGUMENT_BYTES);
        }
        assert!(restore_batches(&[]).is_empty());
    }
}
