//! Read-only, bounded Git inspection. No Git index/refs/worktree writes.
//! Background-only caller: Git status and patch calculation may touch many files.

use crate::plain_relative_path::is_plain_relative_path;
use std::fs;
use std::path::{Path, PathBuf};

#[path = "git_inspect_selection.rs"]
mod git_inspect_selection;
pub use git_inspect_selection::{GitChangeArea, GitChangeRow};

/// Bounds one sidebar layout, not what a repository may contain.
pub const MAX_CHANGES: usize = 2_000;
const MAX_PATCH_BYTES: usize = 32 * 1024;
/// All Changes is one virtual list; these only keep a huge batch responsive.
pub const MAX_ALL_CHANGES_BYTES: usize = 1024 * 1024;
const MAX_ALL_CHANGES_FILES: usize = 500;
pub const ALL_CHANGES_PREVIEW_PATH: &str = "__alera_read_only_all_changes__";
const MAX_PAGED_DIFF_LINES: usize = 100_000;

/// One bounded, read-only slice of a file's current Git patch. Cursors count
/// Git patch records rather than byte offsets, so multi-byte text is never
/// split across normal page boundaries. Every page is fetched independently.
#[derive(Debug, Clone)]
pub struct GitPatchPage {
    pub text: String,
    pub start_line: usize,
    pub next_line: Option<usize>,
    pub clipped_long_line: bool,
}

/// Coalesce repeated manual/file-system refresh requests without ignoring
/// clicks while a snapshot is in flight. A completion starts at most one
/// extra snapshot; no concurrent Git status readers are spawned by this gate.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GitRefreshGate {
    active: bool,
    queued: bool,
}

impl GitRefreshGate {
    /// Returns true only if a new background snapshot should start now.
    pub fn request(&mut self) -> bool {
        if self.active {
            self.queued = true;
            false
        } else {
            self.active = true;
            true
        }
    }

