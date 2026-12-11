//! Bounded read-only history, commit preview and local branch comparison.
//! All repository I/O belongs on a background worker, never in GPUI render.
use crate::git_graph_search::GitGraphSearch;
use git2::{BranchType, Delta, DiffFindOptions, DiffFormat, DiffOptions, Oid, Repository, Sort};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

const MAX_HISTORY: usize = 96;
pub const MAX_HISTORY_PAGE: usize = 32_768;
pub const HISTORY_PAGE_STEP: usize = 96;
/// The virtualized central Graph expands its bounded history progressively.
pub fn next_history_limit(current: usize) -> Option<usize> {
    let current = current.max(HISTORY_PAGE_STEP);
    (current < MAX_HISTORY_PAGE).then(|| current.saturating_add(HISTORY_PAGE_STEP.max(current / 2)).min(MAX_HISTORY_PAGE))
}
const MAX_FILE_HISTORY_ALIASES: usize = 80;
pub const MAX_BRANCH_PICKER_ROWS: usize = 32;
const MAX_PATCH: usize = 24 * 1024;
/// Path-limited graph reads are background jobs but may still traverse a
/// large repository. Never run an unbounded full-history file scan.
const MAX_FILTER_SCAN: usize = 2048;
/// An opt-in text search runs only on a background worker and has a hard
/// traversal budget even when a large repository contains no match.
pub const MAX_HISTORY_SEARCH_SCAN: usize = 50_000;
const MAX_RENAME_DIFF_DELTAS: usize = 512;

/// Classic-compatible merged branch projection. The real Git parent links
/// remain untouched; the graph collapse is only a display transformation.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum GitMergedBranchVisibility {
    #[default]
    ShowAll,
    HideMergedNames,
    HideMergedGraph,
}

