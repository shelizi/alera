//! Independent Git repositories inside a workspace, found the way Classic
//! finds them. Roots are workspace-relative with forward slashes; an empty
//! root is the workspace itself.
use crate::git_inspect::GitSnapshot;
use std::collections::VecDeque;
use std::fs;
use std::path::{Component, Path, PathBuf};

const MAX_DEPTH: usize = 8;
const MAX_DIRECTORIES: usize = 2_500;
const MAX_ENTRIES: usize = 20_000;
const MAX_REPOSITORIES: usize = 100;
/// Repositories read at the same time for the overview.
pub const OVERVIEW_BATCH: usize = 3;

const EXCLUDED: [&str; 14] = [
    ".git", ".worktrees", ".dart_tool", ".gradle", ".idea", ".next", ".nuxt", ".turbo", ".venv", ".yarn",
    "build", "dist", "node_modules", "target",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RootKind {
    None,
    Independent,
    LinkedWorktree,
}

fn classify_root(path: &Path) -> RootKind {
    let marker = path.join(".git");
    let Ok(metadata) = fs::metadata(&marker) else { return RootKind::None };
    if metadata.is_dir() {
        return RootKind::Independent;
    }
    let Some(target) = fs::read_to_string(&marker).ok().and_then(|text| {
        let text = text.trim();
        let (key, target) = text.split_once(':')?;
        (key.eq_ignore_ascii_case("gitdir") && !target.trim().is_empty()).then(|| PathBuf::from(target.trim()))
    }) else {
        return RootKind::None;
    };
    // Joining an absolute path replaces the base.
    let gitdir = path.join(target);
    // Git writes commondir into a linked worktree's private directory only;
    // submodules and separate Git directories do not have it.
    if gitdir.join("commondir").is_file() {
        RootKind::LinkedWorktree
    } else if gitdir.is_dir() {
        RootKind::Independent
    } else {
        RootKind::None
    }
}

/// The checkout that contains `workspace`, or `workspace` itself when there is
/// none, so callers always have a directory to report errors for.
pub fn containing_repository_root(workspace: &Path) -> PathBuf {
    git2::Repository::discover(workspace).ok()
        .and_then(|repo| dunce::canonicalize(repo.workdir()?).ok())
        .unwrap_or_else(|| workspace.to_path_buf())
}

/// Whether a remembered root may still be selected.
pub fn is_selectable_repository(workspace: &Path, relative: &Path) -> bool {
    let mut path = workspace.to_path_buf();
    let mut kind = RootKind::None;
    for component in relative.components() {
        let Component::Normal(name) = component else { return false };
        path.push(name);
        if !fs::symlink_metadata(&path).is_ok_and(|metadata| metadata.is_dir()) {
            return false;
        }
        kind = classify_root(&path);
        if kind == RootKind::LinkedWorktree {
            return false;
        }
    }
    kind == RootKind::Independent
}

/// Bounded breadth-first search that stays out of symlinks, other worktrees
/// and generated folders.
pub fn scan_repositories(workspace: &Path) -> Vec<String> {
    let mut pending = VecDeque::from([(workspace.to_path_buf(), String::new(), 0usize)]);
    let mut found = Vec::new();
    let (mut directories, mut entries) = (0usize, 0usize);
    while let Some((directory, relative, depth)) = pending.pop_front() {
        if directories >= MAX_DIRECTORIES || entries >= MAX_ENTRIES || found.len() >= MAX_REPOSITORIES {
            break;
        }
        directories += 1;
        match classify_root(&directory) {
            RootKind::LinkedWorktree if !relative.is_empty() => continue,
            RootKind::None => {}
            _ => found.push(relative.clone()),
        }
        if depth >= MAX_DEPTH {
            continue;
        }
        let Ok(listing) = fs::read_dir(&directory) else { continue };
        let mut children = Vec::new();
        for entry in listing.flatten() {
            entries += 1;
            if entries >= MAX_ENTRIES {
                break;
            }
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else { continue };
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) && !EXCLUDED.contains(&name.to_lowercase().as_str()) {
                children.push(name);
            }
        }
        children.sort_by_key(|name| name.to_lowercase());
        for name in children {
            let child = if relative.is_empty() { name.clone() } else { format!("{relative}/{name}") };
            pending.push_back((directory.join(&name), child, depth + 1));
        }
    }
    found.sort_by_key(|root| root.to_lowercase());
    found
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepositorySummary {
    pub branch: String,
    pub changed_files: usize,
    pub ahead: usize,
    pub behind: usize,
    pub conflicts: bool,
}

/// None when the repository cannot be read; the others stay usable.
pub fn repository_summary(root: &Path) -> Option<RepositorySummary> {
    let snapshot = GitSnapshot::load(root).ok().filter(|snapshot| snapshot.repository_root == root)?;
    let (ahead, behind) = snapshot.upstream.as_ref().map_or((0, 0), |upstream| (upstream.ahead, upstream.behind));
    Some(RepositorySummary {
        changed_files: snapshot.changed_files.len(),
        conflicts: snapshot.changed_files.iter().any(|change| change.status.contains(git2::Status::CONFLICTED)),
        branch: snapshot.branch,
        ahead,
        behind,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn workspace() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        (dir, root)
    }

    #[test]
    fn finds_nested_repositories_and_skips_generated_folders_and_worktrees() {
        let (_dir, root) = workspace();
        for relative in ["b", "a/inner", "node_modules/pkg"] {
            git2::Repository::init(root.join(relative)).unwrap();
        }
        // A linked worktree's private Git directory names the shared one.
        fs::create_dir_all(root.join("private")).unwrap();
        fs::write(root.join("private/commondir"), "../..").unwrap();
        fs::create_dir_all(root.join("linked/deep")).unwrap();
        fs::write(root.join("linked/.git"), "gitdir: ../private\n").unwrap();
        git2::Repository::init(root.join("linked/deep")).unwrap();
        assert_eq!(scan_repositories(&root), ["a/inner", "b"]);
        git2::Repository::init(&root).unwrap();
        assert_eq!(scan_repositories(&root), ["", "a/inner", "b"]);
        assert!(is_selectable_repository(&root, Path::new("a/inner")));
        for refused in ["a", "linked", "linked/deep", "missing", "../b", ""] {
            assert!(!is_selectable_repository(&root, Path::new(refused)), "{refused}");
        }
    }

    #[test]
    fn a_subfolder_belongs_to_the_checkout_around_it() {
        let (_dir, root) = workspace();
        assert_eq!(containing_repository_root(&root), root);
        git2::Repository::init(&root).unwrap();
        fs::create_dir_all(root.join("packages/app")).unwrap();
        assert_eq!(containing_repository_root(&root.join("packages/app")), root);
    }

    #[test]
    fn summary_counts_distinct_files_and_never_reads_the_parent() {
        let (_dir, root) = workspace();
        git2::Repository::init(&root).unwrap();
        fs::write(root.join("one.txt"), "1").unwrap();
        fs::write(root.join("two.txt"), "2").unwrap();
        fs::create_dir(root.join("plain")).unwrap();
        let summary = repository_summary(&root).unwrap();
        assert_eq!((summary.changed_files, summary.ahead, summary.behind, summary.conflicts), (2, 0, 0, false));
        assert_eq!(repository_summary(&root.join("plain")), None);
    }
}