    /// Returns true if a follow-up snapshot should start immediately.
    /// When true, `active` stays set until that snapshot also completes.
    pub fn complete(&mut self) -> bool {
        if self.queued {
            self.queued = false;
            true
        } else {
            self.active = false;
            false
        }
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn active(&self) -> bool {
        self.active
    }
}

#[derive(Debug, Clone)]
pub struct GitChange {
    pub relative: PathBuf,
    pub label: &'static str,
    pub status: git2::Status,
    /// Old path of a staged and of an unstaged rename.
    pub staged_from: Option<PathBuf>,
    pub changed_from: Option<PathBuf>,
    pub staged_submodule: Option<crate::git_submodules::GitSubmoduleState>,
    pub changed_submodule: Option<crate::git_submodules::GitSubmoduleState>,
}

impl GitChange {
    pub fn new(relative: PathBuf, status: git2::Status) -> Self {
        Self {
            relative, label: classify(status), status,
            staged_from: None, changed_from: None, staged_submodule: None, changed_submodule: None,
        }
    }
}

/// Status bits of the working tree side.
fn worktree_status() -> git2::Status {
    use git2::Status;
    Status::WT_NEW | Status::WT_MODIFIED | Status::WT_DELETED | Status::WT_RENAMED | Status::WT_TYPECHANGE
}

/// Old path when `delta` is a rename.
fn renamed_from(delta: Option<&git2::DiffDelta<'_>>) -> Option<PathBuf> {
    delta.filter(|delta| delta.status() == git2::Delta::Renamed)
        .and_then(|delta| delta.old_file().path().map(Path::to_path_buf))
}

fn status_options() -> git2::StatusOptions {
    let mut options = git2::StatusOptions::new();
    options.include_untracked(true).recurse_untracked_dirs(true).include_ignored(false)
        .renames_head_to_index(true).renames_index_to_workdir(true);
    options
}

/// Old path of a file that this area lists as renamed. A lookup of one path
/// reports such a file as new, so only then the whole status is read again.
fn rename_source(repo: &git2::Repository, relative: &Path, status: git2::Status, area: GitChangeArea) -> Option<PathBuf> {
    let candidate = match area {
        GitChangeArea::Staged => status.contains(git2::Status::INDEX_NEW),
        GitChangeArea::Changes => status.contains(git2::Status::WT_NEW),
        _ => false,
    };
    if !candidate { return None; }
    let statuses = repo.statuses(Some(&mut status_options())).ok()?;
    let found = statuses.iter().find_map(|entry| {
        let delta = if area == GitChangeArea::Staged { entry.head_to_index() } else { entry.index_to_workdir() }?;
        (delta.new_file().path() == Some(relative)).then(|| renamed_from(Some(&delta))).flatten()
    });
    found
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitUpstreamState {
    pub name: String,
    pub ahead: usize,
    pub behind: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitPrimaryAction {
    Commit,
    PublishBranch,
    StageAll,
    Fetch,
    Pull,
    Push,
    Sync,
}

/// Classic precedence, using only the already captured local index/upstream snapshot.
/// Match Classic's Sync label; the Git writer still refuses non-fast-forward divergence.
pub fn classic_primary_action(
    snapshot: Option<&GitSnapshot>,
    message: &str,
    busy: bool,
) -> Option<GitPrimaryAction> {
    let snapshot = snapshot.filter(|_| !busy)?;
    let changes = snapshot.visible_rows("");
    let conflicts = changes.iter().any(|row| row.area == GitChangeArea::Conflicts);
    let staged = changes.iter().any(|row| row.area == GitChangeArea::Staged);
    let stageable = changes.iter().any(|row| row.can_stage());
    if !conflicts && (staged || snapshot.merge_in_progress) && !message.trim().is_empty() {
        return Some(GitPrimaryAction::Commit);
    }
    if conflicts {
        return Some(GitPrimaryAction::Fetch);
    }
    if let Some(upstream) = &snapshot.upstream {
        if upstream.ahead > 0 && upstream.behind > 0 {
            return Some(GitPrimaryAction::Sync);
        }
        if upstream.behind > 0 {
            return Some(GitPrimaryAction::Pull);
        }
        if upstream.ahead > 0 {
            return Some(GitPrimaryAction::Push);
        }
    }
    // A configured upstream whose tracking ref is unavailable requires Fetch.
    if snapshot.upstream.is_none() && snapshot.upstream_configured {
        return Some(GitPrimaryAction::Fetch);
    }
    // Classic offers Publish Branch when HEAD has no configured upstream.
    // Detached/unborn HEAD cannot publish, and the writer revalidates this.
    if snapshot.upstream.is_none()
        && !snapshot.branch.is_empty()
        && snapshot.branch != "HEAD"
        && !snapshot.branch.starts_with('(')
    {
        return Some(GitPrimaryAction::PublishBranch);
    }
    if stageable && !snapshot.truncated {
        return Some(GitPrimaryAction::StageAll);
    }
    Some(GitPrimaryAction::Fetch)
}

#[derive(Debug, Clone)]
pub struct GitSnapshot {
    pub branch: String,
    pub upstream: Option<GitUpstreamState>,
    /// Includes stale/unfetched tracking config, so Publish never guesses.
    pub upstream_configured: bool,
    pub has_stashes: bool,
    pub has_head_commit: bool,
    pub merge_in_progress: bool,
    pub merge_message: Option<String>,
    pub changed_files: Vec<GitChange>,
    pub truncated: bool,
    pub repository_root: PathBuf,
}

/// Identity of the Git read, independent of the current UI workspace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitStatusIdentity {
    root: PathBuf,
    branch: String,
    head_oid: Option<git2::Oid>,
}

impl GitStatusIdentity {
    fn read(repo: &git2::Repository) -> Result<Self, String> {
        let workdir = repo.workdir().ok_or("A bare repository has no editable working tree")?;
        let root = dunce::canonicalize(workdir).map_err(|e| e.to_string())?;
        let head = repo.head().ok();
        let branch = head.as_ref()
            .and_then(|head| head.shorthand().ok().map(str::to_string))
            .unwrap_or_else(|| "(detached or unborn HEAD)".to_string());
        let head_oid = head.and_then(|head| head.target());
        Ok(Self { root, branch, head_oid })
    }
}

pub struct GitStatusRead {
    pub snapshot: GitSnapshot,
    pub identity: GitStatusIdentity,
}

pub struct GitMetadataRead {
    identity: GitStatusIdentity,
    upstream: Option<GitUpstreamState>,
    upstream_configured: bool,
    has_stashes: bool,
    local_branches: Vec<String>,
}

impl GitMetadataRead {
    pub fn load(workspace: &Path) -> Result<Self, String> {
        let mut repo = git2::Repository::discover(workspace).map_err(|e| e.to_string())?;
        let mut metadata = Self::load_repository(&mut repo)?;
        metadata.local_branches = branch_names(&repo).unwrap_or_default();
        if GitStatusIdentity::read(&repo)? != metadata.identity {
            return Err("Git HEAD changed while reading metadata".into());
        }
        Ok(metadata)
    }

    /// Only metadata changes; the already published changed rows stay intact.
    pub fn apply_to(self, identity: &GitStatusIdentity, snapshot: &mut GitSnapshot) -> Result<Vec<String>, String> {
        if self.identity != *identity || snapshot.repository_root != identity.root
            || snapshot.branch != identity.branch {
            return Err("Git repository or HEAD changed; refresh metadata".into());
        }
        snapshot.upstream = self.upstream;
        snapshot.upstream_configured = self.upstream_configured;
        snapshot.has_stashes = self.has_stashes;
        Ok(self.local_branches)
    }

    fn load_repository(repo: &mut git2::Repository) -> Result<Self, String> {
        let identity = GitStatusIdentity::read(repo)?;
        let mut has_stashes = false;
        repo.stash_foreach(|_, _, _| {
            has_stashes = true;
            false
        }).map_err(|e| e.to_string())?;
        let head = repo.head().ok();
        // No network access or implicit Git writes: compare exact fetched refs.
        // If a configured upstream cannot be resolved locally, fail closed to Fetch.
        let upstream = head
            .as_ref()
            .filter(|head| head.is_branch())
            .and_then(|head| head.shorthand().ok())
            .and_then(|name| repo.find_branch(name, git2::BranchType::Local).ok())
            .and_then(|local| local.upstream().ok())
            .and_then(|tracking| {
                let name = tracking.name().ok().flatten()?.to_owned();
                let local_oid = head.as_ref()?.target()?;
                let upstream_oid = tracking.get().peel_to_commit().ok()?.id();
                let (ahead, behind) = repo.graph_ahead_behind(local_oid, upstream_oid).ok()?;
                Some(GitUpstreamState { name, ahead, behind })
            });
        let upstream_configured = upstream.is_some() || head
            .as_ref()
            .filter(|head| head.is_branch())
            .and_then(|head| head.shorthand().ok())
            .and_then(|name| repo.config().ok().map(|config| {
                config.get_string(&format!("branch.{name}.remote")).is_ok()
                    || config.get_string(&format!("branch.{name}.merge")).is_ok()
            }))
            .unwrap_or(false);
        if GitStatusIdentity::read(repo)? != identity {
            return Err("Git HEAD changed while reading metadata".into());
        }
        Ok(Self { identity, upstream, upstream_configured, has_stashes, local_branches: Vec::new() })
    }
}

#[derive(Clone, Debug)]
pub struct GitMetadataRequest {
    pub revision: u64,
    pub identity: GitStatusIdentity,
}

/// One active metadata read and at most one latest pending request.
#[derive(Default, Debug)]
pub struct GitMetadataQueue {
    revision: u64,
    active: Option<u64>,
    pending: Option<GitMetadataRequest>,
    ready: bool,
}

impl GitMetadataQueue {
    pub fn invalidate(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        self.pending = None;
        self.ready = false;
    }

    pub fn enqueue(&mut self, identity: GitStatusIdentity) {
        self.pending = Some(GitMetadataRequest { revision: self.revision, identity });
    }

    pub fn next(&mut self) -> Option<GitMetadataRequest> {
        if self.active.is_some() { return None; }
        let request = self.pending.take()?;
        self.active = Some(request.revision);
        Some(request)
    }

    pub fn is_current(&self, request: &GitMetadataRequest) -> bool {
        self.active == Some(request.revision) && self.revision == request.revision
    }

    pub fn complete(&mut self, request: &GitMetadataRequest, accepted: bool) {
        if self.active != Some(request.revision) { return; }
        if self.is_current(request) { self.ready = accepted; }
        self.active = None;
    }

    pub fn ready(&self) -> bool { self.ready }

    pub fn reset(&mut self) {
        self.invalidate();
        self.active = None;
    }
}

/// Do not infer remote operations from a provisional status-only snapshot.
pub fn status_first_primary_action(
    snapshot: Option<&GitSnapshot>, message: &str, busy: bool, metadata_ready: bool,
) -> Option<GitPrimaryAction> {
    if metadata_ready { return classic_primary_action(snapshot, message, busy); }
    let snapshot = snapshot.filter(|_| !busy)?;
    let rows = snapshot.visible_rows("");
    if rows.iter().any(|row| row.area == GitChangeArea::Conflicts) { return None; }
    if !message.trim().is_empty()
        && (rows.iter().any(|row| row.area == GitChangeArea::Staged) || snapshot.merge_in_progress)
    {
        return Some(GitPrimaryAction::Commit);
    }
    if !snapshot.truncated && rows.iter().any(|row| row.can_stage()) {
        return Some(GitPrimaryAction::StageAll);
    }
    None
}

/// Classic's explicitly selected Source Control root is a Git worktree,
/// not merely a directory filter on its enclosing repository. Keep the
/// workspace identity and the repository-relative path space separate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScopedLocalBranch {
    pub name: String,
    pub oid: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitSourceControlScope {
    workspace: PathBuf,
    relative_root: Option<PathBuf>,
    repository_root: PathBuf,
}

impl GitSourceControlScope {
    pub fn new(workspace: &Path, relative_root: Option<&Path>) -> Result<Self, String> {
        let workspace = dunce::canonicalize(workspace).map_err(|error| error.to_string())?;
        if !workspace.is_dir() {
            return Err("Source Control workspace is unavailable".into());
        }
        if relative_root.is_some_and(|path| !is_plain_relative_path(path)) {
            return Err("Invalid relative Source Control root".into());
        }
        let repository_root = relative_root.map_or_else(|| workspace.clone(), |path| workspace.join(path));
        let scope = Self {
            workspace,
            relative_root: relative_root.map(Path::to_path_buf),
            repository_root,
        };
        scope.open_repository()?;
        Ok(scope)
    }

    pub fn repository_root(&self) -> &Path {
        &self.repository_root
    }

    /// Reopen on each operation. A missing nested .git must never cause a
    /// read or write to fall back to the enclosing repository.
    pub(crate) fn open_repository(&self) -> Result<git2::Repository, String> {
        if dunce::canonicalize(&self.workspace).ok().as_ref() != Some(&self.workspace) {
            return Err("Source Control workspace identity changed".into());
        }
        let mut current = self.workspace.clone();
        if let Some(relative) = &self.relative_root {
            for component in relative.components() {
                current.push(component.as_os_str());
                let metadata = fs::symlink_metadata(&current).map_err(|error| error.to_string())?;
                if !metadata.is_dir() || metadata.file_type().is_symlink()
                    || dunce::canonicalize(&current).ok().as_ref() != Some(&current)
                {
                    return Err("Source Control root is not an exact workspace directory".into());
                }
            }
        }
        let repo = git2::Repository::discover(&self.repository_root).map_err(|error| error.to_string())?;
        let actual = repo.workdir().ok_or("Source Control root has no Git worktree")?;
        let actual = dunce::canonicalize(actual).map_err(|error| error.to_string())?;
        if actual != self.repository_root {
            return Err("Selected folder is not an exact Git worktree root".into());
        }
        Ok(repo)
    }

    /// Lexical conversion also supports deleted Git files. Filesystem
    /// operations still require their existing exact-target validation.
    pub fn to_workspace_relative(&self, source: &Path) -> Option<PathBuf> {
        if !source.as_os_str().is_empty() && !is_plain_relative_path(source) {
            return None;
        }
        Some(self.relative_root.as_deref().unwrap_or_else(|| Path::new("")).join(source))
    }

    pub fn to_source_relative(&self, workspace_path: &Path) -> Option<PathBuf> {
        if !workspace_path.as_os_str().is_empty() && !is_plain_relative_path(workspace_path) {
            return None;
        }
        match &self.relative_root {
            Some(root) => workspace_path.strip_prefix(root).ok().map(Path::to_path_buf),
            None => Some(workspace_path.to_path_buf()),
        }
    }

    pub fn local_branch_names(&self) -> Result<Vec<String>, String> {
        branch_names(&self.open_repository()?)
    }

    /// Capture exact local branch identities for the scoped checkout picker.
    pub fn local_branch_targets(&self) -> Result<Vec<ScopedLocalBranch>, String> {
        let repo = self.open_repository()?;
        let mut branches = Vec::new();
        for entry in repo.branches(Some(git2::BranchType::Local)).map_err(|e| e.to_string())? {
            let (branch, _) = entry.map_err(|e| e.to_string())?;
            if let (Some(name), Some(oid)) = (branch.name().map_err(|e| e.to_string())?, branch.get().target()) {
                branches.push(ScopedLocalBranch { name: name.to_owned(), oid: oid.to_string() });
            }
        }
        branches.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(branches)
    }
}

/// Read local ref names independently of the paged commit graph.
pub fn local_branch_names(workspace: &Path) -> Result<Vec<String>, String> {
    let repo = git2::Repository::discover(workspace).map_err(|e| e.to_string())?;
    branch_names(&repo)
}

fn branch_names(repo: &git2::Repository) -> Result<Vec<String>, String> {
    if repo.is_bare() {
        return Err("A bare repository has no editable working tree".into());
    }
    let mut names = Vec::new();
    for entry in repo.branches(Some(git2::BranchType::Local)).map_err(|e| e.to_string())? {
        let (branch, _) = entry.map_err(|e| e.to_string())?;
        if let Some(name) = branch.name().map_err(|e| e.to_string())? {
            names.push(name.to_owned());
        }
    }
    names.sort();
    names.dedup();
    Ok(names)
}

impl GitSnapshot {
    pub fn load(workspace: &Path) -> Result<Self, String> {
        let mut repo = git2::Repository::discover(workspace).map_err(|e| e.to_string())?;
        Self::load_repository(&mut repo)
    }

    pub fn load_scoped(scope: &GitSourceControlScope) -> Result<Self, String> {
        Self::load_repository(&mut scope.open_repository()?)
    }

    fn load_repository(repo: &mut git2::Repository) -> Result<Self, String> {
        let GitStatusRead { mut snapshot, identity } = Self::load_status_repository(repo)?;
        GitMetadataRead::load_repository(repo)?.apply_to(&identity, &mut snapshot)?;
        Ok(snapshot)
    }

    /// The first publication needs no stash enumeration, upstream graph
    /// traversal or branch inventory. Unknown upstream is not "no upstream".
    pub fn load_status(workspace: &Path) -> Result<GitStatusRead, String> {
        let repo = git2::Repository::discover(workspace).map_err(|e| e.to_string())?;
        Self::load_status_repository(&repo)
    }

    fn load_status_repository(repo: &git2::Repository) -> Result<GitStatusRead, String> {
        let identity = GitStatusIdentity::read(repo)?;
        let statuses = repo.statuses(Some(&mut status_options())).map_err(|e| e.to_string())?;
        let submodules = crate::git_submodules::submodule_paths(repo);
        let mut changed_files: Vec<GitChange> = Vec::new();
        let mut truncated = false;
        for item in statuses.iter() {
            let Ok(path) = item.path() else { continue };
            let (staged, changed) = (item.head_to_index(), item.index_to_workdir());
            let status = item.status();
            let new_path = |delta: &git2::DiffDelta<'_>| delta.new_file().path().map(Path::to_path_buf);
            let staged_path = staged.as_ref().and_then(new_path);
            let changed_path = changed.as_ref().and_then(new_path);
            let mut parts = match (staged_path, changed_path) {
                // Staged and then renamed again: each area names its own file.
                (Some(staged), Some(changed)) if staged != changed => vec![
                    GitChange::new(staged, status - worktree_status()),
                    GitChange::new(changed, status & worktree_status()),
                ],
                (staged, changed) => vec![GitChange::new(changed.or(staged).unwrap_or_else(|| path.into()), status)],
            };
            if parts.iter().any(|part| !is_plain_relative_path(&part.relative)) {
                continue;
            }
            parts[0].staged_from = renamed_from(staged.as_ref());
            if let Some(part) = parts.last_mut() { part.changed_from = renamed_from(changed.as_ref()); }
            for part in &mut parts {
                if submodules.contains(&part.relative) {
                    let state = |area| crate::git_submodules::submodule_state(repo, &part.relative, area);
                    (part.staged_submodule, part.changed_submodule) = (state(GitChangeArea::Staged), state(GitChangeArea::Changes));
                }
            }
            changed_files.extend(parts);
            if changed_files.len() >= MAX_CHANGES {
                truncated = true;
                break;
            }
        }
        changed_files.sort_by(|a, b| a.relative.cmp(&b.relative));
        if GitStatusIdentity::read(repo)? != identity {
            return Err("Git HEAD changed while reading status".into());
        }
        Ok(GitStatusRead {
            snapshot: Self {
                branch: identity.branch.clone(),
                upstream: None,
                upstream_configured: true,
                has_stashes: false,
                has_head_commit: identity.head_oid.is_some(),
                merge_in_progress: repo.state() == git2::RepositoryState::Merge,
                merge_message: crate::git_merge_resolution::read_cleaned_merge_message(repo),
                changed_files,
                truncated,
                repository_root: identity.root.clone(),
            },
            identity,
        })
    }

    /// A file staged and edited again appears in both areas, like Classic.
    pub fn visible_rows(&self, filter: &str) -> Vec<GitChangeRow> {
        use git2::Status;
        let filter = filter.trim().to_lowercase();
        let mut rows = Vec::new();
        for change in &self.changed_files {
            let named = |path: &Path| path.to_string_lossy().to_lowercase().contains(&filter);
            if !filter.is_empty() && !named(&change.relative)
                && ![&change.staged_from, &change.changed_from].into_iter().flatten().any(|path| named(path))
            {
                continue;
            }
            let status = change.status;
            let mut push = |area, label| {
                let (previous, submodule) = if area == GitChangeArea::Staged {
                    (change.staged_from.clone(), change.staged_submodule)
                } else {
                    (change.changed_from.clone(), change.changed_submodule)
                };
                rows.push(GitChangeRow { relative: change.relative.clone(), label, area, previous, submodule })
            };
            if status.contains(Status::CONFLICTED) {
                push(GitChangeArea::Conflicts, "!");
                continue;
            }
            if status.intersects(
                Status::INDEX_NEW
                    | Status::INDEX_MODIFIED
                    | Status::INDEX_DELETED
                    | Status::INDEX_RENAMED
                    | Status::INDEX_TYPECHANGE,
            ) {
                push(GitChangeArea::Staged, area_label(status, true));
            }
            if status.contains(Status::WT_NEW) {
                push(GitChangeArea::Untracked, "?");
            } else if status.intersects(
                Status::WT_MODIFIED
                    | Status::WT_DELETED
                    | Status::WT_RENAMED
                    | Status::WT_TYPECHANGE,
            ) {
                push(GitChangeArea::Changes, area_label(status, false));
            }
        }
        rows.sort_by(|a, b| {
            a.area
                .cmp(&b.area)
                .then_with(|| a.relative.cmp(&b.relative))
        });
        rows
    }
}

/// A bounded, *fresh* multi-file working-tree/index preview for Classic's
/// "All Changes" entry. It does not stage, discard, checkout or resolve files.
/// Conflicted paths are listed without fabricating a two-way patch.
pub fn read_all_changes_diff(workspace: &Path) -> Result<GitPatchPage, String> {
    let repo = git2::Repository::open(workspace).map_err(|error| error.to_string())?;
    read_repository_all_changes_diff(repo)
}

fn read_repository_all_changes_diff(mut repo: git2::Repository) -> Result<GitPatchPage, String> {
    // Use the same repository handle for status and every patch in this
    // aggregate instead of rediscovering a repository for each filename.
    let snapshot = GitSnapshot::load_repository(&mut repo)?;
    let rows = snapshot.visible_rows("");
    let mut text = format!(
        "All Changes · {} · {} Git area(s) · read-only\n\n",
        snapshot.branch,
        rows.len()
    );
    let mut clipped = snapshot.truncated || rows.len() > MAX_ALL_CHANGES_FILES;
    for row in rows.iter().take(MAX_ALL_CHANGES_FILES) {
        let header = format!(
            "\n# {} · {}\n",
            row.area.title(),
            row.relative.display()
        );
        if text.len() + header.len() + 256 >= MAX_ALL_CHANGES_BYTES {
            clipped = true;
            break;
        }
        text.push_str(&header);
        if row.area == GitChangeArea::Conflicts {
            text.push_str("Merge conflict: open this file in Source Control for Base/Ours/Theirs.\n");
            continue;
        }
        let patch = match read_repository_file_diff_page_for_area(&repo, &row.relative, row.area, 0) {
            Ok(page) => page,
            Err(error) => {
                text.push_str(&format!("Read-only preview unavailable: {error}\n"));
                continue;
            }
        };
        let budget = MAX_ALL_CHANGES_BYTES.saturating_sub(text.len() + 160);
        let visible = patch.text.len().min(budget);
        let visible = patch.text.floor_char_boundary(visible);
        text.push_str(&patch.text[..visible]);
        if visible < patch.text.len() || patch.next_line.is_some() || patch.clipped_long_line {
            text.push_str("\n... file preview limited; click its row for paged full Diff\n");
        }
    }
    if clipped {
        text.push_str("\n... All Changes preview limited; use Source Control files for the remainder\n");
    }
    Ok(GitPatchPage {
        text,
        start_line: 0,
        next_line: None,
        clipped_long_line: clipped,
    })
}

#[cfg(test)]
#[path = "git_inspect_classic_parity_tests.rs"]
mod classic_source_control_parity_tests;

fn area_label(status: git2::Status, index: bool) -> &'static str {
    use git2::Status;
    if index {
        if status.contains(Status::INDEX_DELETED) {
            "D"
        } else if status.contains(Status::INDEX_NEW) {
            "A"
        } else if status.contains(Status::INDEX_RENAMED) {
            "R"
        } else if status.contains(Status::INDEX_TYPECHANGE) {
            "T"
        } else {
            "M"
        }
    } else if status.contains(Status::WT_DELETED) {
        "D"
    } else if status.contains(Status::WT_RENAMED) {
        "R"
    } else if status.contains(Status::WT_TYPECHANGE) {
        "T"
    } else {
        "M"
    }
}

/// Git history can include deleted files, so do not canonicalize or require
/// the worktree target to exist. Refuse traversal/absolute/non-Unicode paths
/// before handing a pathspec to the read-only History view.
pub fn git_history_file_filter(relative: &Path) -> Result<String, String> {
    if !is_plain_relative_path(relative) {
        return Err("Unsafe Git history path".into());
    }
    let path = relative
        .to_str()
        .ok_or_else(|| "Git history path must be Unicode".to_owned())?
        .replace('\\', "/");
    Ok(path)
}

fn classify(status: git2::Status) -> &'static str {
    use git2::Status;
    if status.contains(Status::CONFLICTED) {
        "CONFLICT"
    } else if status.intersects(Status::INDEX_DELETED | Status::WT_DELETED) {
        "D"
    } else if status.intersects(Status::INDEX_NEW | Status::WT_NEW) {
        "?"
    } else if status.intersects(Status::INDEX_RENAMED | Status::WT_RENAMED) {
        "R"
    } else if status.intersects(Status::INDEX_MODIFIED | Status::WT_MODIFIED) {
        "M"
    } else if status.intersects(Status::INDEX_TYPECHANGE | Status::WT_TYPECHANGE) {
        "T"
    } else {
        "·"
    }
}

