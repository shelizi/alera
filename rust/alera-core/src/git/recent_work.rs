//! What happened in a worktree since a moment: its commits, the files they
//! changed, and what is not committed. Reads only local data and never
//! fetches, so "pushed" is as of the last contact with the remote.
use super::{open_repo, read_head_branch_name, GitError, GitErrorKind};
use git2::{ErrorCode, Repository, Sort, Status, StatusOptions, StatusShow};
use serde::Serialize;
use std::collections::{BTreeMap, HashSet};

const MAX_COMMITS: usize = 50;
const MAX_FILES: usize = 200;
/// Commits looked at, because clocks differ and merges mix their order.
const MAX_WALK: usize = 2000;
const MAX_SUBJECT_CHARS: usize = 200;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitRecentCommit {
    pub id: String,
    pub subject: String,
    pub author: String,
    /// Seconds since 1970.
    pub committed_at: i64,
    /// Whether a branch of a remote is known to hold it.
    pub pushed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitRecentWork {
    pub branch: String,
    pub has_remote: bool,
    /// Newest first.
    pub commits: Vec<GitRecentCommit>,
    pub commit_count: usize,
    pub unpushed_count: usize,
    pub committed_files: Vec<String>,
    pub committed_file_count: usize,
    pub uncommitted_files: Vec<GitChangedFile>,
    pub uncommitted_file_count: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitChangedFile {
    pub path: String,
    pub change: &'static str,
}

fn unpushed(repo: &Repository, head: git2::Oid) -> Result<HashSet<git2::Oid>, git2::Error> {
    let mut walk = repo.revwalk()?;
    walk.push(head)?;
    walk.hide_glob("refs/remotes/*")?;
    walk.take(MAX_WALK).collect()
}

fn change(status: git2::Status) -> &'static str {
    use git2::Status;
    if status.is_conflicted() {
        "conflicted"
    } else if status.intersects(Status::WT_NEW | Status::INDEX_NEW) {
        "added"
    } else if status.intersects(Status::WT_DELETED | Status::INDEX_DELETED) {
        "deleted"
    } else if status.intersects(Status::WT_RENAMED | Status::INDEX_RENAMED) {
        "renamed"
    } else {
        "modified"
    }
}

/// `since` is in seconds since 1970.
pub fn recent_work(path: &str, since: i64) -> Result<GitRecentWork, GitError> {
    let repo = open_repo(path)?;
    let mut work = GitRecentWork {
        branch: read_head_branch_name(&repo),
        has_remote: false,
        commits: Vec::new(),
        commit_count: 0,
        unpushed_count: 0,
        committed_files: Vec::new(),
        committed_file_count: 0,
        uncommitted_files: Vec::new(),
        uncommitted_file_count: 0,
    };
    read_commits(&repo, since, &mut work).map_err(GitError::from_git2)?;
    read_uncommitted(&repo, &mut work).map_err(GitError::from_git2)?;
    Ok(work)
}

fn read_commits(
    repo: &Repository,
    since: i64,
    work: &mut GitRecentWork,
) -> Result<(), git2::Error> {
    work.has_remote = !repo.remotes()?.is_empty();
    let head = match repo.head() {
        Ok(head) => head.peel_to_commit()?.id(),
        Err(error) if matches!(error.code(), ErrorCode::UnbornBranch | ErrorCode::NotFound) => {
            return Ok(())
        }
        Err(error) => return Err(error),
    };
    let unpushed = unpushed(repo, head)?;
    let mut walk = repo.revwalk()?;
    walk.push(head)?;
    walk.set_sorting(Sort::TIME)?;
    let mut files: BTreeMap<String, ()> = BTreeMap::new();
    for id in walk.take(MAX_WALK) {
        let id = id?;
        let commit = repo.find_commit(id)?;
        if commit.time().seconds() < since {
            break;
        }
        work.commit_count += 1;
        let local = unpushed.contains(&id);
        work.unpushed_count += usize::from(local);
        if work.commits.len() >= MAX_COMMITS {
            continue;
        }
        work.commits.push(GitRecentCommit {
            id: id.to_string()[..12].to_owned(),
            subject: String::from_utf8_lossy(commit.summary_bytes().unwrap_or_default())
                .chars()
                .take(MAX_SUBJECT_CHARS)
                .collect(),
            author: String::from_utf8_lossy(commit.author().name_bytes()).into_owned(),
            committed_at: commit.time().seconds(),
            pushed: !local,
        });
        // What a merge brings in is not the work of whoever merged.
        if commit.parent_count() > 1 {
            continue;
        }
        let before = commit
            .parent(0)
            .ok()
            .map(|parent| parent.tree())
            .transpose()?;
        let diff = repo.diff_tree_to_tree(before.as_ref(), Some(&commit.tree()?), None)?;
        for delta in diff.deltas() {
            let file = delta.new_file().path().or_else(|| delta.old_file().path());
            if let Some(file) = file {
                files.insert(file.to_string_lossy().replace('\\', "/"), ());
            }
        }
    }
    work.committed_file_count = files.len();
    work.committed_files = files.into_keys().take(MAX_FILES).collect();
    Ok(())
}

/// How many files and new folders are not committed. A folder without a
/// repository has none.
pub fn uncommitted_count(path: &str) -> Result<usize, GitError> {
    match open_repo(path) {
        Ok(repo) => {
            let statuses = repo
                .statuses(Some(&mut open_changes()))
                .map_err(GitError::from_git2)?;
            Ok(open_change_rows(&repo, &statuses).len())
        }
        Err(error) if error.kind == GitErrorKind::NotARepository => Ok(0),
        Err(error) => Err(error),
    }
}

fn open_changes() -> StatusOptions {
    let mut options = StatusOptions::new();
    options
        .show(StatusShow::IndexAndWorkdir)
        .include_untracked(true)
        .recurse_untracked_dirs(true)
        .exclude_submodules(true);
    options
}

fn read_uncommitted(repo: &Repository, work: &mut GitRecentWork) -> Result<(), git2::Error> {
    let statuses = repo.statuses(Some(&mut open_changes()))?;
    let statuses = open_change_rows(repo, &statuses);
    work.uncommitted_file_count = statuses.len();
    work.uncommitted_files = statuses
        .into_iter()
        .take(MAX_FILES)
        .map(|(path, status)| GitChangedFile {
            path,
            change: change(status),
        })
        .collect();
    Ok(())
}

fn open_change_rows(repo: &Repository, statuses: &git2::Statuses<'_>) -> Vec<(String, Status)> {
    let mut rows = BTreeMap::<String, Status>::new();
    for entry in statuses.iter() {
        if super::status_entry_is_ignored_junction(repo, entry) {
            continue;
        }
        let status = entry.status();
        let mut path = String::from_utf8_lossy(entry.path_bytes()).into_owned();
        if status == Status::WT_NEW {
            path = path.split('/').next().unwrap_or(&path).to_owned();
        }
        rows.entry(path)
            .and_modify(|current| *current |= status)
            .or_insert(status);
    }
    rows.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use git2::{Signature, Time};

    #[cfg(windows)]
    struct DirectoryLinkGuard(std::path::PathBuf);

    #[cfg(windows)]
    impl Drop for DirectoryLinkGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir(&self.0);
        }
    }

    #[cfg(windows)]
    fn create_junction(link: &std::path::Path, target: &std::path::Path) -> DirectoryLinkGuard {
        let output = crate::child_process::windowless_command("cmd.exe")
            .args(["/D", "/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .output()
            .expect("create junction");
        assert!(
            output.status.success(),
            "junction setup failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        DirectoryLinkGuard(link.to_path_buf())
    }

    fn commit(repo: &Repository, file: &str, at: i64) -> git2::Oid {
        let root = repo.workdir().unwrap();
        std::fs::write(root.join(file), format!("{at}")).unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(std::path::Path::new(file)).unwrap();
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let who = Signature::new("Worker", "worker@example.com", &Time::new(at, 0)).unwrap();
        let parent = repo.head().ok().map(|head| head.peel_to_commit().unwrap());
        let parents: Vec<_> = parent.iter().collect();
        repo.commit(
            Some("HEAD"),
            &who,
            &who,
            &format!("change {file}\n\nMore"),
            &tree,
            &parents,
        )
        .unwrap()
    }

    #[test]
    fn tells_commits_pushes_and_open_changes_apart() {
        let dir = tempfile::tempdir().unwrap();
        let repo = Repository::init(dir.path()).unwrap();
        let path = dir.path().to_str().unwrap();
        assert_eq!(recent_work(path, 0).unwrap().commit_count, 0);
        commit(&repo, "old.txt", 100);
        let pushed = commit(&repo, "one.txt", 200);
        repo.remote("origin", "https://example.com/x.git").unwrap();
        repo.reference("refs/remotes/origin/main", pushed, true, "test")
            .unwrap();
        commit(&repo, "two.txt", 300);
        std::fs::write(dir.path().join("one.txt"), "open").unwrap();
        std::fs::write(dir.path().join("new.txt"), "new").unwrap();

        let work = recent_work(path, 150).unwrap();
        assert!(work.has_remote);
        assert_eq!((work.commit_count, work.unpushed_count), (2, 1));
        let seen: Vec<_> = work
            .commits
            .iter()
            .map(|commit| (commit.subject.as_str(), commit.pushed))
            .collect();
        assert_eq!(seen, [("change two.txt", false), ("change one.txt", true)]);
        assert_eq!(work.committed_files, ["one.txt", "two.txt"]);
        let open: Vec<_> = work
            .uncommitted_files
            .iter()
            .map(|file| (file.path.as_str(), file.change))
            .collect();
        assert_eq!(open, [("new.txt", "added"), ("one.txt", "modified")]);
        assert_eq!(uncommitted_count(path).unwrap(), 2);
    }

    #[test]
    fn a_plain_folder_is_no_repository() {
        let dir = tempfile::tempdir().unwrap();
        let error = recent_work(dir.path().to_str().unwrap(), 0).unwrap_err();
        assert_eq!(error.kind, GitErrorKind::NotARepository);
        assert_eq!(uncommitted_count(dir.path().to_str().unwrap()).unwrap(), 0);
    }

    #[cfg(windows)]
    #[test]
    fn ignored_nested_junction_does_not_count_but_other_files_do() {
        let dir = tempfile::tempdir().unwrap();
        let repo = Repository::init(dir.path()).unwrap();
        let root = repo.workdir().unwrap();
        std::fs::write(root.join(".gitignore"), "nested/ignored-link/\n").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(std::path::Path::new(".gitignore")).unwrap();
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let who = Signature::now("Worker", "worker@example.com").unwrap();
        repo.commit(Some("HEAD"), &who, &who, "ignore junction", &tree, &[])
            .unwrap();

        std::fs::create_dir(root.join("nested")).unwrap();
        let target = tempfile::tempdir().unwrap();
        let _junction = create_junction(&root.join("nested/ignored-link"), target.path());
        let path = root.to_str().unwrap();
        assert_eq!(uncommitted_count(path).unwrap(), 0);
        assert!(recent_work(path, 0).unwrap().uncommitted_files.is_empty());

        std::fs::write(root.join("nested/visible.txt"), "pending\n").unwrap();
        assert_eq!(uncommitted_count(path).unwrap(), 1);
        let work = recent_work(path, 0).unwrap();
        assert_eq!(work.uncommitted_file_count, 1);
        assert_eq!(work.uncommitted_files[0].path, "nested");
    }
}
