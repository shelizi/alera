//! What git shows an external Agent did since its work began.
use anyhow::Result;
use git2::{DiffOptions, Oid, Repository, Sort, StatusOptions};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

/// A remembered answer older than this is read again.
const KNOWN_FOR: Duration = Duration::from_secs(60);

#[derive(Default)]
struct Known {
    risk_paths: Option<Vec<String>>,
    read_at: Option<Instant>,
    reading: bool,
}

/// By worktree and base commit.
static KNOWN: LazyLock<Mutex<HashMap<(PathBuf, String), Known>>> = LazyLock::new(Default::default);

fn known() -> std::sync::MutexGuard<'static, HashMap<(PathBuf, String), Known>> {
    KNOWN.lock().unwrap_or_else(|error| error.into_inner())
}

/// What the last reading found, without reading anything, and whether the
/// caller has to start one with `external_changes` now.
pub fn known_external_risks(worktree: &Path, base_commit: &str) -> (Option<Vec<String>>, bool) {
    let mut all = known();
    let entry = all
        .entry((worktree.to_path_buf(), base_commit.to_owned()))
        .or_default();
    let stale = entry.read_at.is_none_or(|at| at.elapsed() >= KNOWN_FOR);
    let read_now = stale && !entry.reading;
    entry.reading |= read_now;
    (entry.risk_paths.clone(), read_now)
}

const MAX_COMMITS: usize = 50;
pub const MAX_RISK_PATHS: usize = 20;
/// Run or obeyed by a build, a package manager or a Git hook tool.
const BUILD_FILES: [&str; 24] = [
    "build.rs",
    "Cargo.toml",
    "pubspec.yaml",
    "package.json",
    "CMakeLists.txt",
    "makefile",
    "GNUmakefile",
    "justfile",
    "Taskfile.yml",
    "lefthook.yml",
    "lefthook.yaml",
    "lefthook-local.yml",
    "setup.py",
    "conftest.py",
    "meson.build",
    "pom.xml",
    "Rakefile",
    "Gemfile",
    "binding.gyp",
    "build.zig",
    "melos.yaml",
    "mise.toml",
    "Dockerfile",
    "docker-compose.yml",
];
const SCRIPT_ENDINGS: [&str; 7] = [
    ".sh",
    ".ps1",
    ".bat",
    ".cmd",
    ".mk",
    ".gradle",
    ".gradle.kts",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExternalCommit {
    pub id: String,
    pub subject: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExternalChanges {
    /// Newest first.
    pub commits: Vec<ExternalCommit>,
    pub uncommitted_files: usize,
    /// Changed files that a build or a shell would run.
    pub risk_paths: Vec<String>,
}

fn is_risky(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    BUILD_FILES
        .iter()
        .any(|file| name.eq_ignore_ascii_case(file))
        || SCRIPT_ENDINGS
            .iter()
            .any(|ending| name.to_ascii_lowercase().ends_with(ending))
}

/// Reads the worktree, so it belongs on a blocking thread.
pub fn external_changes(worktree: &Path, base_commit: &str) -> Result<ExternalChanges> {
    let changes = read_changes(worktree, base_commit);
    let mut all = known();
    let entry = all
        .entry((worktree.to_path_buf(), base_commit.to_owned()))
        .or_default();
    entry.reading = false;
    // A failure is not tried again at once either.
    entry.read_at = Some(Instant::now());
    if let Ok(changes) = &changes {
        entry.risk_paths = Some(changes.risk_paths.clone());
    }
    changes
}

fn read_changes(worktree: &Path, base_commit: &str) -> Result<ExternalChanges> {
    let repository = Repository::open(worktree)?;
    let base = Oid::from_str(base_commit)?;
    let mut walk = repository.revwalk()?;
    walk.set_sorting(Sort::TOPOLOGICAL)?;
    walk.push_head()?;
    walk.hide(base)?;
    let mut commits = Vec::new();
    for id in walk.take(MAX_COMMITS) {
        let commit = repository.find_commit(id?)?;
        commits.push(ExternalCommit {
            id: commit.id().to_string(),
            subject: commit
                .summary()
                .ok()
                .flatten()
                .unwrap_or_default()
                .to_owned(),
        });
    }
    let mut status = StatusOptions::new();
    status.include_untracked(true).recurse_untracked_dirs(true);
    let uncommitted_files = repository.statuses(Some(&mut status))?.len();
    let tree = repository.find_commit(base)?.tree()?;
    let mut options = DiffOptions::new();
    options.include_untracked(true).recurse_untracked_dirs(true);
    let diff = repository.diff_tree_to_workdir_with_index(Some(&tree), Some(&mut options))?;
    let mut risk_paths: Vec<String> = diff
        .deltas()
        .filter_map(|delta| delta.new_file().path().or_else(|| delta.old_file().path()))
        .map(|path| path.to_string_lossy().replace('\\', "/"))
        .filter(|path| is_risky(path))
        .collect();
    risk_paths.sort();
    risk_paths.dedup();
    risk_paths.truncate(MAX_RISK_PATHS);
    Ok(ExternalChanges {
        commits,
        uncommitted_files,
        risk_paths,
    })
}