pub fn read_file_diff(workspace: &Path, relative: &Path) -> Result<String, String> {
    if !is_plain_relative_path(relative) {
        return Err("Unsafe Git path".into());
    }
    let repo = git2::Repository::discover(workspace).map_err(|e| e.to_string())?;
    let repo_root = repo.workdir().ok_or("No Git working tree")?;
    let mut options = git2::DiffOptions::new();
    options.pathspec(relative).context_lines(3);
    let diff = repo
        .diff_index_to_workdir(None, Some(&mut options))
        .map_err(|e| e.to_string())?;
    let mut output = String::new();
    let mut truncated = false;
    append_diff(&diff, &mut output, &mut truncated)?;
    if output.is_empty() {
        let tree = repo.head().ok().and_then(|head| head.peel_to_tree().ok());
        let staged = repo
            .diff_tree_to_index(tree.as_ref(), None, Some(&mut options))
            .map_err(|e| e.to_string())?;
        append_diff(&staged, &mut output, &mut truncated)?;
    }
    if output.is_empty() {
        // Untracked files don't participate in Git's index-to-workdir diff.
        let file = repo_root.join(relative);
        let canonical = dunce::canonicalize(&file).map_err(|e| e.to_string())?;
        let root = dunce::canonicalize(repo_root).map_err(|e| e.to_string())?;
        if !canonical.starts_with(root) || !canonical.is_file() {
            return Err("Git preview target is not a regular workspace file".into());
        }
        let metadata = fs::metadata(&canonical).map_err(|e| e.to_string())?;
        if metadata.len() > MAX_PATCH_BYTES as u64 {
            return Ok("Untracked file · too large for native diff preview".into());
        }
        let text = fs::read_to_string(&canonical)
            .map_err(|_| "Binary or non-UTF-8 file; preview unavailable".to_string())?;
        output = format!("Untracked (read-only): {}\n{}", relative.display(), text);
    }
    if truncated {
        output.push_str("\n… diff preview truncated");
    }
    Ok(output)
}

