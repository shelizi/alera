//! `DiffFile::mode` panics on a mode git2 does not know, and libgit2 reports
//! such a mode (0o120644) for a symbolic link in a Windows worktree.

use std::path::Path;

use git2::{DiffFile, FileMode};

/// The mode of a side that libgit2 read from the worktree. A link is told
/// apart on disk before any mode is asked for. Sides read from a tree or the
/// index hold stored modes and do not need this.
pub fn worktree_file_mode(file: &DiffFile<'_>, workdir: Option<&Path>) -> FileMode {
    let linked = workdir.zip(file.path()).is_some_and(|(workdir, path)| {
        let found = workdir.join(path).symlink_metadata();
        found.is_ok_and(|found| found.file_type().is_symlink())
    });
    if linked {
        FileMode::Link
    } else {
        file.mode()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_in_the_worktree_is_told_apart_without_a_panic() {
        let folder = tempfile::tempdir().unwrap();
        let repo = git2::Repository::init(folder.path()).unwrap();
        std::fs::write(folder.path().join("file.txt"), "one\n").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(Path::new("file.txt")).unwrap();
        index.write().unwrap();
        std::fs::remove_file(folder.path().join("file.txt")).unwrap();
        #[cfg(unix)]
        let linked = std::os::unix::fs::symlink("elsewhere", folder.path().join("file.txt"));
        // Making a link needs a right that not every Windows user has.
        #[cfg(windows)]
        let linked =
            std::os::windows::fs::symlink_file("elsewhere", folder.path().join("file.txt"));
        if linked.is_err() {
            return;
        }
        let mut options = git2::DiffOptions::new();
        options.include_typechange(true);
        let diff = repo
            .diff_index_to_workdir(Some(&index), Some(&mut options))
            .unwrap();
        for delta in diff.deltas() {
            let mode = worktree_file_mode(&delta.new_file(), repo.workdir());
            assert_eq!(mode, FileMode::Link);
        }
        assert!(diff.deltas().len() > 0);
    }
}
