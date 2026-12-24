//! Added and removed line counts for Source Control rows. They are read after
//! the change list is on screen, because every changed file has to be diffed.

use crate::git_inspect::{GitChangeArea, MAX_CHANGES};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Larger files show no count, as binary files do.
const MAX_FILE_BYTES: i64 = 1024 * 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GitLineStats {
    pub added: usize,
    pub removed: usize,
}

pub type GitLineStatsMap = HashMap<(GitChangeArea, PathBuf), GitLineStats>;

pub fn load_line_stats(workspace: &Path) -> Result<GitLineStatsMap, String> {
    let repo = git2::Repository::discover(workspace).map_err(|error| error.to_string())?;
    let mut stats = HashMap::new();
    let head = repo.head().ok().and_then(|head| head.peel_to_tree().ok());
    let mut options = git2::DiffOptions::new();
    options.context_lines(0).max_size(MAX_FILE_BYTES);
    let mut staged = repo.diff_tree_to_index(head.as_ref(), None, Some(&mut options))
        .map_err(|error| error.to_string())?;
    staged.find_similar(None).map_err(|error| error.to_string())?;
    collect(&staged, |_| GitChangeArea::Staged, &mut stats)?;
    options.include_untracked(true).recurse_untracked_dirs(true).show_untracked_content(true);
    let mut working = repo.diff_index_to_workdir(None, Some(&mut options)).map_err(|error| error.to_string())?;
    let mut similar = git2::DiffFindOptions::new();
    similar.renames(true).for_untracked(true);
    working.find_similar(Some(&mut similar)).map_err(|error| error.to_string())?;
    collect(&working, |status| match status {
        git2::Delta::Untracked => GitChangeArea::Untracked,
        _ => GitChangeArea::Changes,
    }, &mut stats)?;
    Ok(stats)
}

fn collect(
    diff: &git2::Diff<'_>,
    area: impl Fn(git2::Delta) -> GitChangeArea,
    stats: &mut GitLineStatsMap,
) -> Result<(), String> {
    for (index, delta) in diff.deltas().enumerate().take(MAX_CHANGES) {
        let Some(path) = delta.new_file().path().or_else(|| delta.old_file().path()) else { continue };
        // A file that disappears while it is read simply has no count.
        let Ok(Some(patch)) = git2::Patch::from_diff(diff, index) else { continue };
        let (_, added, removed) = patch.line_stats().map_err(|error| error.to_string())?;
        if added + removed > 0 {
            stats.insert((area(delta.status()), path.to_path_buf()), GitLineStats { added, removed });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_are_kept_per_area() {
        let dir = tempfile::tempdir().unwrap();
        let repo = git2::Repository::init(dir.path()).unwrap();
        repo.config().unwrap().set_bool("core.autocrlf", false).unwrap();
        let file = dir.path().join("a.txt");
        std::fs::write(&file, "one\ntwo\n").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(Path::new("a.txt")).unwrap();
        index.write().unwrap();
        std::fs::write(&file, "one\nthree\nfour\n").unwrap();
        std::fs::create_dir(dir.path().join("new")).unwrap();
        std::fs::write(dir.path().join("new/b.txt"), "x\n").unwrap();
        std::fs::write(dir.path().join("image.bin"), [0u8, 1, 2]).unwrap();
        let stats = load_line_stats(dir.path()).unwrap();
        let get = |area, path: &str| stats.get(&(area, PathBuf::from(path))).map(|stats| (stats.added, stats.removed));
        assert_eq!(get(GitChangeArea::Staged, "a.txt"), Some((2, 0)));
        assert_eq!(get(GitChangeArea::Changes, "a.txt"), Some((2, 1)));
        assert_eq!(get(GitChangeArea::Untracked, "new/b.txt"), Some((1, 0)));
        assert_eq!(stats.len(), 3);
    }
}