/// Area-aware, read-only diff. A staged+unstaged file is never collapsed:
/// Staged shows HEAD -> index, Changes shows index -> working tree.
pub fn read_file_diff_for_area(
    workspace: &Path,
    relative: &Path,
    area: GitChangeArea,
) -> Result<String, String> {
    let repo = git2::Repository::open(workspace).map_err(|error| error.to_string())?;
    read_repository_file_diff(&repo, relative, area)
}

fn read_repository_file_diff(repo: &git2::Repository, relative: &Path, area: GitChangeArea) -> Result<String, String> {
    if !is_plain_relative_path(relative) {
        return Err("Unsafe Git path".into());
    }
    let root = repo.workdir().ok_or("No Git working tree")?;
    let status = repo
        .status_file(relative)
        .map_err(|error| error.to_string())?;
    let valid = match area {
        GitChangeArea::Staged => status.intersects(
            git2::Status::INDEX_NEW
                | git2::Status::INDEX_MODIFIED
                | git2::Status::INDEX_DELETED
                | git2::Status::INDEX_RENAMED
                | git2::Status::INDEX_TYPECHANGE,
        ),
        GitChangeArea::Changes => status.intersects(
            git2::Status::WT_MODIFIED
                | git2::Status::WT_DELETED
                | git2::Status::WT_RENAMED
                | git2::Status::WT_TYPECHANGE,
        ),
        GitChangeArea::Untracked => status.contains(git2::Status::WT_NEW),
        GitChangeArea::Conflicts => false,
    };
    if !valid || status.contains(git2::Status::CONFLICTED) {
        return Err(
            "This Git row changed or has unresolved conflicts; refresh Source Control".into(),
        );
    }
    if area == GitChangeArea::Untracked {
        // Git stores a link as its target path; what it points at is not read.
        let entry = root.join(relative);
        if fs::symlink_metadata(&entry).is_ok_and(|entry| entry.file_type().is_symlink()) {
            let target = fs::read_link(&entry).map_err(|error| error.to_string())?;
            return Ok(format!("Untracked (read-only): {}\n\u{2192} {}", relative.display(), target.display()));
        }
        let canonical =
            dunce::canonicalize(root.join(relative)).map_err(|error| error.to_string())?;
        let canonical_root = dunce::canonicalize(root).map_err(|error| error.to_string())?;
        if !canonical.starts_with(&canonical_root) || !canonical.is_file() {
            return Err("Untracked preview target is not a regular worktree file".into());
        }
        let metadata = fs::metadata(&canonical).map_err(|error| error.to_string())?;
        if metadata.len() > MAX_PATCH_BYTES as u64 {
            return Ok("Untracked file is too large for Native text preview".into());
        }
        let contents = fs::read_to_string(canonical)
            .map_err(|_| "Untracked file is binary or not UTF-8".to_string())?;
        return Ok(format!(
            "Untracked (read-only): {}\n{}",
            relative.display(),
            contents
        ));
    }
    let mut options = git2::DiffOptions::new();
    options.pathspec(relative).context_lines(3);
    let diff = match area {
        GitChangeArea::Staged => {
            let tree = repo.head().ok().and_then(|head| head.peel_to_tree().ok());
            repo.diff_tree_to_index(tree.as_ref(), None, Some(&mut options))
        }
        GitChangeArea::Changes => repo.diff_index_to_workdir(None, Some(&mut options)),
        GitChangeArea::Untracked | GitChangeArea::Conflicts => unreachable!(),
    }
    .map_err(|error| error.to_string())?;
    let mut output = format!("{}: {}\n", area.title(), relative.display());
    let mut truncated = false;
    append_diff(&diff, &mut output, &mut truncated)?;
    if truncated {
        output.push_str("\n… diff preview truncated");
    }
    if output.len() > MAX_PATCH_BYTES {
        output.truncate(output.floor_char_boundary(MAX_PATCH_BYTES));
        output.push_str("\n… diff preview truncated");
    }
    Ok(output)
}

