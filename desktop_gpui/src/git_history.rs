//! Bounded read-only history, commit preview and local branch comparison.
//! All repository I/O belongs on a background worker, never in GPUI render.
use crate::git_graph_search::GitGraphSearch;
use git2::{BranchType, Delta, DiffFindOptions, Oid, Repository, Sort};

#[path = "git_history_compare.rs"]
mod git_history_compare;
pub use git_history_compare::{compare_git_refs, compare_local_branch, preview_commit};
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

#[derive(Debug, Clone, PartialEq, Eq)]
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

#[derive(Debug, Clone, PartialEq, Eq)]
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
    /// Tip of the branch or tag this graph was narrowed to, unless it is the
    /// checked-out branch or its upstream.
    pub selected_tip: Option<String>,
    pub(crate) revision_order: Option<Arc<HistoryRevisionOrder>>,
    /// True when the background page expansion reused an exact validated walk order.
    pub revision_order_reused: bool,
}

impl GitHistorySnapshot {
    pub fn same_display_content(&self, other: &Self) -> bool {
        self.current == other.current
            && self.repository_relative_root == other.repository_relative_root
            && self.branches == other.branches
            && self.tags == other.tags
            && self.remotes == other.remotes
            && self.commits == other.commits
            && self.truncated == other.truncated
            && self.scanned_commits == other.scanned_commits
            && self.scan_limit_reached == other.scan_limit_reached
            && self.merged_branch_refs == other.merged_branch_refs
            && self.merged_target_oid == other.merged_target_oid
            && self.tracking == other.tracking
            && self.selected_tip == other.selected_tip
    }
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
    /// Repository Source Control works on. A graph of the same repository also
    /// shows its working tree and tracking rows.
    pub selected_repository: Option<String>,
    /// Explicit background search across reachable history; ordinary typing
    /// in the Graph box continues to filter only loaded rows.
    pub search_query: Option<String>,
}

const REMOTE_REFS: &str = "refs/remotes/";

/// Every form a branch may be starred under. The other apps and the Agents
/// keep a remote branch as `origin/topic`, which here means a local branch
/// when there is one of that name. `key` is a local name or a full remote ref.
fn is_favorite_form(name: &str, key: &str, is_local: &impl Fn(&str) -> bool) -> bool {
    name == key || (key.strip_prefix(REMOTE_REFS) == Some(name) && !is_local(name))
}

pub fn is_favorite_branch(favorites: &[String], key: &str, is_local: impl Fn(&str) -> bool) -> bool {
    favorites.iter().any(|name| is_favorite_form(name, key, &is_local))
}

/// Removes every form of a starred branch, or adds it in the form all apps show.
pub fn toggled_favorite_branches(favorites: &[String], key: &str, is_local: impl Fn(&str) -> bool) -> Vec<String> {
    let mut next = favorites.to_vec();
    next.retain(|name| !is_favorite_form(name, key, &is_local));
    if next.len() == favorites.len() {
        let short = key.strip_prefix(REMOTE_REFS).filter(|name| !is_local(name));
        next.push(short.unwrap_or(key).to_owned());
    }
    next
}

pub fn has_local_branch(rows: &[GitBranchRow], name: &str) -> bool {
    rows.iter().any(|row| !row.remote && row.name == name)
}

pub fn mark_favorite_branches(rows: &mut [GitBranchRow], favorites: &[String]) {
    let marks = rows.iter().map(|row| {
        let key = if row.remote { format!("{REMOTE_REFS}{}", row.name) } else { row.name.clone() };
        is_favorite_branch(favorites, &key, |name| has_local_branch(rows, name))
    }).collect::<Vec<_>>();
    for (row, favorite) in rows.iter_mut().zip(marks) { row.favorite = favorite; }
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
        self.git_diff_root == self.selected_repository && self.file_path.is_none() && self.search_query.is_none()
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
            // A workspace in a subfolder belongs to the checkout around it.
            if root.starts_with(&workdir){return Some(None);}
            let relative=workdir.strip_prefix(root).ok()?;
            Some(Some(relative.to_str()?.replace('\\',"/")))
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
            let favorite = is_favorite_branch(favorites, &favorite_key, |name| {
                repo.find_branch(name, BranchType::Local).is_ok()
            });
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
            options.max_commits.min(MAX_HISTORY_PAGE)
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
        let selected_tip = options.selected_ref.as_deref().and_then(|selected| {
            if let Some(name) = selected.strip_prefix("refs/tags/") {
                return tags.iter().find(|tag| tag.name == name).map(|tag| tag.oid.clone());
            }
            branches.iter().find(|branch| {
                let full = format!("refs/{}/{}", if branch.remote { "remotes" } else { "heads" }, branch.name);
                full == selected || branch.name == selected
            }).filter(|branch| !branch.current).map(|branch| branch.oid.clone())
        });
        Ok((Self {
            selected_tip,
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

#[cfg(test)]
#[path = "git_history_tests.rs"]
mod tests;