impl GitMergedBranchVisibility {
    pub fn key(self) -> &'static str {
        match self {
            Self::ShowAll => "showAll",
            Self::HideMergedNames => "hideMergedNames",
            Self::HideMergedGraph => "hideMergedGraph",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::ShowAll => "Show All",
            Self::HideMergedNames => "Hide Merged Names",
            Self::HideMergedGraph => "Hide Merged Graph",
        }
    }

    pub fn from_key(value: &str) -> Option<Self> {
        match value {
            "showAll" => Some(Self::ShowAll),
            "hideMergedNames" => Some(Self::HideMergedNames),
            "hideMergedGraph" => Some(Self::HideMergedGraph),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct GitBranchRow {
    pub name: String,
    pub current: bool,
    pub tip: String,
    /// Full immutable branch tip, not the abbreviated display hash.
    pub oid: String,
    pub remote: bool,
    pub favorite: bool,
}

/// A lightweight, in-memory search of the bounded branch inventory. This
/// runs at render time (no repository I/O), and never allows arbitrary
/// user-entered revspecs to become selectable Git actions.
#[derive(Debug, Clone)]
pub struct GitBranchPickerResults {
    pub rows: Vec<GitBranchRow>,
    pub match_count: usize,
    pub inventory_count: usize,
}

pub fn filter_git_branch_picker(
    branches: &[GitBranchRow],
    query: &str,
    local_only: bool,
) -> GitBranchPickerResults {
    let needle = query.trim().to_lowercase();
    let mut rows = Vec::new();
    let mut match_count = 0;
    for branch in branches {
        if local_only && (branch.remote || branch.current) {
            continue;
        }
        let name = branch.name.to_lowercase();
        let typed = if branch.remote {
            format!("remote:{name}")
        } else {
            format!("local:{name}")
        };
        if !needle.is_empty() && !name.contains(&needle) && !typed.contains(&needle) {
            continue;
        }
        match_count += 1;
        if rows.len() < MAX_BRANCH_PICKER_ROWS {
            rows.push(branch.clone());
        }
    }
    GitBranchPickerResults {
        rows,
        match_count,
        inventory_count: branches.len(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitCommitRow {
    pub oid: String,
    pub short: String,
    pub subject: String,
    /// Full UTF-8 message retained by the history worker, shared by graph views.
    /// None means unavailable or omitted by the bounded message cache.
    pub full_message: Option<Arc<str>>,
    pub author: String,
    pub timestamp: i64,
    pub parents: usize,
    /// Exact parent commit hashes for Native graph edges.
    pub parent_ids: Vec<String>,
    pub labels: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct GitTagRow {
    pub name: String,
    pub tip: String,
    pub oid: String,
    /// Original ref object (annotated tag or lightweight commit).
    pub object_oid: String,
}

/// Exact, locally fetched tracking comparison for display-only boundaries.
/// No fetch, worktree reads or writes are needed to paint these nodes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitGraphTracking {
    pub head_oid: String,
    pub upstream_ref: String,
    pub upstream_oid: String,
    pub merge_base: String,
    pub ahead: usize,
    pub behind: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitGraphBoundaryKind { Incoming, Outgoing }

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitGraphBoundary {
    pub kind: GitGraphBoundaryKind,
    pub anchor_oid: String,
    pub count: usize,
    pub reference: String,
}

impl GitGraphBoundary {
    pub fn label(&self) -> &'static str {
        match self.kind {
            GitGraphBoundaryKind::Incoming => "Incoming Changes",
            GitGraphBoundaryKind::Outgoing => "Outgoing Changes",
        }
    }
}

fn local_graph_tracking(repo:&Repository) -> Option<GitGraphTracking> {
    let head=repo.head().ok()?;
    if !head.is_branch(){return None;}
    let head_oid=head.target()?;
    let local=repo.find_branch(head.shorthand().ok()?,BranchType::Local).ok()?;
    let upstream=local.upstream().ok()?;
    let reference=upstream.get();
    let upstream_ref=reference.name().ok()?.to_owned();
    // Do not use symbolic aliases or an arbitrary same-named ref.
    let upstream_oid=reference.target()?;
    let (ahead,behind)=repo.graph_ahead_behind(head_oid,upstream_oid).ok()?;
    if ahead==0 && behind==0 {return None;}
    let merge_base=repo.merge_base(head_oid,upstream_oid).ok()?;
    Some(GitGraphTracking{head_oid:head_oid.to_string(),upstream_ref,upstream_oid:upstream_oid.to_string(),merge_base:merge_base.to_string(),ahead,behind})
}

#[derive(Debug, Clone)]
pub struct GitHistorySnapshot {
    pub current: String,
    /// Some(None) is the workspace root; None means repo is outside it.
    pub repository_relative_root: Option<Option<String>>,
    pub branches: Vec<GitBranchRow>,
    pub tags: Vec<GitTagRow>,
    pub remotes: Vec<String>,
    pub commits: Vec<GitCommitRow>,
    pub truncated: bool,
    pub scanned_commits: usize,
    pub scan_limit_reached: bool,
    /// Exact branch identifiers already proven reachable from the selected
    /// merged-into target (e.g. refs/remotes/origin/release).
    pub merged_branch_refs: Vec<String>,
    /// Target OID for *display-only* graph collapse. May be absent when the
    /// target was deleted or this history perspective is not all branches.
    pub merged_target_oid: Option<String>,
    pub tracking: Option<GitGraphTracking>,
    pub(crate) revision_order: Option<Arc<HistoryRevisionOrder>>,
    /// True when the background page expansion reused an exact validated walk order.
    pub revision_order_reused: bool,
}

/// A Host-confirmed snapshot bound to both the requested directory and the
/// actual repository root. Root favorites are retained independently.
#[derive(Debug,Clone,PartialEq,Eq)]
pub struct ScopedGitFavorites{
    pub directory:String,
    pub relative_root:Option<String>,
    pub scope_key:String,
    pub branches:Vec<String>,
    pub confirmed:bool,
}

/// Native-owned Git Graph selection, with separate Host-owned favorites.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GitHistoryOptions {
    pub all_branches: bool,
    pub favorites_only: bool,
    /// Zero uses the original 96-commit default; explicit requests are
    /// clamped to the central Graph's explicit maximum.
    pub max_commits: usize,
    pub selected_ref: Option<String>,
    pub favorites: Vec<String>,
    pub scoped_favorites:Option<ScopedGitFavorites>,
    /// Native read-only equivalent of Classic's three merged-branch modes.
    pub merged_visibility: GitMergedBranchVisibility,
    /// Exact local branch name or refs/remotes/* of the merge target;
    /// None means current HEAD. Never interpreted as a Git revspec.
    pub merged_target_ref: Option<String>,
    /// Host-validated Workspace-relative paths, checked independently again
    /// by Native. Paths never become shell arguments or Git revspecs.
    pub file_path: Option<String>,
    pub git_diff_root: Option<String>,
    /// Explicit background search across reachable history; ordinary typing
    /// in the Graph box continues to filter only loaded rows.
    pub search_query: Option<String>,
}

impl GitHistoryOptions {
    pub fn active_scoped_favorites(&self)->Option<&ScopedGitFavorites>{
        self.scoped_favorites.as_ref().filter(|scope|self.git_diff_root.as_deref()==Some(scope.directory.as_str()))
    }
    pub fn supports_shared_favorites(&self)->bool{
        self.git_diff_root.is_none() || self.active_scoped_favorites().is_some()
    }

    pub fn graph_favorites(&self)->&[String]{
        if self.git_diff_root.is_none(){&self.favorites}
        else{self.active_scoped_favorites().map(|scope|scope.branches.as_slice()).unwrap_or_default()}
    }

    fn favorites_for_repository(&self,repository:&Option<Option<String>>)->&[String]{
        if self.git_diff_root.is_none(){return &self.favorites;}
        self.active_scoped_favorites().filter(|scope|repository.as_ref()==Some(&scope.relative_root))
            .map(|scope|scope.branches.as_slice()).unwrap_or_default()
    }

    /// Expanding the bounded page changes only the read limit. All other
    /// choices must remain identical before a pending commit anchor can
    /// be carried into a replacement snapshot.
    pub fn same_history_perspective(&self,other:&Self)->bool {
        self.all_branches==other.all_branches
            && self.favorites_only==other.favorites_only
            && self.selected_ref==other.selected_ref
            && (!self.favorites_only || self.graph_favorites()==other.graph_favorites())
            && self.merged_visibility==other.merged_visibility
            && self.merged_target_ref==other.merged_target_ref
            && self.file_path==other.file_path
            && self.git_diff_root==other.git_diff_root
            && self.search_query==other.search_query
    }

    /// Working-tree and tracking decorations belong only to the current
    /// branch's unfiltered history, never a tag, foreign or nested scope.
    pub fn shows_current_worktree(&self, branch:&str, filter:&str) -> bool {
        self.git_diff_root.is_none() && self.file_path.is_none() && self.search_query.is_none()
            && filter.trim().is_empty()
            && (!self.favorites_only || self.favorites.iter().any(|name|name==branch))
            && self.selected_ref.as_deref().is_none_or(|name|name==branch || name.strip_prefix("refs/heads/")==Some(branch))
    }
}

impl GitHistorySnapshot {
    /// Incoming is anchored at the real merge base; outgoing at current
    /// HEAD. The viewport will omit a boundary whose anchor isn't loaded.
    /// Never add fake OIDs to the commit inventory or writer.
    pub fn tracking_boundaries(&self,options:&GitHistoryOptions,filter:&str)->Vec<GitGraphBoundary> {
        if !options.shows_current_worktree(&self.current,filter){return Vec::new();}
        let Some(tracking)=self.tracking.as_ref() else {return Vec::new();};
        if !self.branches.iter().any(|branch|branch.current && !branch.remote && branch.oid==tracking.head_oid) {return Vec::new();}
        let mut rows=Vec::with_capacity(2);
        if tracking.ahead>0 {
            rows.push(GitGraphBoundary{kind:GitGraphBoundaryKind::Outgoing,anchor_oid:tracking.head_oid.clone(),count:tracking.ahead,reference:self.current.clone()});
        }
        if tracking.behind>0 {
            rows.push(GitGraphBoundary{kind:GitGraphBoundaryKind::Incoming,anchor_oid:tracking.merge_base.clone(),count:tracking.behind,reference:tracking.upstream_ref.clone()});
        }
        rows
    }
}

#[derive(Debug, Clone)]
struct HistoryPathFilter {
    relative_to_repo: PathBuf,
    scope_relative_to_repo: PathBuf,
    directory: bool,
    missing_at_worktree: bool,
}

impl HistoryPathFilter {
    fn in_scope(&self, path: &Path) -> bool {
        self.scope_relative_to_repo.as_os_str().is_empty()
            || path.starts_with(&self.scope_relative_to_repo)
    }

    fn touches(&self, diff: &git2::Diff<'_>) -> bool {
        diff.deltas().any(|delta| {
            [delta.old_file().path(), delta.new_file().path()]
                .into_iter()
                .flatten()
                .any(|path| {
                    if self.directory {
                        path.starts_with(&self.relative_to_repo)
                    } else {
                        path == self.relative_to_repo
                    }
                })
        })
    }

    /// Trace each selected file identity from this commit to its first
    /// parent. A new file stops at its addition, while a deleted file keeps
    /// its previous name. A detected rename follows the old pathname.
    fn trace_file(
        &self,
        diff: &mut git2::Diff<'_>,
        tracked_paths: &[PathBuf],
    ) -> Result<(bool, Vec<PathBuf>), String> {
        if tracked_paths.is_empty() {
            return Ok((false, Vec::new()));
        }
        // Similarity detection can be expensive for huge commits; beyond this
        // limit, do not invent a previous name or inspect arbitrary content.
        if diff.deltas().len() <= MAX_RENAME_DIFF_DELTAS {
            let has_add = diff.deltas().any(|delta| delta.status() == Delta::Added);
            let has_delete = diff.deltas().any(|delta| delta.status() == Delta::Deleted);
            if has_add && has_delete {
                let mut options = DiffFindOptions::new();
                options.renames(true).rename_limit(200);
                diff.find_similar(Some(&mut options))
                    .map_err(|error| error.to_string())?;
            }
        }
        let mut touched = false;
        let mut previous = Vec::<PathBuf>::new();
        for tracked in tracked_paths {
            let changed = diff.deltas().find(|delta| {
                delta.old_file().path() == Some(tracked.as_path())
                    || delta.new_file().path() == Some(tracked.as_path())
            });
            let parent_path = if let Some(delta) = changed {
                touched = true;
                match delta.status() {
                    Delta::Added if delta.new_file().path() == Some(tracked.as_path()) => None,
                    Delta::Renamed if delta.new_file().path() == Some(tracked.as_path()) => {
                        delta.old_file().path()
                    }
                    _ => Some(tracked.as_path()),
                }
            } else {
                Some(tracked.as_path())
            };
            if let Some(path) = parent_path {
                if self.in_scope(path) && !previous.iter().any(|candidate| candidate == path) {
                    previous.push(path.to_path_buf());
                }
            }
        }
        Ok((touched, previous))
    }
}

fn validated_relative_path(path: &str) -> Result<&Path, String> {
    let relative = Path::new(path);
    if path.is_empty()
        || path.len() > 1024
        || path.contains(':')
        || path.contains('\0')
        || !relative
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
    {
        return Err("Invalid Git Graph Workspace-relative path".into());
    }
    Ok(relative)
}

/// Resolve scope from an actual current Workspace directory. Disallow
/// symlink escapes even if the Host already validated its request.
/// A previously committed file may no longer exist. Resolve its nearest
/// existing ancestor and keep the missing suffix purely lexical. A symlinked
/// parent must resolve safely within the chosen Workspace and Git root.
fn resolve_current_or_deleted_file(
    root: &Path,
    relative: &Path,
) -> Result<(PathBuf, bool), String> {
    let requested = root.join(relative);
    match fs::symlink_metadata(&requested) {
        Ok(_) => {
            let canonical = dunce::canonicalize(&requested)
                .map_err(|_| "Git Graph file target cannot be resolved".to_string())?;
            if !canonical.is_file() {
                return Err("Git Graph file target is not a regular file".into());
            }
            return Ok((canonical, false));
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => return Err("Git Graph file target cannot be accessed".into()),
    }
    let mut ancestor = requested.as_path();
    loop {
        ancestor = ancestor
            .parent()
            .ok_or("Git Graph file has no valid ancestor")?;
        match fs::symlink_metadata(ancestor) {
            Ok(_) => break,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => return Err("Git Graph file ancestor is inaccessible".into()),
        }
    }
    let canonical = dunce::canonicalize(ancestor)
        .map_err(|_| "Git Graph file ancestor cannot be resolved".to_string())?;
    if !canonical.is_dir() {
        return Err("Git Graph missing file has an invalid parent".into());
    }
    let suffix = requested
        .strip_prefix(ancestor)
        .map_err(|_| "Git Graph file suffix is invalid".to_string())?;
    Ok((canonical.join(suffix), true))
}

fn history_repo_and_path_filter(
    workspace: &Path,
    options: &GitHistoryOptions,
) -> Result<(Repository, Option<HistoryPathFilter>), String> {
    let root = dunce::canonicalize(workspace).map_err(|error| error.to_string())?;
    if !root.is_dir() {
        return Err("Git Graph Workspace directory is unavailable".into());
    }
    let scope = if let Some(relative) = options.git_diff_root.as_deref() {
        let relative = validated_relative_path(relative)?;
        let scope = dunce::canonicalize(root.join(relative))
            .map_err(|_| "Git Graph source control scope does not exist".to_string())?;
        if !scope.starts_with(&root) || !scope.is_dir() {
            return Err("Git Graph scope is outside the Workspace".into());
        }
        scope
    } else {
        root.clone()
    };
    let repo = repo_in(&scope)?;
    let repo_root = dunce::canonicalize(
        repo.workdir()
            .ok_or("Git Graph worktree has no working directory")?,
    )
    .map_err(|error| error.to_string())?;
    let (selected, directory, missing_at_worktree) =
        if let Some(file) = options.file_path.as_deref() {
            let file = validated_relative_path(file)?;
            let (target, missing) = resolve_current_or_deleted_file(&root, file)?;
            if !target.starts_with(&scope) {
                return Err("Git Graph file must be inside the selected Workspace scope".into());
            }
            (target, false, missing)
        } else {
            (scope.clone(), true, false)
        };
    let relative = selected
        .strip_prefix(&repo_root)
        .map_err(|_| "Git Graph path is outside the repository".to_string())?;
    let scope_relative_to_repo = scope
        .strip_prefix(&repo_root)
        .map_err(|_| "Git Graph root is outside repository".to_string())?
        .to_path_buf();
    let filter = (!relative.as_os_str().is_empty()).then(|| HistoryPathFilter {
        relative_to_repo: relative.to_path_buf(),
        scope_relative_to_repo,
        directory,
        missing_at_worktree,
    });
    Ok((repo, filter))
}

fn repo_in(workspace: &Path) -> Result<Repository, String> {
    let repo = Repository::discover(workspace).map_err(|e| e.to_string())?;
    if repo.is_bare() {
        return Err("Bare repositories cannot be viewed in this GPUI workbench".into());
    }
    Ok(repo)
}

fn subject(line: &str, count: usize) -> String {
    line.chars().take(count).collect()
}

// Retain whole messages only; a large commit must not consume the graph's
// entire memory budget. Arc avoids duplicating messages in prepared rows.
const MAX_RETAINED_COMMIT_MESSAGE_BYTES: usize = 256 * 1024;
const MAX_RETAINED_HISTORY_MESSAGE_BYTES: usize = 8 * 1024 * 1024;

fn retain_commit_message(message: Option<&str>, remaining: &mut usize) -> Option<Arc<str>> {
    let message = message?;
    if message.len() > MAX_RETAINED_COMMIT_MESSAGE_BYTES || message.len() > *remaining {
        return None;
    }
    *remaining -= message.len();
    Some(Arc::from(message))
}

/// Multiple branches/tags can point at the same immutable object. Share
/// successful peels within a single scan, not across repository refreshes.
fn history_ref_commit(
    reference: &git2::Reference<'_>,
    resolved: &mut HashMap<Oid, Oid>,
) -> Option<Oid> {
    let Some(object) = reference.target() else {
        return reference.peel_to_commit().ok().map(|commit| commit.id());
    };
    if let Some(commit) = resolved.get(&object) {
        return Some(*commit);
    }
    let commit = reference.peel_to_commit().ok()?.id();
    resolved.insert(object, commit);
    Some(commit)
}

/// A bounded revision order is independent of mutable branch labels. A
/// fresh ref inventory must still resolve the identical ordered walk roots.
#[derive(Debug, PartialEq, Eq)]
struct HistoryRevisionKey {
    git_dir: PathBuf,
    common_dir: PathBuf,
    roots: Vec<Oid>,
}

#[derive(Debug)]
pub(crate) struct HistoryRevisionOrder {
    key: HistoryRevisionKey,
    oids: Vec<Oid>,
}

impl HistoryRevisionKey {
    fn from_repository(repo: &Repository, roots: &[Oid]) -> Option<Self> {
        if repo.is_shallow() || roots.is_empty() {
            return None;
        }
        let git_dir = dunce::canonicalize(repo.path()).ok()?;
        let common_dir = dunce::canonicalize(repo.commondir()).ok()?;
        // Grafts, shallow boundaries, replacements and alternate object
        // stores can change the meaning or availability of immutable IDs.
        for directory in [&git_dir, &common_dir] {
            for name in ["info/grafts", "shallow", "objects/info/alternates"] {
                if directory.join(name).try_exists().ok()? {
                    return None;
                }
            }
        }
        if ["GIT_SHALLOW_FILE", "GIT_GRAFT_FILE", "GIT_REPLACE_REF_BASE",
            "GIT_OBJECT_DIRECTORY", "GIT_ALTERNATE_OBJECT_DIRECTORIES"]
            .iter().any(|name| std::env::var_os(name).is_some())
            || repo.references_glob("refs/replace/*").ok()?.next().is_some()
        {
            return None;
        }
        Some(Self { git_dir, common_dir, roots: roots.to_vec() })
    }
}

fn history_revwalk<'repo>(
    repo: &'repo Repository,
    roots: &[Oid],
) -> Result<git2::Revwalk<'repo>, String> {
    let mut walk = repo.revwalk().map_err(|e| e.to_string())?;
    walk.set_sorting(Sort::TOPOLOGICAL | Sort::TIME).map_err(|e| e.to_string())?;
    for root in roots {
        walk.push(*root).map_err(|e| e.to_string())?;
    }
    Ok(walk)
}

impl HistoryRevisionOrder {
    fn objects_available(
        &self,
        repo: &Repository,
        requested: usize,
        cancelled: &impl Fn() -> bool,
    ) -> Result<bool, String> {
        let Ok(odb) = repo.odb() else { return Ok(false); };
        for oid in self.oids.iter().take(requested.saturating_add(1)) {
            if cancelled() { return Err("Git Graph history scan cancelled".into()); }
            if !odb.exists(*oid) { return Ok(false); }
        }
        Ok(true)
    }

    fn collect(
        repo: &Repository,
        key: HistoryRevisionKey,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Self, String> {
        // The sorted libgit2 walk already visits its reachable DAG before
        // the first item. Retain only the bounded page IDs plus lookahead.
        let mut oids = Vec::new();
        for oid in history_revwalk(repo, &key.roots)?.take(MAX_HISTORY_PAGE + 1) {
            if cancelled() { return Err("Git Graph history scan cancelled".into()); }
            oids.push(oid.map_err(|e| e.to_string())?);
        }
        Ok(Self { key, oids })
    }
}

impl GitHistorySnapshot {
    pub fn load(workspace: &Path) -> Result<Self, String> {
        Self::load_filtered(workspace, &GitHistoryOptions::default())
    }

    pub fn load_filtered(workspace: &Path, options: &GitHistoryOptions) -> Result<Self, String> {
        Self::load_filtered_cancellable(workspace, options, || false)
    }

    /// Cooperative cancellation for obsolete background reads. A cancelled
    /// scan returns no partial snapshot and never updates repository state.
    /// UI callers cancel the previous token when a newer request starts.
    pub fn load_filtered_cancellable(
        workspace: &Path,
        options: &GitHistoryOptions,
        cancelled: impl Fn() -> bool,
    ) -> Result<Self, String> {
        Self::load_filtered_reusing_cancellable(workspace, options, None, cancelled)
    }

    /// Reuse only immutable metadata from an expanding page. A fresh walk
    /// still establishes reachability/order, and ref labels are never cached.
    pub fn load_filtered_reusing_cancellable(
        workspace: &Path,
        options: &GitHistoryOptions,
        previous: Option<&Self>,
        cancelled: impl Fn() -> bool,
    ) -> Result<Self, String> {
        Self::load_filtered_with_reuse(workspace, options, previous, cancelled)
            .map(|(snapshot, _)| snapshot)
    }

    fn load_filtered_with_reuse(
        workspace: &Path,
        options: &GitHistoryOptions,
        previous: Option<&Self>,
        cancelled: impl Fn() -> bool,
    ) -> Result<(Self, usize), String> {
        fn check_cancelled(cancelled: &impl Fn() -> bool) -> Result<(), String> {
            if cancelled() {
                Err("Git Graph history scan cancelled".into())
            } else {
                Ok(())
            }
        }
        check_cancelled(&cancelled)?;
        let search = options.search_query.as_deref().map(GitGraphSearch::parse);
        if search
            .as_ref()
            .is_some_and(|query| !query.can_search_commits())
        {
            return Err(
                "Full-history search needs a nonempty commit, author, SHA or message query".into(),
            );
        }
        let search = search.filter(GitGraphSearch::can_search_commits);
        let (repo, filter) = history_repo_and_path_filter(workspace, options)?;
        let repository_relative_root=dunce::canonicalize(workspace).ok().and_then(|root|{
            let workdir=dunce::canonicalize(repo.workdir()?).ok()?;
            let relative=workdir.strip_prefix(root).ok()?;
            if relative.as_os_str().is_empty(){Some(None)}else{Some(Some(relative.to_str()?.replace('\\',"/")))}
        });
        let favorites=options.favorites_for_repository(&repository_relative_root);
        check_cancelled(&cancelled)?;
        // git_branch_is_head resolves repository HEAD for each branch.
        // Use one resolved HEAD for a consistent inventory snapshot.
        let head = repo.head().ok();
        let head_name = head.as_ref().and_then(|reference| reference.name().ok());
        let current = head.as_ref()
            .and_then(|reference| reference.shorthand().ok().map(str::to_owned))
            .unwrap_or_else(|| "(detached/unborn)".into());
        let mut resolved_refs = HashMap::new();
        let mut branches = Vec::new();
        let mut tips = Vec::new();
        let mut truncated = false;
        // The branch picker inventory is independent of the chosen history
        // perspective. Include remote refs even when the graph walks only
        // HEAD or one local ref, so remote search does not disappear after a
        // perspective switch. The revwalk scope is still restricted below.
        for branch in repo.branches(None).map_err(|e| e.to_string())? {
            check_cancelled(&cancelled)?;
            let (branch, kind) = branch.map_err(|e| e.to_string())?;
            let Some(name) = branch.name().map_err(|e| e.to_string())?.map(str::to_owned) else {
                continue;
            };
            if kind == BranchType::Remote && name.ends_with("/HEAD") {
                continue;
            }
            let remote = kind == BranchType::Remote;
            let favorite_key = if remote {
                format!("refs/remotes/{name}")
            } else {
                name.clone()
            };
            let favorite = favorites.contains(&favorite_key);
            let Some(tip) = history_ref_commit(branch.get(), &mut resolved_refs) else {
                continue;
            };
            if !options.favorites_only || favorite { tips.push((tip, name.clone(), remote)); }
            let oid = tip.to_string();
            branches.push(GitBranchRow {
                current: !remote && branch.get().name().ok().is_some_and(|name| Some(name) == head_name),
                name,
                tip: oid[..8].to_owned(),
                oid,
                remote,
                favorite,
            });
        }
        // Like Classic: keep HEAD first, then favorite branches ahead of
        // ordinary refs. Equal-priority refs remain alphabetical.
        branches.sort_by(|a, b| {
            b.current
                .cmp(&a.current)
                .then(b.favorite.cmp(&a.favorite))
                .then_with(|| a.name.cmp(&b.name))
        });
        // Lightweight and annotated tags both peel to a real commit. Keep
        // UI refs distinct from local branches and reject unsupported tags.
        let mut tags = Vec::new();
        for item in repo
            .references_glob("refs/tags/*")
            .map_err(|e| e.to_string())?
        {
            check_cancelled(&cancelled)?;
            let reference = item.map_err(|e| e.to_string())?;
            let Some(name) = reference
                .name()
                .ok()
                .and_then(|name| name.strip_prefix("refs/tags/"))
            else {
                continue;
            };
            let (Some(object_oid), Some(commit)) =
                (reference.target(), history_ref_commit(&reference, &mut resolved_refs))
            else {
                continue;
            };
            let oid = commit.to_string();
            tags.push(GitTagRow {
                name: name.to_owned(),
                tip: oid[..8].to_owned(),
                oid,
                object_oid: object_oid.to_string(),
            });
        }
        tags.sort_by(|a, b| a.name.cmp(&b.name));
        // All merged reachability checks happen in this cancellable background
        // loader, never while rendering. Resolve only exact, enumerated refs,
        // not user-controlled revspec expressions. A stale merge target yields
        // no filter instead of making the entire Git History unusable.
        let merge_view_enabled = options.all_branches
            && !options.favorites_only
            && options.selected_ref.is_none()
            && options.merged_visibility != GitMergedBranchVisibility::ShowAll;
        let (merged_branch_refs, merged_target_oid) = if merge_view_enabled {
            let selected_target = options.merged_target_ref.as_deref();
            let target = if let Some(requested) = selected_target {
                tips.iter().find_map(|(oid, name, remote)| {
                    let exact = if *remote {
                        format!("refs/remotes/{name}")
                    } else {
                        name.clone()
                    };
                    (requested == exact || (!*remote && requested == format!("refs/heads/{name}")))
                        .then_some((*oid, exact))
                })
            } else {
                head.as_ref()
                    .and_then(|head| history_ref_commit(head, &mut resolved_refs))
                    .map(|oid| (oid, current.clone()))
            };
            if let Some((target_oid, target_name)) = target {
                let mut merged = Vec::new();
                for (oid, name, remote) in &tips {
                    check_cancelled(&cancelled)?;
                    let branch_ref = if *remote {
                        format!("refs/remotes/{name}")
                    } else {
                        name.clone()
                    };
                    if branch_ref == target_name {
                        continue;
                    }
                    if *oid == target_oid
                        || repo.graph_descendant_of(target_oid, *oid).unwrap_or(false)
                    {
                        merged.push(branch_ref);
                    }
                }
                (merged, Some(target_oid.to_string()))
            } else {
                (Vec::new(), None)
            }
        } else {
            (Vec::new(), None)
        };
        // The current-branch perspective must not accidentally walk every
        // local branch just because the branch picker lists those refs.
        // Keep their labels for reachable commits, but revwalk only HEAD.
        if !options.all_branches && !options.favorites_only && options.selected_ref.is_none() {
            tips.clear();
        }
        if let Some(requested) = options.selected_ref.as_deref() {
            // Host references are accepted only after resolving an exact,
            // visible branch. Do not interpret arbitrary revspec operators.
            let tag_selected = requested
                .strip_prefix("refs/tags/")
                .and_then(|name| tags.iter().find(|tag| tag.name == name))
                .map(|tag| tag.oid.clone());
            let expected_remote = if requested.starts_with("refs/remotes/") {
                Some(true)
            } else if requested.starts_with("refs/heads/") {
                Some(false)
            } else {
                None
            };
            let requested = requested
                .strip_prefix("refs/heads/")
                .or_else(|| requested.strip_prefix("refs/remotes/"))
                .unwrap_or(requested);
            let selected = if requested == "HEAD" {
                current.as_str()
            } else {
                requested
            };
            let matching = tips
                .iter()
                .filter(|(_, name, remote)| {
                    name == selected
                        && if *remote {
                            expected_remote == Some(true)
                        } else {
                            expected_remote.is_none_or(|expected| !expected)
                        }
                })
                .collect::<Vec<_>>();
            if let Some(tag_oid) = tag_selected {
                let oid = Oid::from_str(&tag_oid).map_err(|error| error.to_string())?;
                tips.clear();
                tips.push((oid, requested.to_owned(), false));
            } else {
                if matching.len() != 1 {
                    return Err("Requested Git Graph reference is missing or ambiguous".into());
                }
                let tip = (*matching[0]).clone();
                tips.clear();
                tips.push(tip);
            }
        }
        let mut walk_roots = Vec::new();
        let mut pushed = HashSet::new();
        for (oid, _, _) in &tips {
            if pushed.insert(*oid) {
                walk_roots.push(*oid);
            }
        }
        let mut file_history_paths: HashMap<Oid, Vec<PathBuf>> = HashMap::new();
        if let Some(filter) = &filter {
            if !filter.directory {
                for (oid, _, _) in &tips {
                    file_history_paths
                        .entry(*oid)
                        .or_default()
                        .push(filter.relative_to_repo.clone());
                }
            }
        }
        if !options.favorites_only && options.selected_ref.is_none() {
            if let Some(head_oid) = head.as_ref().and_then(|head| history_ref_commit(head, &mut resolved_refs)) {
                walk_roots.push(head_oid);
                if filter.as_ref().is_some_and(|filter| !filter.directory) {
                    file_history_paths
                        .entry(head_oid)
                        .or_default()
                        .push(filter.as_ref().unwrap().relative_to_repo.clone());
                }
            }
        }
        let mut labels_by_tip: HashMap<Oid, Vec<String>> = HashMap::new();
        // Walking a subset of history must not erase real labels on the
        // commits that remain visible. Index the complete ref inventory,
        // including tags, so both local and full-history search see all refs.
        for branch in &branches {
            check_cancelled(&cancelled)?;
            let oid = Oid::from_str(&branch.oid).map_err(|e| e.to_string())?;
            let label = if branch.remote { format!("refs/remotes/{}", branch.name) }
                else if branch.name.starts_with("refs/") { format!("refs/heads/{}", branch.name) }
                else { branch.name.clone() };
            labels_by_tip.entry(oid).or_default().push(label);
        }
        for tag in &tags {
            check_cancelled(&cancelled)?;
            let oid = Oid::from_str(&tag.oid).map_err(|e| e.to_string())?;
            labels_by_tip.entry(oid).or_default().push(format!("refs/tags/{}", tag.name));
        }
        let requested = if options.max_commits == 0 {
            MAX_HISTORY
        } else {
            options.max_commits.clamp(MAX_HISTORY, MAX_HISTORY_PAGE)
        };
        let unfiltered = filter.is_none() && search.is_none();
        // File renames and full-message searches need the original objects.
        // Shallow boundaries also stay on the original read path.
        let revision_key = if unfiltered && repository_relative_root.is_some() {
            HistoryRevisionKey::from_repository(&repo, &walk_roots)
        } else {
            None
        };
        let previous_page = previous.filter(|old| {
            revision_key.as_ref().is_some_and(|key| {
                old.revision_order.as_ref().is_some_and(|order| {
                    order.key.git_dir == key.git_dir && order.key.common_dir == key.common_dir
                })
            })
                && old.repository_relative_root == repository_relative_root
                && old.truncated && !old.scan_limit_reached
                && old.commits.len() < requested
        });
        let mut reusable_prefix = previous_page.map(|old| old.commits.as_slice()).unwrap_or_default();
        let mut revision_order = None;
        let mut revision_order_reused = false;
        if let Some(key) = revision_key {
            if let Some(old) = previous_page.and_then(|old| old.revision_order.as_ref()) {
                if old.key == key {
                    if old.objects_available(&repo, requested, &cancelled)? {
                        revision_order = Some(Arc::clone(old));
                        revision_order_reused = true;
                    } else {
                        reusable_prefix = &[];
                    }
                }
            }
            if revision_order.is_none() {
                revision_order = Some(Arc::new(HistoryRevisionOrder::collect(&repo, key, &cancelled)?));
            }
        }
        let walk: Box<dyn Iterator<Item = Result<Oid, git2::Error>> + '_> =
            if let Some(order) = revision_order.as_ref() {
                Box::new(order.oids.iter().copied().map(Ok))
            } else {
                Box::new(history_revwalk(&repo, &walk_roots)?)
            };
        let mut reused = 0usize;
        let mut commits = Vec::with_capacity(requested.min(reusable_prefix.len().saturating_add(MAX_HISTORY)));
        let mut remaining_message_bytes = MAX_RETAINED_HISTORY_MESSAGE_BYTES;
        let mut scanned = 0usize;
        let mut scan_limit_reached = false;
        let scan_limit = if filter.is_some() {
            MAX_FILTER_SCAN
        } else if search.is_some() {
            MAX_HISTORY_SEARCH_SCAN
        } else {
            usize::MAX
        };
        for oid in walk {
            check_cancelled(&cancelled)?;
            if scanned >= scan_limit {
                truncated = true;
                scan_limit_reached = true;
                break;
            }
            scanned += 1;
            let oid = oid.map_err(|e| e.to_string())?;
            if unfiltered && commits.len() >= requested {
                truncated = true;
                break;
            }
            if let Some((old, remaining)) = reusable_prefix.split_first() {
                if Oid::from_str(&old.oid).ok() == Some(oid) {
                    let mut row = old.clone();
                    row.labels = labels_by_tip.remove(&oid).unwrap_or_default();
                    if let Some(message) = row.full_message.as_ref() {
                        if message.len() > remaining_message_bytes {
                            row.full_message = None;
                        } else {
                            remaining_message_bytes -= message.len();
                        }
                    }
                    commits.push(row);
                    reused += 1;
                    reusable_prefix = remaining;
                    continue;
                }
                // A moved ref or changed walk order invalidates the suffix.
                reusable_prefix = &[];
            }
            let commit = repo.find_commit(oid).map_err(|e| e.to_string())?;
            if let Some(filter) = &filter {
                check_cancelled(&cancelled)?;
                let first_parent = if commit.parent_count() > 0 {
                    Some(commit.parent(0).map_err(|error| error.to_string())?)
                } else {
                    None
                };
                let parent_tree = first_parent
                    .as_ref()
                    .map(|parent| parent.tree().map_err(|error| error.to_string()))
                    .transpose()?;
                let tree = commit.tree().map_err(|error| error.to_string())?;
                let mut diff = repo
                    .diff_tree_to_tree(parent_tree.as_ref(), Some(&tree), None)
                    .map_err(|error| error.to_string())?;
                let touched = if filter.directory {
                    filter.touches(&diff)
                } else {
                    let aliases = file_history_paths.remove(&oid).unwrap_or_default();
                    let (touched, previous) = filter.trace_file(&mut diff, &aliases)?;
                    if let Some(parent) = first_parent {
                        let next = file_history_paths.entry(parent.id()).or_default();
                        for alias in previous {
                            if !next.contains(&alias) && next.len() < MAX_FILE_HISTORY_ALIASES {
                                next.push(alias);
                            }
                        }
                    }
                    touched
                };
                if !touched {
                    continue;
                }
            }
            let labels = labels_by_tip.remove(&oid).unwrap_or_default();
            if let Some(query) = &search {
                let label_refs = labels.iter().map(String::as_str).collect::<Vec<_>>();
                if !query.commit_fields(
                    &oid.to_string(),
                    commit.message().unwrap_or(""),
                    commit.author().name().unwrap_or("Unknown"),
                    &label_refs,
                ) {
                    continue;
                }
            }
            if commits.len() >= requested {
                truncated = true;
                break;
            }
            commits.push(GitCommitRow {
                oid: oid.to_string(),
                short: oid.to_string()[..8].to_owned(),
                subject: subject(
                    commit.summary().ok().flatten().unwrap_or("(no subject)"),
                    110,
                ),
                full_message: retain_commit_message(commit.message_raw().ok(), &mut remaining_message_bytes),
                author: subject(commit.author().name().unwrap_or("Unknown"), 48),
                timestamp: commit.time().seconds(),
                parents: commit.parent_count(),
                parent_ids: commit.parent_ids().map(|id| id.to_string()).collect(),
                labels,
            });
        }
        check_cancelled(&cancelled)?;
        if search.is_none()
            && filter
                .as_ref()
                .is_some_and(|filter| filter.missing_at_worktree && commits.is_empty())
        {
            return Err(
                "Git Graph deleted file has no matching history within the scan limit".into(),
            );
        }
        let mut remotes = repo.remotes().map_err(|e| e.to_string())?.iter().flatten().flatten().map(str::to_owned).collect::<Vec<_>>();
        remotes.sort();
        let tracking=if options.shows_current_worktree(&current,""){local_graph_tracking(&repo)}else{None};
        check_cancelled(&cancelled)?;
        Ok((Self {
            current,
            repository_relative_root,
            branches,
            tags,
            remotes,
            commits,
            truncated,
            scanned_commits: scanned,
            scan_limit_reached,
            merged_branch_refs,
            merged_target_oid,
            tracking,
            revision_order,
            revision_order_reused,
        }, reused))
    }
}

impl GitHistorySnapshot {
    /// Return a pure display copy. Real commit SHA/parents in the cached
    /// snapshot and all Git operations remain anchored to original history.
    /// Exactly mirrors Classic's hide-names / collapse-target-lane semantics.
    pub fn display_commits(&self, visibility: GitMergedBranchVisibility) -> Vec<GitCommitRow> {
        let mut rows = self.commits.clone();
        if visibility == GitMergedBranchVisibility::ShowAll {
            return rows;
        }
        let merged: HashSet<&str> = self.merged_branch_refs.iter().map(String::as_str).collect();
        for row in &mut rows {
            row.labels.retain(|label| !merged.contains(label.as_str()));
        }
        if visibility != GitMergedBranchVisibility::HideMergedGraph {
            return rows;
        }
        let Some(target_oid) = self.merged_target_oid.as_deref() else {
            return rows;
        };
        // A selected target outside this bounded page cannot safely be
        // projected; use names-only filtering until more commits are loaded.
        let by_oid: HashMap<&str, &GitCommitRow> = self
            .commits
            .iter()
            .map(|row| (row.oid.as_str(), row))
            .collect();
        if !by_oid.contains_key(target_oid) {
            return rows;
        }
        let mut target_reachable = HashSet::new();
        let mut stack = vec![target_oid];
        while let Some(oid) = stack.pop() {
            if !target_reachable.insert(oid) {
                continue;
            }
            if let Some(row) = by_oid.get(oid) {
                stack.extend(row.parent_ids.iter().map(String::as_str));
            }
        }
        let indices = rows
            .iter()
            .enumerate()
            .filter_map(|(index, row)| target_reachable.contains(row.oid.as_str()).then_some(index))
            .collect::<Vec<_>>();
        for pair in indices.windows(2) {
            let parent = rows[pair[1]].oid.clone();
            rows[pair[0]].parent_ids = vec![parent];
        }
        if let Some(last) = indices.last().copied() {
            rows[last].parent_ids.truncate(1);
        }
        rows
    }
}

fn bounded_patch(diff: &git2::Diff<'_>) -> Result<String, String> {
    let mut patch = String::new();
    diff.print(DiffFormat::Patch, |_, _, line| {
        if patch.len() < MAX_PATCH {
            if matches!(line.origin(), '+' | '-' | ' ') {
                patch.push(line.origin());
            }
            let raw = String::from_utf8_lossy(line.content());
            for ch in raw.chars() {
                if patch.len() + ch.len_utf8() > MAX_PATCH {
                    break;
                }
                patch.push(ch);
            }
        }
        true
    })
    .map_err(|e| e.to_string())?;
    if patch.len() == MAX_PATCH {
        patch.push_str("\n... patch preview limited");
    }
    Ok(patch)
}

/// Preview a commit's first-parent patch (merge commits show first-parent).
pub fn preview_commit(workspace: &Path, sha: &str) -> Result<String, String> {
    if sha.len() != 40 || !sha.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("Invalid full commit ID".into());
    }
    let repo = repo_in(workspace)?;
    let oid = Oid::from_str(sha).map_err(|e| e.to_string())?;
    let commit = repo.find_commit(oid).map_err(|e| e.to_string())?;
    let current = commit.tree().map_err(|e| e.to_string())?;
    let parent = if commit.parent_count() > 0 {
        Some(
            commit
                .parent(0)
                .map_err(|e| e.to_string())?
                .tree()
                .map_err(|e| e.to_string())?,
        )
    } else {
        None
    };
    let mut opts = git2::DiffOptions::new();
    opts.context_lines(3);
    let diff = repo
        .diff_tree_to_tree(parent.as_ref(), Some(&current), Some(&mut opts))
        .map_err(|e| e.to_string())?;
    let patch = bounded_patch(&diff)?;
    Ok(format!(
        "Commit {sha}\n{}\nAuthor: {}\nParents: {}\n\n{}",
        commit.summary().ok().flatten().unwrap_or("(no subject)"),
        commit.author().name().unwrap_or("Unknown"),
        commit.parent_count(),
        if patch.is_empty() {
            "(no first-parent text changes)"
        } else {
            &patch
        }
    ))
}

/// Compare the current local branch with another local branch. No files,
/// refs, Git index or worktree state are changed by this operation.
pub fn compare_local_branch(workspace: &Path, branch: &str) -> Result<String, String> {
    if branch.is_empty() || branch.len() > 255 || branch.contains(['\n', '\r', '\0']) {
        return Err("Enter a valid local branch to compare".into());
    }
    let repo = repo_in(workspace)?;
    let current = repo
        .head()
        .map_err(|e| e.to_string())?
        .peel_to_commit()
        .map_err(|e| e.to_string())?;
    let current_name = repo
        .head()
        .ok()
        .and_then(|h| h.shorthand().ok().map(str::to_owned))
        .unwrap_or_else(|| "HEAD".into());
    let other = repo
        .find_branch(branch, BranchType::Local)
        .map_err(|e| e.to_string())?
        .get()
        .peel_to_commit()
        .map_err(|e| e.to_string())?;
    let (ahead, behind) = repo
        .graph_ahead_behind(other.id(), current.id())
        .map_err(|e| e.to_string())?;
    let current_tree = current.tree().map_err(|e| e.to_string())?;
    let other_tree = other.tree().map_err(|e| e.to_string())?;
    let diff = repo
        .diff_tree_to_tree(Some(&current_tree), Some(&other_tree), None)
        .map_err(|e| e.to_string())?;
    let patch = bounded_patch(&diff)?;
    Ok(format!(
        "Compare {branch} vs {current_name}\n{branch}: {ahead} ahead / {behind} behind\n\n{}",
        if patch.is_empty() {
            "(trees are identical)"
        } else {
            &patch
        }
    ))
}

/// Read-only Host-authorized two-ref Git range comparison. Match Classic's
/// merge-base..head semantics; never touch worktree files or the index.
pub fn compare_git_refs(
    workspace: &Path,
    base_ref: &str,
    head_ref: &str,
    scope: Option<&str>,
) -> Result<String, String> {
    fn valid_ref(name: &str) -> bool {
        !name.is_empty()
            && name.len() <= 128
            && !name.starts_with('-')
            && !name.contains("..")
            && !name.contains("@{")
            && !name.ends_with(['.', '/'])
            && name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"/._-".contains(&c))
    }
    if !valid_ref(base_ref) || !valid_ref(head_ref) {
        return Err("Invalid Git comparison ref".into());
    }
    let repo = repo_in(workspace)?;
    let base = repo
        .revparse_single(base_ref)
        .and_then(|value| value.peel_to_commit())
        .map_err(|_| format!("Git base ref unavailable: {base_ref}"))?;
    let head = repo
        .revparse_single(head_ref)
        .and_then(|value| value.peel_to_commit())
        .map_err(|_| format!("Git head ref unavailable: {head_ref}"))?;
    let ancestor = repo
        .merge_base(base.id(), head.id())
        .map_err(|_| "Refs have no common merge base".to_string())?;
    let merge_tree = repo
        .find_commit(ancestor)
        .and_then(|commit| commit.tree())
        .map_err(|e| e.to_string())?;
    let head_tree = head.tree().map_err(|e| e.to_string())?;
    let mut options = DiffOptions::new();
    options.context_lines(3);
    if let Some(scope) = scope {
        use std::path::Component;
        let relative = Path::new(scope);
        if scope.is_empty()
            || scope.len() > 1024
            || !relative
                .components()
                .all(|part| matches!(part, Component::Normal(_)))
        {
            return Err("Invalid Git comparison subdirectory".into());
        }
        let repo_root = repo.workdir().ok_or("Git worktree path unavailable")?;
        let target = dunce::canonicalize(workspace.join(relative))
            .map_err(|_| "Git comparison scope unavailable".to_string())?;
        if !target.is_dir() || !target.starts_with(repo_root) {
            return Err("Git comparison scope outside worktree".into());
        }
        let in_repo = target
            .strip_prefix(repo_root)
            .map_err(|_| "Invalid Git scope".to_string())?;
        options.pathspec(in_repo);
    }
    let diff = repo
        .diff_tree_to_tree(Some(&merge_tree), Some(&head_tree), Some(&mut options))
        .map_err(|e| e.to_string())?;
    let patch = bounded_patch(&diff)?;
    let (ahead, behind) = repo
        .graph_ahead_behind(head.id(), base.id())
        .map_err(|e| e.to_string())?;
    Ok(format!("Compare {base_ref}..{head_ref}\nBase: {}\nHead: {}\nMerge base: {ancestor}\nHead: {ahead} ahead / {behind} behind\n\n{}",
        base.id(), head.id(), if patch.is_empty() { "(no changed files in this scope)" } else { &patch }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::fs;


    #[test]
    fn history_retains_full_utf8_messages_and_rejects_incomplete_records() {
        let dir = tempfile::tempdir().unwrap();
        let repo = Repository::init(dir.path()).unwrap();
        let sig = git2::Signature::now("Message fixture", "fixture@example.invalid").unwrap();
        let tree = repo.find_tree(repo.treebuilder(None).unwrap().write().unwrap()).unwrap();
        let message = "Short subject\n\n完整提交訊息：body-only needle 😀\n";
        let oid = repo.commit(Some("HEAD"), &sig, &sig, message, &tree, &[]).unwrap();
        let history = GitHistorySnapshot::load(dir.path()).unwrap();
        let row = history.commits.iter().find(|row| row.oid == oid.to_string()).unwrap();
        assert_eq!(row.subject, "Short subject");
        assert_eq!(row.full_message.as_deref(), Some(message));
        let mut remaining = 3;
        assert!(retain_commit_message(Some("😀"), &mut remaining).is_none());
        assert_eq!(remaining, 3);
        assert_eq!(retain_commit_message(Some("abc"), &mut remaining).as_deref(), Some("abc"));
        assert_eq!(remaining, 0);
        assert!(retain_commit_message(Some("x"), &mut remaining).is_none());
        let mut remaining = MAX_RETAINED_HISTORY_MESSAGE_BYTES;
        let oversized = "x".repeat(MAX_RETAINED_COMMIT_MESSAGE_BYTES + 1);
        assert!(retain_commit_message(Some(&oversized), &mut remaining).is_none());
        assert!(retain_commit_message(None, &mut remaining).is_none());
        assert_eq!(remaining, MAX_RETAINED_HISTORY_MESSAGE_BYTES);
    }

    #[test]
    fn graph_tracking_reads_exact_local_upstream_and_anchors_real_divergence() {
        let dir=tempfile::tempdir().unwrap();
        let repo=Repository::init(dir.path()).unwrap();
        let sig=git2::Signature::now("Tracking fixture","tracking@example.invalid").unwrap();
        let tree=repo.find_tree(repo.treebuilder(None).unwrap().write().unwrap()).unwrap();
        let base=repo.commit(Some("HEAD"),&sig,&sig,"base",&tree,&[]).unwrap();
        let local=repo.commit(Some("HEAD"),&sig,&sig,"local",&tree,&[&repo.find_commit(base).unwrap()]).unwrap();
        let remote1=repo.commit(None,&sig,&sig,"remote 1",&tree,&[&repo.find_commit(base).unwrap()]).unwrap();
        let remote2=repo.commit(None,&sig,&sig,"remote 2",&tree,&[&repo.find_commit(remote1).unwrap()]).unwrap();
        repo.remote("origin","https://example.invalid/never-fetch.git").unwrap();
        repo.reference("refs/remotes/origin/tracked",remote2,false,"fixture").unwrap();
        let name=repo.head().unwrap().shorthand().unwrap().to_owned();
        repo.find_branch(&name,BranchType::Local).unwrap().set_upstream(Some("origin/tracked")).unwrap();
        let before=repo.head().unwrap().target();
        let options=GitHistoryOptions{all_branches:true,..Default::default()};
        let snapshot=GitHistorySnapshot::load_filtered(dir.path(),&options).unwrap();
        let tracking=snapshot.tracking.as_ref().unwrap();
        assert_eq!(tracking.head_oid,local.to_string());
        assert_eq!(tracking.upstream_ref,"refs/remotes/origin/tracked");
        assert_eq!(tracking.upstream_oid,remote2.to_string());
        assert_eq!(tracking.merge_base,base.to_string());
        assert_eq!((tracking.ahead,tracking.behind),(1,2));
        let boundaries=snapshot.tracking_boundaries(&options,"");
        assert_eq!(boundaries.len(),2);
        assert_eq!(boundaries[0].kind,GitGraphBoundaryKind::Outgoing);
        assert_eq!(boundaries[0].anchor_oid,local.to_string());
        assert_eq!(boundaries[1].kind,GitGraphBoundaryKind::Incoming);
        assert_eq!(boundaries[1].anchor_oid,base.to_string());
        let graph=crate::git_graph_render::PreparedGitGraph::new(&snapshot,GitMergedBranchVisibility::ShowAll,false);
        let indices=std::sync::Arc::new((0..graph.rows.len()).collect());
        let projection=crate::git_graph_render::GraphViewportProjection::new(indices,&graph,boundaries.clone());
        let entries=projection.viewport(0..projection.len()).collect::<Vec<_>>();
        assert_eq!(entries.len(),snapshot.commits.len()+2);
        for pair in entries.windows(2) {
            if let crate::git_graph_render::GraphViewportEntry::Boundary{anchor,boundary}=&pair[0] {
                assert_eq!(pair[1],crate::git_graph_render::GraphViewportEntry::Commit(*anchor));
                assert_eq!(snapshot.commits[*anchor].oid,boundary.anchor_oid);
            }
        }
        assert!(snapshot.tracking_boundaries(&options,"local").is_empty());
        let unrelated=GitHistoryOptions{selected_ref:Some("refs/remotes/origin/tracked".into()),..options.clone()};
        assert!(snapshot.tracking_boundaries(&unrelated,"").is_empty());
        assert!(GitHistorySnapshot::load_filtered(dir.path(),&unrelated).unwrap().tracking.is_none());
        let favorite=GitHistoryOptions{favorites_only:true,..options.clone()};
        assert!(snapshot.tracking_boundaries(&favorite,"").is_empty());
        let local_index=graph.rows.iter().position(|row|row.commit.oid==local.to_string()).unwrap();
        let partial=crate::git_graph_render::GraphViewportProjection::new(std::sync::Arc::new(vec![local_index]),&graph,boundaries);
        assert_eq!(partial.len(),2,"off-page merge base must not fabricate an incoming row");
        assert_eq!(partial.viewport(1..100).collect::<Vec<_>>(),vec![crate::git_graph_render::GraphViewportEntry::Commit(local_index)]);
        assert!(partial.viewport(100..200).next().is_none());
        assert_eq!(repo.head().unwrap().target(),before);
        assert_eq!(repo.find_reference("refs/remotes/origin/tracked").unwrap().target(),Some(remote2));
        repo.reference("refs/remotes/origin/tracked",local,true,"now equal").unwrap();
        assert!(GitHistorySnapshot::load_filtered(dir.path(),&options).unwrap().tracking.is_none());
        repo.find_reference("refs/remotes/origin/tracked").unwrap().delete().unwrap();
        assert!(GitHistorySnapshot::load_filtered(dir.path(),&options).unwrap().tracking.is_none());
    }

    #[test]
    fn page_expansion_preserves_only_identical_history_perspective() {
        let original=GitHistoryOptions{
            all_branches:true,favorites_only:true,favorites:vec!["main".into()],
            selected_ref:Some("refs/heads/main".into()),max_commits:96,
            merged_target_ref:Some("refs/heads/main".into()),
            ..Default::default()
        };
        let mut expanded=original.clone();
        expanded.max_commits=192;
        assert!(original.same_history_perspective(&expanded));
        for changed in [
            GitHistoryOptions{all_branches:false,..expanded.clone()},
            GitHistoryOptions{favorites_only:false,..expanded.clone()},
            GitHistoryOptions{favorites:vec!["other".into()],..expanded.clone()},
            GitHistoryOptions{selected_ref:None,..expanded.clone()},
            GitHistoryOptions{merged_target_ref:None,..expanded.clone()},
            GitHistoryOptions{merged_visibility:GitMergedBranchVisibility::HideMergedGraph,..expanded.clone()},
            GitHistoryOptions{git_diff_root:Some("nested".into()),..expanded.clone()},
            GitHistoryOptions{file_path:Some("src/lib.rs".into()),..expanded.clone()},
            GitHistoryOptions{search_query:Some("query".into()),..expanded.clone()},
        ] { assert!(!original.same_history_perspective(&changed)); }
    }

    #[test]
    fn root_pins_do_not_decorate_nested_repo_or_invalidate_ordinary_history(){
        let root=GitHistoryOptions{favorites:vec!["main".into()],..Default::default()};
        let changed=GitHistoryOptions{favorites:vec!["other".into()],..root.clone()};
        assert!(root.same_history_perspective(&changed));
        let nested=GitHistoryOptions{git_diff_root:Some("nested".into()),..root.clone()};
        assert!(nested.graph_favorites().is_empty());
        assert!(!nested.supports_shared_favorites());
        assert!(!root.same_history_perspective(&nested));
    }
    #[test]
    fn scoped_graph_reads_only_pins_for_actual_repository(){
        let dir=tempfile::tempdir().unwrap();
        let root=dir.path();
        let repo=Repository::init(root).unwrap();
        let nested=root.join("nested");
        let sub=Repository::init(&nested).unwrap();
        let sig=git2::Signature::now("fixture","fixture@example.invalid").unwrap();
        for repo in [&repo,&sub]{
            let tree=repo.find_tree(repo.treebuilder(None).unwrap().write().unwrap()).unwrap();
            let commit=repo.commit(Some("HEAD"),&sig,&sig,"fixture",&tree,&[]).unwrap();
            let commit=repo.find_commit(commit).unwrap();
            repo.branch("topic",&commit,false).unwrap();
            repo.branch("other",&commit,false).unwrap();
        }
        let options=GitHistoryOptions{
            all_branches:true,favorites_only:true,favorites:vec!["other".into()],
            git_diff_root:Some("nested".into()),
            scoped_favorites:Some(ScopedGitFavorites{directory:"nested".into(),relative_root:Some("nested".into()),scope_key:"[\"p\",\"nested\"]".into(),branches:vec!["topic".into()],confirmed:true}),
            ..Default::default()
        };
        let history=GitHistorySnapshot::load_filtered(root,&options).unwrap();
        assert_eq!(history.repository_relative_root,Some(Some("nested".into())));
        assert_eq!(history.branches.iter().filter(|row|row.favorite).map(|row|row.name.as_str()).collect::<Vec<_>>(),vec!["topic"]);
        let stale=GitHistoryOptions{scoped_favorites:Some(ScopedGitFavorites{relative_root:None,..options.scoped_favorites.clone().unwrap()}),..options.clone()};
        let stale_history=GitHistorySnapshot::load_filtered(root,&stale).unwrap();
        assert!(stale_history.branches.iter().all(|row|!row.favorite));
        let root_options=GitHistoryOptions{git_diff_root:None,..options};
        let history=GitHistorySnapshot::load_filtered(root,&root_options).unwrap();
        assert_eq!(history.repository_relative_root,Some(None));
        assert_eq!(history.branches.iter().filter(|row|row.favorite).map(|row|row.name.as_str()).collect::<Vec<_>>(),vec!["other"]);
    }

    #[test]
    fn searchable_branch_inventory_reaches_past_old_eighty_ref_cap_without_writing_git() {
        let dir = tempfile::tempdir().unwrap();
        let repo = Repository::init(dir.path()).unwrap();
        let sig = git2::Signature::now("Picker", "picker@example.invalid").unwrap();
        fs::write(dir.path().join("inventory.txt"), "base").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(Path::new("inventory.txt")).unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let base = repo
            .commit(Some("HEAD"), &sig, &sig, "base", &tree, &[])
            .unwrap();
        let base_commit = repo.find_commit(base).unwrap();
        for n in 0..125 {
            repo.branch(&format!("feat/search-{n:03}"), &base_commit, false)
                .unwrap();
        }
        repo.reference(
            "refs/remotes/origin/search-remote-124",
            base,
            false,
            "picker test",
        )
        .unwrap();
        // Packed refs exercise the full inventory beyond the old 2,048 cap
        // without writing thousands of loose files in the test fixture.
        let mut packed = String::from("# pack-refs with: sorted\n");
        for n in 0..2050 {
            use std::fmt::Write as _;
            writeln!(packed, "{base} refs/heads/packed/topic-{n:04}").unwrap();
        }
        for n in 0..160 {
            use std::fmt::Write as _;
            writeln!(packed, "{base} refs/tags/release-{n:03}").unwrap();
        }
        fs::write(repo.path().join("packed-refs"), packed).unwrap();
        let before = repo.head().unwrap().target();
        let loaded = GitHistorySnapshot::load_filtered(
            dir.path(),
            &GitHistoryOptions {
                all_branches: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(loaded.branches.len(), 2177);
        assert_eq!(loaded.tags.len(), 160);
        assert_eq!(loaded.commits[0].labels.len(), 2337);
        assert!(loaded.commits[0].labels.contains(&"packed/topic-2049".into()));
        assert!(loaded.commits[0].labels.contains(&"refs/tags/release-159".into()));
        let prepared = crate::git_graph_render::PreparedGitGraph::new(&loaded, GitMergedBranchVisibility::ShowAll, false);
        assert_eq!(prepared.rows[0].labels.len(), 2337, "projection must not duplicate tag labels");
        let query = crate::git_graph_search::GitGraphSearch::parse("release-159");
        assert_eq!(prepared.matching_indices(&query, false), vec![0]);
        let tag = GitHistorySnapshot::load_filtered(dir.path(), &GitHistoryOptions { selected_ref: Some("refs/tags/release-159".into()), ..Default::default() }).unwrap();
        assert_eq!(tag.commits[0].labels.len(), 2337, "tag perspective must retain real refs");
        assert!(!loaded.truncated, "branch count must not masquerade as truncated commit history");
        assert!(loaded.branches.iter().any(|row| row.name == "packed/topic-2049"));
        let favorite_only = GitHistorySnapshot::load_filtered(
            dir.path(), &GitHistoryOptions { favorites_only: true, ..Default::default() }
        ).unwrap();
        assert!(favorite_only.commits.is_empty());
        assert_eq!(favorite_only.branches.len(), loaded.branches.len(), "zero favorites still permits adding a new one");
        assert!(!loaded
            .branches
            .iter()
            .all(|row| row.name != "feat/search-124"));
        let last = filter_git_branch_picker(&loaded.branches, "SEARCH-124", false);
        assert_eq!(last.match_count, 1);
        assert_eq!(last.rows[0].name, "feat/search-124");
        assert!(!last.rows[0].remote);
        let remote = filter_git_branch_picker(&loaded.branches, "remote:origin/search", false);
        assert_eq!(remote.match_count, 1);
        assert!(remote.rows[0].remote);
        assert_eq!(
            filter_git_branch_picker(&loaded.branches, "remote:origin/search", true).match_count,
            0
        );
        let all = filter_git_branch_picker(&loaded.branches, "", false);
        assert_eq!(all.match_count, loaded.branches.len());
        assert_eq!(all.rows.len(), MAX_BRANCH_PICKER_ROWS);
        // Remote refs remain searchable after choosing a HEAD-only scope.
        let head_only =
            GitHistorySnapshot::load_filtered(dir.path(), &GitHistoryOptions::default()).unwrap();
        assert_eq!(
            filter_git_branch_picker(&head_only.branches, "remote:origin/search", false)
                .match_count,
            1
        );
        let selected = GitHistorySnapshot::load_filtered(
            dir.path(),
            &GitHistoryOptions {
                selected_ref: Some("refs/heads/feat/search-124".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(selected.commits[0].oid, base.to_string());
        assert_eq!(repo.head().unwrap().target(), before);
    }

    #[test]
    fn progressive_history_limit_grows_past_512_and_stops_at_the_budget() {
        let mut current = 0;
        let mut pages = 0;
        while let Some(next) = next_history_limit(current) {
            assert!(next > current);
            current = next;
            pages += 1;
        }
        assert_eq!(current, MAX_HISTORY_PAGE);
        assert!(pages < 20);
        assert_eq!(MAX_HISTORY_PAGE, 32_768);
        assert_eq!(next_history_limit(8192), Some(12_288));
        assert_eq!(next_history_limit(32_768), None);
    }

    #[test]
    fn merged_projection_matches_classic_and_preserves_real_parent_edges() {
        fn commit(id: &str, parents: &[&str], labels: &[&str]) -> GitCommitRow {
            GitCommitRow {
                oid: id.into(),
                short: id.into(),
                subject: id.into(),
                full_message: Some(Arc::from(id)),
                author: "Test".into(),
                timestamp: 0,
                parents: parents.len(),
                parent_ids: parents.iter().map(|s| (*s).into()).collect(),
                labels: labels.iter().map(|s| (*s).into()).collect(),
            }
        }
        let source = vec![
            commit("m5", &["m4", "f2"], &["main"]),
            commit("f2", &["f1"], &["merged-feature"]),
            commit("f1", &["m3"], &[]),
            commit("m4", &["m3", "g2"], &[]),
            commit("g2", &["g1"], &["refs/tags/v1.0"]),
            commit("g1", &["m2"], &[]),
            commit("m3", &["m2"], &[]),
            commit("m2", &["m1"], &[]),
            commit("m1", &[], &[]),
        ];
        let snapshot = GitHistorySnapshot {
            current: "main".into(),
            repository_relative_root:Some(None),
            branches: vec![],
            tags: vec![],
            remotes: vec![],
            commits: source.clone(),
            truncated: false,
            scanned_commits: source.len(),
            scan_limit_reached: false,
            merged_branch_refs: vec!["merged-feature".into()],
            merged_target_oid: Some("m5".into()),
            tracking: None,
            revision_order: None,
            revision_order_reused: false,
        };
        assert_eq!(
            snapshot.display_commits(GitMergedBranchVisibility::ShowAll)[0].parent_ids,
            vec!["m4", "f2"]
        );
        let names = snapshot.display_commits(GitMergedBranchVisibility::HideMergedNames);
        assert!(names[1].labels.is_empty());
        assert_eq!(names[0].parent_ids, vec!["m4", "f2"]);
        assert_eq!(names[4].labels, vec!["refs/tags/v1.0"]);
        let flat = snapshot.display_commits(GitMergedBranchVisibility::HideMergedGraph);
        let parents = flat
            .iter()
            .map(|r| r.parent_ids.clone())
            .collect::<Vec<_>>();
        assert_eq!(
            parents,
            vec![
                vec!["f2"],
                vec!["f1"],
                vec!["m4"],
                vec!["g2"],
                vec!["g1"],
                vec!["m3"],
                vec!["m2"],
                vec!["m1"],
                vec![],
            ]
        );
        assert!(flat[1].labels.is_empty());
        assert_eq!(
            flat[0].parents, 2,
            "real merge parents used by commit actions"
        );
        assert_eq!(snapshot.commits[0].parent_ids, vec!["m4", "f2"]);
        assert_eq!(snapshot.commits[1].labels, vec!["merged-feature"]);
        let layout = crate::git_graph_layout::layout_git_graph(
            &flat
                .iter()
                .map(|r| crate::git_graph_layout::GraphCommit {
                    oid: r.oid.clone(),
                    parents: r.parent_ids.clone(),
                })
                .collect::<Vec<_>>(),
        )
        .unwrap();
        assert_eq!(layout.max_lanes, 1);
        let missing = GitHistorySnapshot {
            merged_target_oid: Some("older-than-current-page".into()),
            ..snapshot
        };
        let names_fallback = missing.display_commits(GitMergedBranchVisibility::HideMergedGraph);
        assert_eq!(names_fallback[0].parent_ids, vec!["m4", "f2"]);
        assert!(names_fallback[1].labels.is_empty());
    }

    #[test]
    fn merged_ancestry_uses_exact_branch_tips_and_never_mutates_repository() {
        let dir = tempfile::tempdir().unwrap();
        let repo = Repository::init(dir.path()).unwrap();
        let sig = git2::Signature::now("Ancestry", "ancestry@example.invalid").unwrap();
        fs::write(dir.path().join("state.txt"), "base").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(Path::new("state.txt")).unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let base = repo
            .commit(Some("HEAD"), &sig, &sig, "base", &tree, &[])
            .unwrap();
        repo.branch("merged", &repo.find_commit(base).unwrap(), false)
            .unwrap();
        repo.branch("not-merged", &repo.find_commit(base).unwrap(), false)
            .unwrap();
        repo.reference("refs/remotes/origin/stable", base, false, "test")
            .unwrap();
        fs::write(dir.path().join("state.txt"), "separate").unwrap();
        index.add_path(Path::new("state.txt")).unwrap();
        let other_tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let separate = repo
            .commit(
                Some("refs/heads/not-merged"),
                &sig,
                &sig,
                "not-merged tip",
                &other_tree,
                &[&repo.find_commit(base).unwrap()],
            )
            .unwrap();
        fs::write(dir.path().join("state.txt"), "current").unwrap();
        index.add_path(Path::new("state.txt")).unwrap();
        let head_tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let head = repo
            .commit(
                Some("HEAD"),
                &sig,
                &sig,
                "main tip",
                &head_tree,
                &[&repo.find_commit(base).unwrap()],
            )
            .unwrap();
        let before = repo.head().unwrap().target();
        let options = GitHistoryOptions {
            all_branches: true,
            merged_visibility: GitMergedBranchVisibility::HideMergedNames,
            ..Default::default()
        };
        let loaded = GitHistorySnapshot::load_filtered(dir.path(), &options).unwrap();
        assert_eq!(
            loaded.merged_target_oid.as_deref(),
            Some(head.to_string().as_str())
        );
        assert!(loaded.merged_branch_refs.contains(&"merged".into()));
        assert!(loaded
            .merged_branch_refs
            .contains(&"refs/remotes/origin/stable".into()));
        assert!(!loaded.merged_branch_refs.contains(&"not-merged".into()));
        assert!(!loaded.merged_branch_refs.contains(&loaded.current));
        let raw = loaded
            .commits
            .iter()
            .find(|row| row.oid == base.to_string())
            .unwrap();
        assert!(raw.labels.iter().any(|label| label == "merged"));
        let display = loaded.display_commits(GitMergedBranchVisibility::HideMergedNames);
        let visual_base = display
            .iter()
            .find(|row| row.oid == base.to_string())
            .unwrap();
        assert!(!visual_base.labels.iter().any(|label| label == "merged"));
        assert!(!visual_base
            .labels
            .iter()
            .any(|label| label == "refs/remotes/origin/stable"));
        let selected = GitHistorySnapshot::load_filtered(
            dir.path(),
            &GitHistoryOptions {
                merged_target_ref: Some("not-merged".into()),
                ..options.clone()
            },
        )
        .unwrap();
        assert_eq!(
            selected.merged_target_oid.as_deref(),
            Some(separate.to_string().as_str())
        );
        assert!(!selected.merged_branch_refs.contains(&loaded.current));
        assert!(selected.merged_branch_refs.contains(&"merged".into()));
        let missing = GitHistorySnapshot::load_filtered(
            dir.path(),
            &GitHistoryOptions {
                merged_target_ref: Some("not-merged~1".into()),
                ..options
            },
        )
        .unwrap();
        assert!(missing.merged_branch_refs.is_empty());
        assert!(missing.merged_target_oid.is_none());
        assert_eq!(repo.head().unwrap().target(), before);
    }

    #[test]
    fn full_history_search_can_cancel_during_walk_without_changing_git_state() {
        let dir = tempfile::tempdir().unwrap();
        let repo = Repository::init(dir.path()).unwrap();
        let signature = git2::Signature::now("Cancel Test", "cancel@example.invalid").unwrap();
        let mut parent: Option<Oid> = None;
        for n in 0..135 {
            fs::write(dir.path().join("history.txt"), format!("{n}")).unwrap();
            let mut index = repo.index().unwrap();
            index.add_path(Path::new("history.txt")).unwrap();
            let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
            let parents = parent
                .map(|id| vec![repo.find_commit(id).unwrap()])
                .unwrap_or_default();
            parent = Some(
                repo.commit(
                    Some("HEAD"),
                    &signature,
                    &signature,
                    &format!("revision {n}"),
                    &tree,
                    &parents.iter().collect::<Vec<_>>(),
                )
                .unwrap(),
            );
        }
        let original_head = repo.head().unwrap().target();
        let original_file = fs::read(dir.path().join("history.txt")).unwrap();
        let calls = Cell::new(0);
        let options = GitHistoryOptions {
            search_query: Some("message:this-will-not-match".into()),
            ..Default::default()
        };
        let error = GitHistorySnapshot::load_filtered_cancellable(dir.path(), &options, || {
            calls.set(calls.get() + 1);
            calls.get() > 40
        })
        .unwrap_err();
        assert_eq!(error, "Git Graph history scan cancelled");
        assert!(calls.get() > 40);
        assert_eq!(repo.head().unwrap().target(), original_head);
        assert_eq!(
            fs::read(dir.path().join("history.txt")).unwrap(),
            original_file
        );
        assert!(repo.statuses(None).unwrap().is_empty());
    }

    #[test]
    fn pre_cancelled_history_scan_never_opens_repository() {
        let options = GitHistoryOptions::default();
        let error = GitHistorySnapshot::load_filtered_cancellable(
            Path::new("this-repository-does-not-exist"),
            &options,
            || true,
        )
        .unwrap_err();
        assert_eq!(error, "Git Graph history scan cancelled");
    }

    #[test]
    fn bounded_history_load_more_includes_older_commits_without_moving_head() {
        let dir = tempfile::tempdir().unwrap();
        let repo = Repository::init(dir.path()).unwrap();
        let sig = git2::Signature::now("History", "history@example.invalid").unwrap();
        let mut index = repo.index().unwrap();
        let mut parent: Option<git2::Oid> = None;
        for n in 0..110 {
            fs::write(dir.path().join("history.txt"), format!("revision {n}\n")).unwrap();
            index.add_path(Path::new("history.txt")).unwrap();
            let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
            let parents = parent
                .map(|oid| vec![repo.find_commit(oid).unwrap()])
                .unwrap_or_default();
            parent = Some(
                repo.commit(
                    Some("HEAD"),
                    &sig,
                    &sig,
                    &format!("revision {n}"),
                    &tree,
                    &parents.iter().collect::<Vec<_>>(),
                )
                .unwrap(),
            );
        }
        let before = repo.head().unwrap().target();
        let normal = GitHistorySnapshot::load(dir.path()).unwrap();
        assert_eq!(normal.commits.len(), MAX_HISTORY);
        assert!(normal.truncated);
        assert_eq!(normal.revision_order.as_ref().unwrap().oids.len(), 110);
        let expanded = GitHistorySnapshot::load_filtered(
            dir.path(),
            &GitHistoryOptions {
                max_commits: 192,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(expanded.commits.len(), 110);
        assert!(!expanded.truncated);
        assert_eq!(normal.commits[0].oid, expanded.commits[0].oid);
        assert_eq!(repo.head().unwrap().target(), before);

        let options = GitHistoryOptions {
            max_commits: 192,
            ..Default::default()
        };
        let (reused_page, reused) = GitHistorySnapshot::load_filtered_with_reuse(
            dir.path(), &options, Some(&normal), || false,
        ).unwrap();
        assert_eq!(reused, MAX_HISTORY);
        assert!(reused_page.revision_order_reused);
        assert!(Arc::ptr_eq(normal.revision_order.as_ref().unwrap(), reused_page.revision_order.as_ref().unwrap()));
        assert_eq!(reused_page.commits, expanded.commits);
        assert_eq!(reused_page.scanned_commits, expanded.scanned_commits);
        assert_eq!(reused_page.truncated, expanded.truncated);

        // Labels must come from current refs, not the retained page.
        let old_tip = Oid::from_str(&normal.commits[0].oid).unwrap();
        let older_tip = Oid::from_str(&normal.commits[5].oid).unwrap();
        repo.reference("refs/tags/page-marker", old_tip, false, "test").unwrap();
        let tagged_page = GitHistorySnapshot::load(dir.path()).unwrap();
        assert!(tagged_page.commits[0].labels.contains(&"refs/tags/page-marker".into()));
        repo.reference("refs/tags/page-marker", older_tip, true, "test").unwrap();
        let (relabeled, reused) = GitHistorySnapshot::load_filtered_with_reuse(
            dir.path(), &options, Some(&tagged_page), || false,
        ).unwrap();
        assert_eq!(reused, MAX_HISTORY);
        assert!(relabeled.revision_order_reused);
        assert!(!relabeled.commits[0].labels.contains(&"refs/tags/page-marker".into()));
        assert!(relabeled.commits[5].labels.contains(&"refs/tags/page-marker".into()));
        assert_eq!(relabeled.commits, GitHistorySnapshot::load_filtered(dir.path(), &options).unwrap().commits);

        // Searches and path history continue to inspect real commit objects.
        for filtered in [
            GitHistoryOptions {search_query:Some("message:revision".into()), ..options.clone()},
            GitHistoryOptions {file_path:Some("history.txt".into()), ..options.clone()},
        ] {
            let (result, reused) = GitHistorySnapshot::load_filtered_with_reuse(
                dir.path(), &filtered, Some(&normal), || false,
            ).unwrap();
            assert_eq!(reused, 0);
            assert!(!result.revision_order_reused);
            assert!(result.revision_order.is_none());
            assert_eq!(result.commits, GitHistorySnapshot::load_filtered(dir.path(), &filtered).unwrap().commits);
        }
        let calls = Cell::new(0);
        let error = GitHistorySnapshot::load_filtered_reusing_cancellable(
            dir.path(), &options, Some(&normal), || {
                calls.set(calls.get()+1);
                calls.get()>40
            },
        ).unwrap_err();
        assert_eq!(error, "Git Graph history scan cancelled");
        assert_eq!(repo.head().unwrap().target(), before);

        // Changing the selected walk roots must invalidate even when the
        // added branch was already reachable from HEAD.
        let all_initial = GitHistoryOptions { all_branches: true, ..Default::default() };
        let all_expanded = GitHistoryOptions { all_branches: true, ..options.clone() };
        let old_all = GitHistorySnapshot::load_filtered(dir.path(), &all_initial).unwrap();
        repo.branch("older-alias", &repo.find_commit(older_tip).unwrap(), false).unwrap();
        let (new_all, _) = GitHistorySnapshot::load_filtered_with_reuse(
            dir.path(), &all_expanded, Some(&old_all), || false,
        ).unwrap();
        assert!(!new_all.revision_order_reused);
        assert_eq!(new_all.commits, GitHistorySnapshot::load_filtered(dir.path(), &all_expanded).unwrap().commits);

        // Special graph-altering metadata always disables cached ordering.
        let replacement = format!("refs/replace/{old_tip}");
        repo.reference(&replacement, older_tip, false, "test").unwrap();
        let (replaced, reused) = GitHistorySnapshot::load_filtered_with_reuse(
            dir.path(), &options, Some(&normal), || false,
        ).unwrap();
        assert_eq!(reused, 0);
        assert!(!replaced.revision_order_reused);
        assert!(replaced.revision_order.is_none());
        repo.find_reference(&replacement).unwrap().delete().unwrap();

        let grafts = repo.path().join("info/grafts");
        fs::create_dir_all(grafts.parent().unwrap()).unwrap();
        fs::write(&grafts, "").unwrap();
        let (grafted, reused) = GitHistorySnapshot::load_filtered_with_reuse(
            dir.path(), &options, Some(&normal), || false,
        ).unwrap();
        assert_eq!(reused, 0);
        assert!(grafted.revision_order.is_none());
        fs::remove_file(grafts).unwrap();

        // A newly committed HEAD changes walk order; do not append to stale history.
        let parent = repo.find_commit(old_tip).unwrap();
        let tree = parent.tree().unwrap();
        let new_head = repo.commit(Some("HEAD"), &sig, &sig, "new revision", &tree, &[&parent]).unwrap();
        let (changed, reused) = GitHistorySnapshot::load_filtered_with_reuse(
            dir.path(), &options, Some(&normal), || false,
        ).unwrap();
        assert_eq!(reused, 0);
        assert!(!changed.revision_order_reused);
        assert_eq!(changed.commits[0].oid, new_head.to_string());
        assert_eq!(changed.commits, GitHistorySnapshot::load_filtered(dir.path(), &options).unwrap().commits);
        assert_eq!(repo.head().unwrap().target(), Some(new_head));
    }

    #[test]
    fn shared_ref_objects_retain_distinct_labels_and_exact_head() {
        let dir = tempfile::tempdir().unwrap();
        let repo = Repository::init(dir.path()).unwrap();
        let options = GitHistoryOptions { all_branches: true, ..Default::default() };
        let unborn = GitHistorySnapshot::load_filtered(dir.path(), &options).unwrap();
        assert!(unborn.branches.is_empty());
        assert!(unborn.commits.is_empty());

        let sig = git2::Signature::now("Ref Test", "refs@example.invalid").unwrap();
        let tree = repo.find_tree(repo.treebuilder(None).unwrap().write().unwrap()).unwrap();
        let tip = repo.commit(Some("HEAD"), &sig, &sig, "shared tip", &tree, &[]).unwrap();
        let head_name = repo.head().unwrap().shorthand().unwrap().to_owned();
        let commit = repo.find_commit(tip).unwrap();
        repo.branch("alias", &commit, false).unwrap();
        repo.reference("refs/remotes/origin/alias", tip, false, "test").unwrap();
        repo.reference("refs/tags/lightweight", tip, false, "test").unwrap();
        let tag = repo.tag("annotated", commit.as_object(), &sig, "tag", false).unwrap();
        let blob = repo.blob(b"not a commit").unwrap();
        repo.reference("refs/tags/noncommit", blob, false, "test").unwrap();

        let loaded = GitHistorySnapshot::load_filtered(dir.path(), &options).unwrap();
        assert_eq!(loaded.branches.len(), 3);
        assert_eq!(loaded.branches.iter().filter(|row| row.current).count(), 1);
        assert_eq!(loaded.branches[0].name, head_name);
        assert!(loaded.branches[0].current);
        assert!(loaded.branches.iter().all(|row| row.oid == tip.to_string()));
        assert_eq!(loaded.tags.len(), 2);
        assert!(loaded.tags.iter().any(|row| row.name == "annotated" && row.object_oid == tag.to_string()));
        assert!(loaded.tags.iter().all(|row| row.oid == tip.to_string()));
        assert_eq!(loaded.commits.len(), 1);
        let labels = &loaded.commits[0].labels;
        for label in [head_name.as_str(), "alias", "refs/remotes/origin/alias", "refs/tags/lightweight", "refs/tags/annotated"] {
            assert!(labels.iter().any(|value| value == label), "missing {label}");
        }
        assert_eq!(labels.len(), 5);

        repo.set_head_detached(tip).unwrap();
        let detached = GitHistorySnapshot::load_filtered(dir.path(), &options).unwrap();
        assert!(detached.branches.iter().all(|row| !row.current));
        assert_eq!(detached.commits.len(), 1);
        assert_eq!(detached.commits[0].oid, tip.to_string());
    }

    #[test]
    #[ignore = "opt-in read-only benchmark on a real repository"]
    fn benchmark_git_history_page_reuse() {
        use std::time::{Duration, Instant};
        let root = std::env::var_os("ALERA_HISTORY_BENCH_REPO")
            .map(PathBuf::from)
            .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf());
        let old_options = GitHistoryOptions {
            max_commits: 2048,
            ..Default::default()
        };
        let new_options = GitHistoryOptions {
            max_commits: 3072,
            ..old_options.clone()
        };
        let previous = GitHistorySnapshot::load_filtered(&root, &old_options).unwrap();
        assert_eq!(previous.commits.len(), old_options.max_commits);
        assert!(previous.truncated);
        let measure = |old: Option<&GitHistorySnapshot>| {
            let started = Instant::now();
            let (snapshot, reused) = GitHistorySnapshot::load_filtered_with_reuse(
                &root, &new_options, old, || false,
            ).unwrap();
            (snapshot, reused, started.elapsed())
        };
        let (warm, _, _) = measure(None);
        let (warm_cached, reused, _) = measure(Some(&previous));
        assert_eq!(warm.commits.len(), new_options.max_commits);
        assert_eq!(warm.commits, warm_cached.commits);
        assert_eq!(reused, old_options.max_commits);
        assert!(warm_cached.revision_order_reused, "benchmark repository must allow revision-order reuse");
        let mut full = Vec::<Duration>::new();
        let mut cached = Vec::<Duration>::new();
        for sample in 0..5 {
            let (a, b) = if sample % 2 == 0 {
                let a = measure(None);
                let b = measure(Some(&previous));
                (a, b)
            } else {
                let b = measure(Some(&previous));
                let a = measure(None);
                (a, b)
            };
            assert_eq!(a.0.commits, b.0.commits);
            assert_eq!(a.0.scanned_commits, b.0.scanned_commits);
            assert_eq!(a.1, 0);
            assert_eq!(b.1, previous.commits.len());
            assert!(b.0.revision_order_reused);
            full.push(a.2);
            cached.push(b.2);
        }
        full.sort();
        cached.sort();
        println!(
            "history_page_bench old={} new={} reused={} samples={} full_median_ms={:.3} cached_median_ms={:.3}",
            previous.commits.len(), warm.commits.len(), reused, full.len(),
            full[full.len()/2].as_secs_f64()*1000.,
            cached[cached.len()/2].as_secs_f64()*1000.,
        );
    }

    #[test]
    fn explicit_full_history_search_finds_old_subject_and_message_body_beyond_page_limit() {
        let dir = tempfile::tempdir().unwrap();
        let repo = Repository::init(dir.path()).unwrap();
        let sig = git2::Signature::now("Search Author", "search@example.invalid").unwrap();
        let mut parent: Option<Oid> = None;
        let mut expected = Vec::new();
        for n in 0..530 {
            fs::write(dir.path().join("history.txt"), format!("{n}\n")).unwrap();
            let mut index = repo.index().unwrap();
            index.add_path(Path::new("history.txt")).unwrap();
            let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
            let parents = parent
                .map(|oid| vec![repo.find_commit(oid).unwrap()])
                .unwrap_or_default();
            let message = match n {
                0 => "ancient-needle in first subject",
                1 => "second commit\n\nancient-needle hidden in body",
                _ => "ordinary revision",
            };
            let oid = repo
                .commit(
                    Some("HEAD"),
                    &sig,
                    &sig,
                    message,
                    &tree,
                    &parents.iter().collect::<Vec<_>>(),
                )
                .unwrap();
            if n < 2 {
                expected.push(oid.to_string());
            }
            parent = Some(oid);
        }
        let head_before = repo.head().unwrap().target();
        let default = GitHistorySnapshot::load(dir.path()).unwrap();
        assert_eq!(default.commits.len(), MAX_HISTORY);
        let found = GitHistorySnapshot::load_filtered(
            dir.path(),
            &GitHistoryOptions {
                search_query: Some("message:ancient-needle".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(found.commits.len(), 2);
        assert!(expected
            .iter()
            .all(|oid| found.commits.iter().any(|row| &row.oid == oid)));
        assert_eq!(found.scanned_commits, 530);
        assert!(!found.scan_limit_reached);
        assert!(!found.truncated);
        assert_eq!(repo.head().unwrap().target(), head_before);
        assert!(GitHistorySnapshot::load_filtered(
            dir.path(),
            &GitHistoryOptions {
                search_query: Some("branch:".into()),
                ..Default::default()
            },
        )
        .is_err());
    }

    #[test]
    fn current_branch_perspective_excludes_divergent_local_branch() {
        let dir = tempfile::tempdir().unwrap();
        let repo = Repository::init(dir.path()).unwrap();
        let sig = git2::Signature::now("Perspective", "perspective@example.invalid").unwrap();
        fs::write(dir.path().join("scope.txt"), "base\n").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(Path::new("scope.txt")).unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let base = repo
            .commit(Some("HEAD"), &sig, &sig, "base", &tree, &[])
            .unwrap();
        repo.branch("topic", &repo.find_commit(base).unwrap(), false)
            .unwrap();
        fs::write(dir.path().join("scope.txt"), "topic only\n").unwrap();
        index.add_path(Path::new("scope.txt")).unwrap();
        let topic_tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let topic = repo
            .commit(
                Some("refs/heads/topic"),
                &sig,
                &sig,
                "topic-only",
                &topic_tree,
                &[&repo.find_commit(base).unwrap()],
            )
            .unwrap();
        let current =
            GitHistorySnapshot::load_filtered(dir.path(), &GitHistoryOptions::default()).unwrap();
        assert!(current
            .commits
            .iter()
            .any(|row| row.oid == base.to_string()));
        assert!(!current
            .commits
            .iter()
            .any(|row| row.oid == topic.to_string()));
        assert!(current.branches.iter().any(|row| row.name == "topic"));
        let all = GitHistorySnapshot::load_filtered(
            dir.path(),
            &GitHistoryOptions {
                all_branches: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(all.commits.iter().any(|row| row.oid == topic.to_string()));
    }

    #[test]
    fn history_compare_and_commit_preview_are_read_only() {
        let dir = tempfile::tempdir().unwrap();
        let repo = Repository::init(dir.path()).unwrap();
        fs::write(dir.path().join("中文.txt"), "first\n").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(Path::new("中文.txt")).unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let sig = git2::Signature::now("Fixture", "fixture@example.invalid").unwrap();
        let first = repo
            .commit(Some("HEAD"), &sig, &sig, "first", &tree, &[])
            .unwrap();
        repo.branch("feature", &repo.find_commit(first).unwrap(), false)
            .unwrap();
        repo.tag_lightweight(
            "v1.0.0",
            repo.find_commit(first).unwrap().as_object(),
            false,
        )
        .unwrap();
        drop(tree);
        fs::write(dir.path().join("中文.txt"), "second\n").unwrap();
        index.add_path(Path::new("中文.txt")).unwrap();
        let next = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let second = repo
            .commit(
                Some("HEAD"),
                &sig,
                &sig,
                "second",
                &next,
                &[&repo.find_commit(first).unwrap()],
            )
            .unwrap();
        repo.reference(
            "refs/remotes/origin/feature",
            second,
            false,
            "disposable fixture remote branch",
        )
        .unwrap();
        drop(next);
        drop(index);
        let snapshot = GitHistorySnapshot::load(dir.path()).unwrap();
        assert_eq!(snapshot.commits.len(), 2);
        assert_eq!(snapshot.branches.len(), 3);
        assert!(snapshot.branches.iter().any(|branch| branch.remote));
        assert_eq!(snapshot.tags.len(), 1);
        assert_eq!(snapshot.tags[0].name, "v1.0.0");
        assert_eq!(snapshot.tags[0].oid, first.to_string());
        let tagged = GitHistorySnapshot::load_filtered(
            dir.path(),
            &GitHistoryOptions {
                selected_ref: Some("refs/tags/v1.0.0".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(tagged.commits.len(), 1);
        assert_eq!(tagged.commits[0].oid, first.to_string());
        assert!(GitHistorySnapshot::load_filtered(
            dir.path(),
            &GitHistoryOptions {
                selected_ref: Some("refs/tags/no-such-tag".into()),
                ..Default::default()
            },
        )
        .is_err());
        assert!(snapshot
            .commits
            .iter()
            .any(|row| row.oid == second.to_string() && row.parent_ids == vec![first.to_string()]));
        let all = GitHistorySnapshot::load_filtered(
            dir.path(),
            &GitHistoryOptions {
                all_branches: true,
                favorites: vec!["feature".into()],
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(all.branches.len(), 3);
        assert!(all
            .branches
            .iter()
            .any(|row| row.remote && row.name == "origin/feature"));
        assert!(all
            .branches
            .iter()
            .any(|row| row.favorite && row.name == "feature"));
        assert!(all.branches[0].current, "current ref must lead Git Graph");
        assert_eq!(
            all.branches[1].name, "feature",
            "starred branch follows HEAD before other refs"
        );
        let focused = GitHistorySnapshot::load_filtered(
            dir.path(),
            &GitHistoryOptions {
                favorites_only: true,
                selected_ref: Some("feature".into()),
                favorites: vec!["feature".into()],
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(focused.branches.len(), 3, "favorite perspective must not hide the branch picker inventory");
        assert_eq!(focused.branches.iter().filter(|row| row.favorite).count(), 1);
        assert_eq!(
            focused.commits.len(),
            1,
            "filter must not include unfavorited HEAD"
        );
        assert_eq!(focused.commits[0].oid, first.to_string());
        let remote = GitHistorySnapshot::load_filtered(
            dir.path(),
            &GitHistoryOptions {
                all_branches: true,
                selected_ref: Some("refs/remotes/origin/feature".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(remote.commits[0].oid, second.to_string());
        // History Tab's exact remote-branch perspective is a single ref,
        // independent of the all-branches graph switch. Raw ambiguous names
        // must still be rejected (see below).
        let focused_remote = GitHistorySnapshot::load_filtered(
            dir.path(),
            &GitHistoryOptions {
                selected_ref: Some("refs/remotes/origin/feature".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(focused_remote.commits[0].oid, second.to_string());
        assert!(focused_remote
            .branches
            .iter()
            .any(|row| row.remote && row.name == "origin/feature"));
        let favorite_remote = GitHistorySnapshot::load_filtered(
            dir.path(),
            &GitHistoryOptions {
                favorites_only: true,
                favorites: vec!["refs/remotes/origin/feature".into()],
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(favorite_remote.branches.len(), 3);
        assert!(favorite_remote.branches.iter().any(|row| row.remote && row.favorite));
        assert!(
            GitHistorySnapshot::load_filtered(
                dir.path(),
                &GitHistoryOptions {
                    selected_ref: Some("origin/feature".into()),
                    ..Default::default()
                },
            )
            .is_err(),
            "remote shorthand must not bypass exact refs/remotes/ validation"
        );
        assert!(
            GitHistorySnapshot::load_filtered(
                dir.path(),
                &GitHistoryOptions {
                    selected_ref: Some("feature~1".into()),
                    ..Default::default()
                },
            )
            .is_err(),
            "MCP cannot smuggle a revspec into branch selection"
        );
        assert!(preview_commit(dir.path(), &second.to_string())
            .unwrap()
            .contains("+second"));
        assert!(compare_local_branch(dir.path(), "feature")
            .unwrap()
            .contains("0 ahead / 1 behind"));
        let ref_comparison = compare_git_refs(dir.path(), "feature", "HEAD", None).unwrap();
        assert!(ref_comparison.contains("Compare feature..HEAD"));
        assert!(ref_comparison.contains("+second"));
        assert!(compare_git_refs(dir.path(), "../unsafe", "HEAD", None).is_err());
        assert!(compare_git_refs(dir.path(), "feature", "missing", None).is_err());
        assert!(compare_git_refs(dir.path(), "feature", "HEAD", Some("../outside")).is_err());
        assert!(preview_commit(dir.path(), "../invalid").is_err());
        assert!(compare_local_branch(dir.path(), "unknown").is_err());
        assert_eq!(repo.head().unwrap().peel_to_commit().unwrap().id(), second);
        assert_eq!(
            fs::read_to_string(dir.path().join("中文.txt")).unwrap(),
            "second\n"
        );
    }

    #[test]
    fn file_scoped_git_graph_only_lists_matching_commits_and_refuses_path_escape() {
        let dir = tempfile::tempdir().unwrap();
        let repo = Repository::init(dir.path()).unwrap();
        fs::create_dir_all(dir.path().join("src")).unwrap();
        fs::create_dir_all(dir.path().join("docs")).unwrap();
        let signature = git2::Signature::now("Native Scope Test", "scope@example.invalid").unwrap();
        for (path, text, message) in [
            ("src/entry.rs", "first\n", "initial source"),
            ("docs/notes.md", "doc\n", "documentation change"),
            ("src/entry.rs", "second\n", "source change"),
        ] {
            fs::write(dir.path().join(path), text).unwrap();
            let mut index = repo.index().unwrap();
            index.add_path(Path::new(path)).unwrap();
            let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
            let parents = repo.head().ok().and_then(|head| head.peel_to_commit().ok());
            if let Some(parent) = parents.as_ref() {
                repo.commit(
                    Some("HEAD"),
                    &signature,
                    &signature,
                    message,
                    &tree,
                    &[parent],
                )
                .unwrap();
            } else {
                repo.commit(Some("HEAD"), &signature, &signature, message, &tree, &[])
                    .unwrap();
            }
        }
        let before_head = repo.head().unwrap().target();
        let source = GitHistorySnapshot::load_filtered(
            dir.path(),
            &GitHistoryOptions {
                file_path: Some("src/entry.rs".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(source.commits.len(), 2);
        assert!(source
            .commits
            .iter()
            .all(|commit| commit.subject.contains("source")));
        let subtree = GitHistorySnapshot::load_filtered(
            dir.path(),
            &GitHistoryOptions {
                git_diff_root: Some("src".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(subtree.commits.len(), 2);
        let selected = GitHistorySnapshot::load_filtered(
            dir.path(),
            &GitHistoryOptions {
                git_diff_root: Some("src".into()),
                file_path: Some("src/entry.rs".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(selected.commits.len(), 2);
        for options in [
            GitHistoryOptions {
                git_diff_root: Some("../outside".into()),
                ..Default::default()
            },
            GitHistoryOptions {
                file_path: Some("../outside.txt".into()),
                ..Default::default()
            },
            GitHistoryOptions {
                file_path: Some("docs/not-found.md".into()),
                ..Default::default()
            },
            GitHistoryOptions {
                git_diff_root: Some("src".into()),
                file_path: Some("docs/notes.md".into()),
                ..Default::default()
            },
        ] {
            assert!(GitHistorySnapshot::load_filtered(dir.path(), &options).is_err());
        }
        assert_eq!(repo.head().unwrap().target(), before_head);
        assert_eq!(
            fs::read_to_string(dir.path().join("src/entry.rs")).unwrap(),
            "second\n"
        );
    }

    /// A file's Git identity can outlive both its pathname and the on-disk
    /// file. No real user repository is touched by this test.
    #[test]
    fn file_history_follows_first_parent_renames_and_deleted_paths() {
        fn commit_file(repo: &Repository, add: &[&str], remove: &[&str], message: &str) -> Oid {
            let mut index = repo.index().unwrap();
            for path in remove {
                index.remove_path(Path::new(path)).unwrap();
            }
            for path in add {
                index.add_path(Path::new(path)).unwrap();
            }
            let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
            let sig = git2::Signature::now("Native Rename Test", "rename@example.invalid").unwrap();
            let parent = repo.head().ok().and_then(|head| head.peel_to_commit().ok());
            if let Some(parent) = parent.as_ref() {
                repo.commit(Some("HEAD"), &sig, &sig, message, &tree, &[parent])
                    .unwrap()
            } else {
                repo.commit(Some("HEAD"), &sig, &sig, message, &tree, &[])
                    .unwrap()
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let repo = Repository::init(dir.path()).unwrap();
        fs::create_dir_all(dir.path().join("src")).unwrap();
        fs::create_dir_all(dir.path().join("docs")).unwrap();
        fs::write(dir.path().join("src/old.txt"), "hello\n").unwrap();
        commit_file(&repo, &["src/old.txt"], &[], "created old path");
        fs::write(dir.path().join("src/old.txt"), "hello\nworld\n").unwrap();
        commit_file(&repo, &["src/old.txt"], &[], "modified old path");
        fs::rename(
            dir.path().join("src/old.txt"),
            dir.path().join("src/new.txt"),
        )
        .unwrap();
        commit_file(
            &repo,
            &["src/new.txt"],
            &["src/old.txt"],
            "renamed old to new",
        );
        fs::write(dir.path().join("docs/readme.md"), "unrelated\n").unwrap();
        commit_file(&repo, &["docs/readme.md"], &[], "unrelated documentation");
        fs::write(dir.path().join("src/new.txt"), "hello\nworld\nthird\n").unwrap();
        commit_file(&repo, &["src/new.txt"], &[], "modified new path");

        let renamed = GitHistorySnapshot::load_filtered(
            dir.path(),
            &GitHistoryOptions {
                file_path: Some("src/new.txt".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(
            renamed
                .commits
                .iter()
                .map(|row| row.subject.as_str())
                .collect::<Vec<_>>(),
            vec![
                "modified new path",
                "renamed old to new",
                "modified old path",
                "created old path",
            ]
        );

        fs::remove_file(dir.path().join("src/new.txt")).unwrap();
        commit_file(&repo, &[], &["src/new.txt"], "deleted renamed file");
        fs::write(dir.path().join("docs/readme.md"), "unrelated newer\n").unwrap();
        commit_file(&repo, &["docs/readme.md"], &[], "newest documentation");

        let deleted = GitHistorySnapshot::load_filtered(
            dir.path(),
            &GitHistoryOptions {
                file_path: Some("src/new.txt".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(
            deleted
                .commits
                .iter()
                .map(|row| row.subject.as_str())
                .collect::<Vec<_>>(),
            vec![
                "deleted renamed file",
                "modified new path",
                "renamed old to new",
                "modified old path",
                "created old path",
            ]
        );
        let old = GitHistorySnapshot::load_filtered(
            dir.path(),
            &GitHistoryOptions {
                file_path: Some("src/old.txt".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(old
            .commits
            .iter()
            .any(|row| row.subject == "modified old path"));
        assert!(!old
            .commits
            .iter()
            .any(|row| row.subject == "modified new path"));
        assert!(
            GitHistorySnapshot::load_filtered(
                dir.path(),
                &GitHistoryOptions {
                    file_path: Some("src/never-existed.txt".into()),
                    ..Default::default()
                },
            )
            .is_err(),
            "An unknown deleted path must fail rather than display empty success"
        );
        assert!(
            GitHistorySnapshot::load_filtered(
                dir.path(),
                &GitHistoryOptions {
                    git_diff_root: Some("docs".into()),
                    file_path: Some("src/old.txt".into()),
                    ..Default::default()
                },
            )
            .is_err(),
            "Historical file paths cannot escape the requested Git root"
        );
        assert_eq!(
            repo.head()
                .unwrap()
                .peel_to_commit()
                .unwrap()
                .summary()
                .unwrap(),
            Some("newest documentation")
        );
    }
}