/// Read a *committed or indexed* original blob. Never read the working file,
/// and never fabricate an original for a new/untracked/conflicted file.
pub fn read_git_original_for_area(
    workspace: &Path,
    relative: &Path,
    area: GitChangeArea,
) -> Result<String, String> {
    if !is_plain_relative_path(relative) {
        return Err("Unsafe Git original path".into());
    }
    let repo = git2::Repository::discover(workspace).map_err(|error| error.to_string())?;
    repo.workdir().ok_or("No Git working tree")?;
    let status = repo
        .status_file(relative)
        .map_err(|error| error.to_string())?;
    if status.contains(git2::Status::CONFLICTED) {
        return Err("Use the merge conflict view to inspect original revisions".into());
    }
    let (blob, label) = match area {
        GitChangeArea::Staged => {
            if !status.intersects(
                git2::Status::INDEX_NEW
                    | git2::Status::INDEX_MODIFIED
                    | git2::Status::INDEX_DELETED
                    | git2::Status::INDEX_RENAMED
                    | git2::Status::INDEX_TYPECHANGE,
            ) {
                return Err("Staged Git row is stale; refresh Source Control".into());
            }
            let tree = match repo.head().and_then(|head| head.peel_to_tree()) {
                Ok(tree) => tree,
                Err(_) => return Ok("New file: no committed original at HEAD".into()),
            };
            let entry = match tree.get_path(relative) {
                Ok(entry) => entry,
                Err(error) if error.code() == git2::ErrorCode::NotFound => {
                    return Ok("New file: no committed original at HEAD".into())
                }
                Err(error) => return Err(error.to_string()),
            };
            let blob = repo
                .find_blob(entry.id())
                .map_err(|_| "HEAD original is not a regular Git blob".to_string())?;
            (blob, "HEAD (before staged changes)")
        }
        GitChangeArea::Changes => {
            if !status.intersects(
                git2::Status::WT_MODIFIED
                    | git2::Status::WT_DELETED
                    | git2::Status::WT_RENAMED
                    | git2::Status::WT_TYPECHANGE,
            ) {
                return Err("Unstaged Git row is stale; refresh Source Control".into());
            }
            let index = repo.index().map_err(|error| error.to_string())?;
            let entry = index
                .get_path(relative, 0)
                .ok_or("No indexed original for this worktree file")?;
            let blob = repo
                .find_blob(entry.id)
                .map_err(|_| "Indexed original is not a regular Git blob".to_string())?;
            (blob, "Index (before unstaged changes)")
        }
        GitChangeArea::Untracked => return Ok("Untracked file: no Git original available".into()),
        GitChangeArea::Conflicts => {
            return Err("Use the merge conflict view for conflicted files".into())
        }
    };
    let contents = blob.content();
    if contents.len() > MAX_PATCH_BYTES {
        return Ok(format!(
            "{label}: {}\nToo large for Native text preview",
            relative.display()
        ));
    }
    if contents.contains(&0) {
        return Ok(format!(
            "{label}: {}\nBinary file: text preview unavailable",
            relative.display()
        ));
    }
    let body = std::str::from_utf8(contents)
        .map_err(|_| "Original Git blob is not UTF-8 text".to_string())?;
    Ok(format!("{label}: {}\n\n{body}", relative.display()))
}

