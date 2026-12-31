//! What a piece of work changed in a worktree: its state is remembered when
//! the work begins and compared when it ends. Commits made meanwhile count,
//! and so does what is not committed. Ignored files do not.
use super::{open_repo, GitError, GitErrorKind};
use git2::{DiffOptions, ErrorCode, ObjectType, Oid, Patch, Repository, StatusOptions, StatusShow};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, Instant};

pub const MAX_WORK_FILES: usize = 50;
pub const MAX_WORK_DIFF_BYTES: usize = 64 * 1024;
/// A worktree with more open files than this gets no comparison.
const MAX_OPEN: usize = 5000;
/// Larger files are only told apart by size and time, and count as binary.
const MAX_READ_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkSnapshot {
    /// None before the first commit.
    pub head: Option<String>,
    /// What was not committed, with an ID of its content.
    pub open: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkFile {
    pub path: String,
    pub added: usize,
    pub removed: usize,
    /// A unified diff, empty for a binary file.
    pub diff: String,
    pub truncated: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkChanges {
    pub files: Vec<WorkFile>,
    /// Changed files that are not in the list.
    pub more: usize,
}

/// None when there is nothing to compare with later.
pub fn work_snapshot(path: &str) -> Result<Option<WorkSnapshot>, GitError> {
    let repo = match open_repo(path) {
        Ok(repo) => repo,
        Err(error) if error.kind == GitErrorKind::NotARepository => return Ok(None),
        Err(error) => return Err(error),
    };
    let head = match repo.head().and_then(|head| head.peel_to_commit()) {
        Ok(commit) => Some(commit.id().to_string()),
        Err(error) if matches!(error.code(), ErrorCode::UnbornBranch | ErrorCode::NotFound) => None,
        Err(error) => return Err(GitError::from_git2(error)),
    };
    let mut options = StatusOptions::new();
    options
        .show(StatusShow::IndexAndWorkdir)
        .include_untracked(true)
        .recurse_untracked_dirs(true)
        .exclude_submodules(true);
    let statuses = repo
        .statuses(Some(&mut options))
        .map_err(GitError::from_git2)?;
    let statuses = statuses
        .iter()
        .filter(|entry| !super::status_entry_is_ignored_junction(&repo, entry))
        .collect::<Vec<_>>();
    if statuses.len() > MAX_OPEN {
        return Ok(None);
    }
    let open = statuses
        .into_iter()
        .map(|entry| {
            let path = String::from_utf8_lossy(entry.path_bytes()).into_owned();
            let content = content_id(&repo, &path);
            (path, content)
        })
        .collect();
    Ok(Some(WorkSnapshot { head, open }))
}

/// Empty for a file that is not there.
fn content_id(repo: &Repository, path: &str) -> String {
    let Some(file) = repo.workdir().map(|root| root.join(path)) else {
        return String::new();
    };
    let Ok(info) = std::fs::symlink_metadata(&file) else {
        return String::new();
    };
    if info.len() > MAX_READ_BYTES || !info.is_file() {
        let changed = info.modified().ok().and_then(|at| {
            let since = at.duration_since(std::time::UNIX_EPOCH).ok()?;
            Some(since.as_nanos())
        });
        return format!("{}:{}", info.len(), changed.unwrap_or_default());
    }
    Oid::hash_file(ObjectType::Blob, &file).map_or_else(|_| String::new(), |id| id.to_string())
}

/// Where the time of a comparison went. Only numbers, so it can be logged.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WorkCost {
    /// To find which files differ.
    pub scan: Duration,
    /// To read them.
    pub compare: Duration,
    pub differing: usize,
    /// Files that were open at the start and are read to see whether they
    /// changed again.
    pub hashed: usize,
}

/// What differs from `before`. A file that was already open then counts only
/// when its content changed again.
pub fn work_since(path: &str, before: &WorkSnapshot) -> Result<WorkChanges, GitError> {
    work_since_with_cost(path, before).map(|(found, _)| found)
}

pub fn work_since_with_cost(
    path: &str,
    before: &WorkSnapshot,
) -> Result<(WorkChanges, WorkCost), GitError> {
    let repo = open_repo(path)?;
    let mut cost = WorkCost::default();
    let found = changes(&repo, before, &mut cost).map_err(GitError::from_git2)?;
    Ok((found, cost))
}

fn changes(
    repo: &Repository,
    before: &WorkSnapshot,
    cost: &mut WorkCost,
) -> Result<WorkChanges, git2::Error> {
    let started = Instant::now();
    let tree = match &before.head {
        Some(id) => Some(repo.find_commit(Oid::from_str(id)?)?.tree()?),
        None => None,
    };
    let mut options = DiffOptions::new();
    options
        .include_untracked(true)
        .recurse_untracked_dirs(true)
        .show_untracked_content(true)
        .ignore_submodules(true)
        .max_size(MAX_READ_BYTES as i64);
    let diff = repo.diff_tree_to_workdir_with_index(tree.as_ref(), Some(&mut options))?;
    cost.scan = started.elapsed();
    cost.differing = diff.deltas().len();
    let mut found = WorkChanges::default();
    for (index, delta) in diff.deltas().enumerate() {
        let file = delta.new_file().path_bytes();
        let Some(file) = file.or_else(|| delta.old_file().path_bytes()) else {
            continue;
        };
        let path = String::from_utf8_lossy(file).into_owned();
        if super::is_directory_junction(repo, &path)
            && repo
                .status_file(Path::new(&path))
                .is_ok_and(|status| super::is_ignored_junction(repo, &path, status))
        {
            continue;
        }
        if let Some(content) = before.open.get(&path) {
            cost.hashed += 1;
            if *content == content_id(repo, &path) {
                continue;
            }
        }
        if found.files.len() == MAX_WORK_FILES {
            found.more += 1;
            continue;
        }
        let mut file = WorkFile {
            path,
            added: 0,
            removed: 0,
            diff: String::new(),
            truncated: false,
        };
        if let Some(mut patch) = Patch::from_diff(&diff, index)? {
            let (_, added, removed) = patch.line_stats()?;
            (file.added, file.removed) = (added, removed);
            if patch.num_hunks() > 0 {
                (file.diff, file.truncated) = shorten(&String::from_utf8_lossy(&patch.to_buf()?));
            }
        }
        found.files.push(file);
    }
    cost.compare = started.elapsed().saturating_sub(cost.scan);
    Ok(found)
}

/// Ends with a whole line.
fn shorten(text: &str) -> (String, bool) {
    if text.len() <= MAX_WORK_DIFF_BYTES {
        return (text.to_owned(), false);
    }
    let mut end = MAX_WORK_DIFF_BYTES;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let end = text[..end].rfind('\n').map_or(end, |at| at + 1);
    (text[..end].to_owned(), true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use git2::Signature;

    fn commit(repo: &Repository, files: &[&str]) {
        let mut index = repo.index().unwrap();
        for file in files {
            index.add_path(std::path::Path::new(file)).unwrap();
        }
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let who = Signature::now("Worker", "worker@example.com").unwrap();
        let parent = repo.head().ok().map(|head| head.peel_to_commit().unwrap());
        let parents: Vec<_> = parent.iter().collect();
        repo.commit(Some("HEAD"), &who, &who, "work", &tree, &parents)
            .unwrap();
    }

    fn names(found: &WorkChanges) -> Vec<(&str, usize, usize)> {
        let file = |file: &'_ WorkFile| (file.added, file.removed);
        found
            .files
            .iter()
            .map(|item| (item.path.as_str(), file(item).0, file(item).1))
            .collect()
    }

    #[test]
    fn only_what_changed_since_the_start_counts() {
        let dir = tempfile::tempdir().unwrap();
        let repo = Repository::init(dir.path()).unwrap();
        let path = dir.path().to_str().unwrap();
        let write = |name: &str, text: &str| std::fs::write(dir.path().join(name), text).unwrap();
        assert_eq!(work_snapshot(path).unwrap().unwrap().head, None);
        write(".gitignore", "*.log\n");
        for name in ["kept.txt", "open.txt", "again.txt", "gone.txt"] {
            write(name, "one\ntwo\n");
        }
        commit(
            &repo,
            &[
                ".gitignore",
                "kept.txt",
                "open.txt",
                "again.txt",
                "gone.txt",
            ],
        );
        // From before the start: two edits and a new file.
        write("open.txt", "one\nmine\n");
        write("again.txt", "one\nmine\n");
        write("draft.txt", "draft\n");
        let before = work_snapshot(path).unwrap().unwrap();
        assert_eq!(before.open.len(), 3);
        assert_eq!(work_since(path, &before).unwrap(), WorkChanges::default());

        write("kept.txt", "one\ntwo\nthree\n");
        commit(&repo, &["kept.txt"]);
        write("again.txt", "one\nother\n");
        write("new.txt", "a\nb\n");
        write("noise.log", "x\n");
        std::fs::remove_file(dir.path().join("gone.txt")).unwrap();
        let (found, cost) = work_since_with_cost(path, &before).unwrap();
        // The three that were open at the start are read again.
        assert_eq!((cost.differing, cost.hashed), (6, 3));
        assert_eq!(
            names(&found),
            [
                ("again.txt", 1, 1),
                ("gone.txt", 0, 2),
                ("kept.txt", 1, 0),
                ("new.txt", 2, 0)
            ]
        );
        assert!(found.files[2].diff.contains("+three"));
        assert_eq!(found.more, 0);
        // It survives being stored.
        let text = serde_json::to_string(&before).unwrap();
        assert_eq!(serde_json::from_str::<WorkSnapshot>(&text).unwrap(), before);
    }

    #[test]
    fn committed_deletion_does_not_fail_when_the_old_path_has_no_status() {
        let dir = tempfile::tempdir().unwrap();
        let repo = Repository::init(dir.path()).unwrap();
        let root = repo.workdir().unwrap();
        std::fs::write(root.join("gone.txt"), "one\ntwo\n").unwrap();
        commit(&repo, &["gone.txt"]);
        let before = work_snapshot(root.to_str().unwrap()).unwrap().unwrap();

        std::fs::remove_file(root.join("gone.txt")).unwrap();
        let mut index = repo.index().unwrap();
        index.remove_path(Path::new("gone.txt")).unwrap();
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let parent = repo.head().unwrap().peel_to_commit().unwrap();
        let who = Signature::now("Worker", "worker@example.com").unwrap();
        repo.commit(Some("HEAD"), &who, &who, "delete file", &tree, &[&parent])
            .unwrap();

        let found = work_since(root.to_str().unwrap(), &before).unwrap();
        assert_eq!(names(&found), [("gone.txt", 0, 2)]);
    }

    #[test]
    fn long_lists_and_long_files_are_cut() {
        let dir = tempfile::tempdir().unwrap();
        Repository::init(dir.path()).unwrap();
        let path = dir.path().to_str().unwrap();
        let before = work_snapshot(path).unwrap().unwrap();
        for n in 0..MAX_WORK_FILES + 3 {
            std::fs::write(dir.path().join(format!("{n:03}.txt")), "x\n").unwrap();
        }
        std::fs::write(dir.path().join("000.txt"), "line of text\n".repeat(20_000)).unwrap();
        std::fs::write(dir.path().join("001.txt"), [0u8, 1, 2, 0]).unwrap();
        let found = work_since(path, &before).unwrap();
        assert_eq!((found.files.len(), found.more), (MAX_WORK_FILES, 3));
        let long = &found.files[0];
        assert!(long.truncated && long.diff.len() <= MAX_WORK_DIFF_BYTES);
        assert!(long.diff.ends_with('\n') && long.added == 20_000);
        assert_eq!(
            (found.files[1].added, found.files[1].diff.as_str()),
            (0, "")
        );
    }

    #[test]
    fn a_plain_folder_has_no_snapshot() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(work_snapshot(dir.path().to_str().unwrap()).unwrap(), None);
    }
}