/// An immutable Git blob snapshot suitable for a dedicated read-only tab.
/// Unlike a worktree editor buffer it has no save path, drafts or write API.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitOriginalSnapshot {
    pub relative: PathBuf,
    pub area: GitChangeArea,
    pub blob_oid: String,
    pub content: String,
    /// Optional immutable commit-tree source (e.g. a Git Graph merge base).
    /// None retains the normal HEAD or Index labels.
    pub revision_label: Option<String>,
}

impl GitOriginalSnapshot {
    pub fn title(&self) -> String {
        let filename = self
            .relative
            .file_name()
            .unwrap_or_default()
            .to_string_lossy();
        let revision = self.revision_label.as_deref().unwrap_or(match self.area {
            GitChangeArea::Staged => "HEAD",
            GitChangeArea::Changes => "INDEX",
            GitChangeArea::Untracked | GitChangeArea::Conflicts => "invalid",
        });
        format!("{filename} · {revision} · {}", &self.blob_oid[..8])
    }
}

/// Resolve an original Git blob with its exact object identity. New files,
/// untracked paths, conflicted paths, binaries and too-large snapshots are
/// rejected instead of opening a writable surrogate or synthetic message.
pub fn read_git_original_snapshot(
    workspace: &Path,
    relative: &Path,
    area: GitChangeArea,
) -> Result<GitOriginalSnapshot, String> {
    if !is_plain_relative_path(relative) {
        return Err("Unsafe Git original path".into());
    }
    let repo = git2::Repository::open(workspace).map_err(|e| e.to_string())?;
    let root = dunce::canonicalize(repo.workdir().ok_or("No Git working tree")?)
        .map_err(|e| e.to_string())?;
    let workspace = dunce::canonicalize(workspace).map_err(|e| e.to_string())?;
    if root != workspace {
        return Err("Original requires the currently selected worktree root".into());
    }
    read_repository_original_snapshot(&repo, relative, area)
}

fn read_repository_original_snapshot(
    repo: &git2::Repository,
    relative: &Path,
    area: GitChangeArea,
) -> Result<GitOriginalSnapshot, String> {
    let status = repo.status_file(relative).map_err(|e| e.to_string())?;
    if status.contains(git2::Status::CONFLICTED) {
        return Err("Unresolved conflicts require the merge resolution view".into());
    }
    let previous = rename_source(repo, relative, status, area);
    let original = previous.as_deref().unwrap_or(relative);
    let id = match area {
        GitChangeArea::Staged => {
            if !status.intersects(
                git2::Status::INDEX_NEW
                    | git2::Status::INDEX_MODIFIED
                    | git2::Status::INDEX_DELETED
                    | git2::Status::INDEX_RENAMED
                    | git2::Status::INDEX_TYPECHANGE,
            ) {
                return Err("Staged Git row is stale; refresh Source Control".into());
            }
            let tree = repo
                .head()
                .and_then(|head| head.peel_to_tree())
                .map_err(|_| "No original HEAD revision exists".to_string())?;
            tree.get_path(original)
                .map_err(|_| "New file: no committed HEAD original".to_string())?
                .id()
        }
        GitChangeArea::Changes => {
            if previous.is_none() && !status.intersects(
                git2::Status::WT_MODIFIED
                    | git2::Status::WT_DELETED
                    | git2::Status::WT_RENAMED
                    | git2::Status::WT_TYPECHANGE,
            ) {
                return Err("Unstaged Git row is stale; refresh Source Control".into());
            }
            let index = repo.index().map_err(|e| e.to_string())?;
            index
                .get_path(original, 0)
                .ok_or("No indexed original for this changed file")?
                .id
        }
        GitChangeArea::Untracked | GitChangeArea::Conflicts => {
            return Err("Untracked or conflicted files have no single Git original".into());
        }
    };
    let blob = repo
        .find_blob(id)
        .map_err(|_| "Git original is not a regular blob".to_string())?;
    if blob.content().len() > MAX_PATCH_BYTES {
        return Err("Git original exceeds the bounded read-only text tab size".into());
    }
    if blob.is_binary() || blob.content().contains(&0) {
        return Err("Binary Git original cannot be displayed as text".into());
    }
    let content = std::str::from_utf8(blob.content())
        .map_err(|_| "Git original is not valid UTF-8".to_string())?
        .to_owned();
    Ok(GitOriginalSnapshot {
        relative: relative.to_path_buf(),
        area,
        blob_oid: id.to_string(),
        content,
        revision_label: None,
    })
}

/// Fetch a fresh segment without assembling the complete diff in memory.
/// Page navigation is intentionally limited to the selected changed file;
/// commit history and branch comparisons retain their own preview semantics.
///
/// A caller must replace the displayed page rather than concatenating pages:
/// worktree contents can change between independent requests.
pub fn read_file_diff_page(
    workspace: &Path,
    relative: &Path,
    start_line: usize,
) -> Result<GitPatchPage, String> {
    if !is_plain_relative_path(relative) {
        return Err("Unsafe Git path".into());
    }
    if start_line >= MAX_PAGED_DIFF_LINES {
        return Err("Git diff paging safety limit reached".into());
    }
    let repo = git2::Repository::open(workspace).map_err(|e| e.to_string())?;
    let mut options = git2::DiffOptions::new();
    options.pathspec(relative).context_lines(3);
    let unstaged = repo
        .diff_index_to_workdir(None, Some(&mut options))
        .map_err(|e| e.to_string())?;
    if unstaged.deltas().len() != 0 {
        return render_git_diff_page(&unstaged, start_line);
    }

    let tree = repo.head().ok().and_then(|head| head.peel_to_tree().ok());
    let staged = repo
        .diff_tree_to_index(tree.as_ref(), None, Some(&mut options))
        .map_err(|e| e.to_string())?;
    if staged.deltas().len() != 0 {
        return render_git_diff_page(&staged, start_line);
    }

    // An untracked file is not represented in the Git diff engine; preserve
    // the existing safe absolute-path/symlink/size checks for its preview.
    if start_line != 0 {
        return Err("Git patch changed; reopen its first page".into());
    }
    let mut text = read_file_diff(workspace, relative)?;
    let mut clipped = false;
    if text.len() > MAX_PATCH_BYTES {
        // The normal untracked file-size check counts file bytes, whereas
        // its display adds a read-only header. The *complete preview* must
        // still respect the same page budget and explicitly warn on loss.
        text.truncate(text.floor_char_boundary(MAX_PATCH_BYTES));
        text.push_str("\n… diff preview truncated");
        clipped = true;
    }
    Ok(GitPatchPage {
        text,
        start_line,
        next_line: None,
        clipped_long_line: clipped,
    })
}

/// Render exactly the selected Source Control area, never choosing a
/// different staged/working patch for a file with both kinds of changes.
/// This supports the same central Hunk pager for Staged and Changes rows.
pub fn read_file_diff_page_for_area(
    workspace: &Path,
    relative: &Path,
    area: GitChangeArea,
    start_line: usize,
) -> Result<GitPatchPage, String> {
    if !is_plain_relative_path(relative) {
        return Err("Unsafe Git path".into());
    }
    if start_line >= MAX_PAGED_DIFF_LINES {
        return Err("Git diff paging safety limit reached".into());
    }
    if area == GitChangeArea::Conflicts {
        return Err("Resolve the Git conflict before opening a file diff".into());
    }
    let repo = git2::Repository::open(workspace).map_err(|error| error.to_string())?;
    read_repository_file_diff_page_for_area(&repo, relative, area, start_line)
}

fn read_repository_file_diff_page_for_area(
    repo: &git2::Repository,
    relative: &Path,
    area: GitChangeArea,
    start_line: usize,
) -> Result<GitPatchPage, String> {
    use git2::Status;
    use crate::git_submodules::{resolve_submodule_file, SubmoduleFile};
    match resolve_submodule_file(repo, relative, area)? {
        Some(SubmoduleFile::Worktree(root, inner)) => return read_file_diff_page_for_area(&root, &inner, area, start_line),
        Some(SubmoduleFile::Range { child, from, to, relative }) =>
            return render_git_diff_page(&SubmoduleFile::range_diff(&child, from, to, &relative)?, start_line),
        None => {}
    }
    let status = repo
        .status_file(relative)
        .map_err(|error| error.to_string())?;
    let previous = rename_source(repo, relative, status, area);
    let valid = previous.is_some() || match area {
        GitChangeArea::Staged => status.intersects(
            Status::INDEX_NEW
                | Status::INDEX_MODIFIED
                | Status::INDEX_DELETED
                | Status::INDEX_RENAMED
                | Status::INDEX_TYPECHANGE,
        ),
        GitChangeArea::Changes => status.intersects(
            Status::WT_MODIFIED | Status::WT_DELETED | Status::WT_RENAMED | Status::WT_TYPECHANGE,
        ),
        GitChangeArea::Untracked => status.contains(Status::WT_NEW),
        GitChangeArea::Conflicts => false,
    };
    if !valid || status.contains(Status::CONFLICTED) {
        return Err("Git change area is stale; refresh Source Control".into());
    }
    if area == GitChangeArea::Untracked {
        if start_line != 0 {
            return Err("Untracked preview is one page; refresh the selected file".into());
        }
        let mut text = read_repository_file_diff(repo, relative, area)?;
        let mut clipped = false;
        if text.len() > MAX_PATCH_BYTES {
            text.truncate(text.floor_char_boundary(MAX_PATCH_BYTES));
            text.push_str("\n… diff preview truncated");
            clipped = true;
        }
        return Ok(GitPatchPage {
            text,
            start_line,
            next_line: None,
            clipped_long_line: clipped,
        });
    }
    let mut opts = git2::DiffOptions::new();
    opts.pathspec(relative).disable_pathspec_match(true).context_lines(3);
    if let Some(previous) = &previous {
        opts.pathspec(previous).include_untracked(true).recurse_untracked_dirs(true).show_untracked_content(true);
    }
    let mut patch = match area {
        GitChangeArea::Staged => {
            let tree = repo.head().ok().and_then(|head| head.peel_to_tree().ok());
            repo.diff_tree_to_index(tree.as_ref(), None, Some(&mut opts))
        }
        GitChangeArea::Changes => repo.diff_index_to_workdir(None, Some(&mut opts)),
        GitChangeArea::Untracked | GitChangeArea::Conflicts => unreachable!(),
    }
    .map_err(|error| error.to_string())?;
    if previous.is_some() {
        let mut similar = git2::DiffFindOptions::new();
        similar.renames(true).for_untracked(true);
        patch.find_similar(Some(&mut similar)).map_err(|error| error.to_string())?;
    }
    if patch.deltas().len() == 0 {
        return Err("Selected Git patch changed; refresh Source Control".into());
    }
    render_git_diff_page(&patch, start_line)
}
fn render_git_diff_page(diff: &git2::Diff<'_>, start_line: usize) -> Result<GitPatchPage, String> {
    let mut text = String::new();
    let mut seen = 0usize;
    let mut next_line = None;
    let mut clipped_long_line = false;
    let mut deliberately_stopped = false;
    let mut safety_limit_reached = false;
    let print = diff.print(git2::DiffFormat::Patch, |_, _, line| {
        seen += 1;
        if seen > MAX_PAGED_DIFF_LINES {
            safety_limit_reached = true;
            deliberately_stopped = true;
            return false;
        }
        if seen <= start_line {
            return true;
        }
        let prefix = matches!(line.origin(), '+' | '-' | ' ');
        let raw = line.content();
        let requested = raw.len().saturating_add(usize::from(prefix));
        let remaining = MAX_PATCH_BYTES.saturating_sub(text.len());
        if clipped_long_line || (requested > remaining && !text.is_empty()) {
            next_line = Some(seen - 1);
            deliberately_stopped = true;
            return false;
        }
        if prefix {
            text.push(line.origin());
        }
        let remaining = MAX_PATCH_BYTES.saturating_sub(text.len());
        let slice = &raw[..raw.len().min(remaining)];
        let lossy = String::from_utf8_lossy(slice);
        if lossy.len() <= remaining {
            text.push_str(&lossy);
        } else {
            text.push_str(&lossy[..lossy.floor_char_boundary(remaining)]);
            clipped_long_line = true;
        }
        if raw.len() > remaining {
            // Exception for a single oversize line: preserve a bounded
            // excerpt and explicitly disclose that the rest was skipped.
            clipped_long_line = true;
        }
        true
    });
    if safety_limit_reached {
        return Err("Git diff paging safety limit reached".into());
    }
    if let Err(error) = print {
        if !deliberately_stopped {
            return Err(error.to_string());
        }
    }
    if seen < start_line || (text.is_empty() && start_line != 0) {
        return Err("Git patch changed; reopen its first page".into());
    }
    if clipped_long_line {
        text.push_str("\n… Git diff line exceeds 32 KiB and was clipped");
    }
    Ok(GitPatchPage {
        text,
        start_line,
        next_line,
        clipped_long_line,
    })
}

fn append_diff(
    diff: &git2::Diff<'_>,
    out: &mut String,
    truncated: &mut bool,
) -> Result<(), String> {
    diff.print(git2::DiffFormat::Patch, |_, _, line| {
        if *truncated {
            return true;
        }
        if matches!(line.origin(), '+' | '-' | ' ') {
            if out.len() == MAX_PATCH_BYTES {
                *truncated = true;
                return true;
            }
            out.push(line.origin());
        }
        let available = MAX_PATCH_BYTES.saturating_sub(out.len());
        let bytes = line.content();
        let raw = String::from_utf8_lossy(&bytes[..bytes.len().min(available)]);
        if raw.len() <= available {
            out.push_str(&raw);
        } else {
            // A sliced multibyte UTF-8 codepoint can expand to U+FFFD.
            // Preserve a valid UTF-8 boundary without exceeding the limit.
            out.push_str(&raw[..raw.floor_char_boundary(available)]);
            *truncated = true;
        }
        if bytes.len() > available {
            *truncated = true;
        }
        true
    })
    .map_err(|e| e.to_string())
}

#[cfg(test)]
#[path = "git_inspect_tests.rs"]
mod tests;
