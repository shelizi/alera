//! Read-only, bounded Git inspection. No Git index/refs/worktree writes.
//! Background-only caller: Git status and patch calculation may touch many files.

use std::fs;
use std::path::{Component, Path, PathBuf};

const MAX_CHANGES: usize = 120;
const MAX_PATCH_BYTES: usize = 32 * 1024;
const MAX_ALL_CHANGES_BYTES: usize = 24 * 1024;
const MAX_ALL_CHANGES_FILES: usize = 48;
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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum GitChangeArea {
    Conflicts,
    Staged,
    Changes,
    Untracked,
}

impl GitChangeArea {
    pub fn title(self) -> &'static str {
        match self {
            Self::Conflicts => "MERGE CONFLICTS",
            Self::Staged => "STAGED CHANGES",
            Self::Changes => "CHANGES",
            Self::Untracked => "UNTRACKED",
        }
    }
    pub fn can_stage(self) -> bool {
        matches!(self, Self::Changes | Self::Untracked)
    }
    pub fn can_unstage(self) -> bool {
        self == Self::Staged
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GitChangeRow {
    pub relative: PathBuf,
    pub label: &'static str,
    pub area: GitChangeArea,
}

/// Selection owned by one explicit Source Control snapshot. The caller clears
/// it on repository switches and refreshes; a range stays within one area.
#[derive(Debug, Default)]
pub struct ScopedChangeSelection {
    rows: std::collections::BTreeSet<GitChangeRow>,
    anchor: Option<GitChangeRow>,
}

/// A search revision is independent of the repository/worker ticket: editing
/// a search invalidates stale row actions, not a running operation's completion.
#[derive(Debug, Default)]
pub struct ScopedChangeFilter {
    query: String,
    revision: u64,
}

impl ScopedChangeFilter {
    pub fn update(&mut self, query: String, selection: &mut ScopedChangeSelection) -> bool {
        if self.query == query {
            return false;
        }
        self.query = query;
        self.revision = self.revision.wrapping_add(1);
        selection.clear();
        true
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn active(&self) -> bool {
        !self.query.trim().is_empty()
    }

    pub fn rows(&self, snapshot: &GitSnapshot) -> Vec<GitChangeRow> {
        snapshot.visible_rows(&self.query)
    }

    pub fn contains(&self, snapshot: &GitSnapshot, row: &GitChangeRow, revision: u64) -> bool {
        self.revision == revision && self.rows(snapshot).contains(row)
    }

    /// A filtered group never silently becomes the whole repository or changes
    /// membership between rendering and button activation.
    pub fn group_is_current(&self, snapshot: &GitSnapshot, area: GitChangeArea, reviewed: &[GitChangeRow], revision: u64) -> bool {
        !snapshot.truncated && self.revision == revision && !reviewed.is_empty()
            && self.rows(snapshot).into_iter().filter(|row| row.area == area).eq(reviewed.iter().cloned())
    }
}

impl ScopedChangeSelection {
    pub fn clear(&mut self) {
        self.rows.clear();
        self.anchor = None;
    }

    pub fn contains(&self, row: &GitChangeRow) -> bool {
        self.rows.contains(row)
    }

    pub fn select(&mut self, row: GitChangeRow, visible: &[GitChangeRow], toggle: bool, shift: bool) -> bool {
        if !visible.contains(&row) {
            return false;
        }
        self.rows.retain(|item| visible.contains(item));
        if shift {
            let area: Vec<_> = visible.iter().filter(|item| item.area == row.area).collect();
            if let Some(anchor) = self.anchor.as_ref().filter(|anchor| anchor.area == row.area) {
                if let (Some(from), Some(to)) = (
                    area.iter().position(|item| *item == anchor),
                    area.iter().position(|item| *item == &row),
                ) {
                    if !toggle { self.rows.clear(); }
                    for item in &area[from.min(to)..=from.max(to)] {
                        if self.rows.len() >= MAX_CHANGES { break; }
                        self.rows.insert((*item).clone());
                    }
                    return true;
                }
            }
        }
        if !toggle { self.rows.clear(); }
        if toggle && self.rows.contains(&row) {
            self.rows.remove(&row);
        } else if self.rows.len() < MAX_CHANGES {
            self.rows.insert(row.clone());
        }
        self.anchor = Some(row);
        true
    }

    pub fn eligible(&self, visible: &[GitChangeRow], stage: bool) -> Vec<GitChangeRow> {
        visible.iter().filter(|row| self.contains(row) &&
            if stage { row.area.can_stage() } else { row.area.can_unstage() }).cloned().collect()
    }
}

/// Validate the entire reviewed batch before any index mutation. Never add
/// files discovered by the fresh status read; require the exact reviewed row
/// (including area and status label) to still exist.
pub fn reviewed_scoped_batch_paths(
    reviewed: &[GitChangeRow],
    live: &[GitChangeRow],
    selected: &[GitChangeRow],
    stage: bool,
) -> Result<Vec<PathBuf>, String> {
    if selected.is_empty() || selected.len() > MAX_CHANGES {
        return Err("Select between 1 and 120 Git files".into());
    }
    let mut paths = std::collections::BTreeSet::new();
    for row in selected {
        if !(if stage { row.area.can_stage() } else { row.area.can_unstage() })
            || !reviewed.contains(row) || !live.contains(row)
            || !paths.insert(row.relative.clone())
        {
            return Err("Git selection changed; refresh and review again".into());
        }
    }
    Ok(paths.into_iter().collect())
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
    let stageable = changes.iter().any(|row| row.area.can_stage());
    if !conflicts && staged && !message.trim().is_empty() {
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
    if !message.trim().is_empty() && rows.iter().any(|row| row.area == GitChangeArea::Staged) {
        return Some(GitPrimaryAction::Commit);
    }
    if !snapshot.truncated && rows.iter().any(|row| row.area.can_stage()) {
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
        if relative_root.is_some_and(|path| !safe_relative(path)) {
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
        if !source.as_os_str().is_empty() && !safe_relative(source) {
            return None;
        }
        Some(self.relative_root.as_deref().unwrap_or_else(|| Path::new("")).join(source))
    }

    pub fn to_source_relative(&self, workspace_path: &Path) -> Option<PathBuf> {
        if !workspace_path.as_os_str().is_empty() && !safe_relative(workspace_path) {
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
        let mut opts = git2::StatusOptions::new();
        opts.include_untracked(true)
            .recurse_untracked_dirs(true)
            .include_ignored(false);
        let statuses = repo.statuses(Some(&mut opts)).map_err(|e| e.to_string())?;
        let mut changed_files = Vec::new();
        let mut truncated = false;
        for item in statuses.iter() {
            let Ok(path) = item.path() else { continue };
            let relative = PathBuf::from(path);
            if !safe_relative(&relative) {
                continue;
            }
            changed_files.push(GitChange {
                relative,
                label: classify(item.status()),
                status: item.status(),
            });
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
            if !filter.is_empty()
                && !change
                    .relative
                    .to_string_lossy()
                    .to_lowercase()
                    .contains(&filter)
            {
                continue;
            }
            let status = change.status;
            let mut push = |area, label| {
                rows.push(GitChangeRow {
                    relative: change.relative.clone(),
                    label,
                    area,
                })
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
    let repo = git2::Repository::discover(workspace).map_err(|error| error.to_string())?;
    read_repository_all_changes_diff(repo)
}

/// All Changes for the exact selected nested worktree. Opening the scope
/// first prevents repository discovery from falling back to its parent.
pub fn read_scoped_all_changes_diff(scope: &GitSourceControlScope) -> Result<GitPatchPage, String> {
    read_repository_all_changes_diff(scope.open_repository()?)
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
        let visible = patch.text.len().min(budget).min(4096);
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
mod classic_source_control_parity_tests {
    use super::*;
    use git2::Status;

    #[test]
    fn provisional_status_never_infers_remote_actions() {
        use GitPrimaryAction::*;
        let staged = snapshot(&[Status::INDEX_MODIFIED], Some((2, 3)), false);
        assert_eq!(status_first_primary_action(Some(&staged), "message", false, false), Some(Commit));
        assert_eq!(status_first_primary_action(Some(&staged), "", false, false), None);
        assert_eq!(status_first_primary_action(Some(&staged), "", false, true), Some(Sync));
        let changed = snapshot(&[Status::WT_MODIFIED], Some((2, 3)), false);
        assert_eq!(status_first_primary_action(Some(&changed), "", false, false), Some(StageAll));
        assert_eq!(status_first_primary_action(Some(&changed), "", true, false), None);
        let truncated = snapshot(&[Status::WT_MODIFIED], None, true);
        assert_eq!(status_first_primary_action(Some(&truncated), "", false, false), None);
        let conflicted = snapshot(&[Status::CONFLICTED, Status::INDEX_MODIFIED], None, false);
        assert_eq!(status_first_primary_action(Some(&conflicted), "message", false, false), None);
    }

    #[test]
    fn split_status_publishes_without_metadata_and_preserves_rows_on_merge() {
        let dir = tempfile::tempdir().unwrap();
        let repo = git2::Repository::init(dir.path()).unwrap();
        let sig = git2::Signature::now("QA", "qa@example.invalid").unwrap();
        let tree = repo.find_tree(repo.index().unwrap().write_tree().unwrap()).unwrap();
        let oid = repo.commit(Some("HEAD"), &sig, &sig, "initial", &tree, &[]).unwrap();
        drop(tree);
        let name = repo.head().unwrap().shorthand().unwrap().to_owned();
        repo.branch("another", &repo.find_commit(oid).unwrap(), false).unwrap();
        fs::write(dir.path().join("new.txt"), "one").unwrap();
        let GitStatusRead { mut snapshot, identity } = GitSnapshot::load_status(dir.path()).unwrap();
        assert_eq!(snapshot.changed_files.len(), 1);
        assert!(snapshot.upstream_configured);
        assert!(!snapshot.has_stashes);
        let row_storage = snapshot.changed_files.as_ptr();
        let rows = snapshot.visible_rows("");
        // The metadata read neither rescans nor replaces the changed rows.
        fs::write(dir.path().join("later.txt"), "two").unwrap();
        let metadata = GitMetadataRead::load(dir.path()).unwrap();
        let branches = metadata.apply_to(&identity, &mut snapshot).unwrap();
        assert!(branches.contains(&name));
        assert!(branches.contains(&"another".into()));
        assert!(!snapshot.upstream_configured);
        assert_eq!(snapshot.changed_files.as_ptr(), row_storage);
        assert_eq!(snapshot.visible_rows(""), rows);
        assert_eq!(GitSnapshot::load(dir.path()).unwrap().changed_files.len(), 2);
    }

    #[test]
    fn metadata_from_a_new_head_or_another_repository_cannot_merge() {
        let dir = tempfile::tempdir().unwrap();
        let repo = git2::Repository::init(dir.path()).unwrap();
        let sig = git2::Signature::now("QA", "qa@example.invalid").unwrap();
        let tree = repo.find_tree(repo.index().unwrap().write_tree().unwrap()).unwrap();
        let oid = repo.commit(Some("HEAD"), &sig, &sig, "initial", &tree, &[]).unwrap();
        let GitStatusRead { mut snapshot, identity } = GitSnapshot::load_status(dir.path()).unwrap();
        let parent = repo.find_commit(oid).unwrap();
        repo.commit(Some("HEAD"), &sig, &sig, "next", &tree, &[&parent]).unwrap();
        assert!(GitMetadataRead::load(dir.path()).unwrap().apply_to(&identity, &mut snapshot).is_err());
        assert!(snapshot.upstream_configured);
        let other = tempfile::tempdir().unwrap();
        let _other_repo = git2::Repository::init(other.path()).unwrap();
        assert!(GitMetadataRead::load(other.path()).unwrap().apply_to(&identity, &mut snapshot).is_err());
    }

    #[test]
    fn blocked_metadata_lane_coalesces_latest_status_and_retires_old_completions() {
        let identity = GitStatusIdentity { root: PathBuf::from("repo"), branch: "main".into(), head_oid: None };
        let mut queue = GitMetadataQueue::default();
        queue.invalidate();
        queue.enqueue(identity.clone());
        let blocked = queue.next().unwrap();
        assert!(!queue.ready());
        // A thousand status completions while metadata is blocked leave
        // only one newest request. No stale result can enable remote actions.
        for i in 0..1000 {
            queue.invalidate();
            queue.enqueue(GitStatusIdentity { branch: format!("branch-{i}"), ..identity.clone() });
            assert!(queue.next().is_none());
        }
        assert!(!queue.is_current(&blocked));
        queue.complete(&blocked, true);
        assert!(!queue.ready());
        let latest = queue.next().unwrap();
        assert_eq!(latest.identity.branch, "branch-999");
        assert!(queue.is_current(&latest));
        queue.complete(&latest, true);
        assert!(queue.ready());
        queue.reset();
        queue.enqueue(identity);
        let new = queue.next().unwrap();
        queue.complete(&latest, true);
        assert!(queue.is_current(&new));
        assert!(!queue.ready());
        queue.complete(&new, false);
        assert!(!queue.ready());
        assert!(queue.next().is_none());
    }

    fn snapshot(
        statuses: &[Status],
        tracking: Option<(usize, usize)>,
        truncated: bool,
    ) -> GitSnapshot {
        GitSnapshot {
            branch: "main".into(),
            upstream_configured: tracking.is_some(),
            has_stashes: false,
            has_head_commit: true,
            upstream: tracking.map(|(ahead, behind)| GitUpstreamState {
                name: "origin/main".into(),
                ahead,
                behind,
            }),
            changed_files: statuses
                .iter()
                .enumerate()
                .map(|(index, status)| GitChange {
                    relative: PathBuf::from(format!("file-{index}.txt")),
                    label: "M",
                    status: *status,
                })
                .collect(),
            truncated,
            repository_root: PathBuf::from("test-repo"),
        }
    }

    #[test]
    fn adaptive_actions_follow_classic_sync_label_and_safe_upstream_actions() {
        use GitPrimaryAction::*;
        assert_eq!(classic_primary_action(None, "message", false), None);
        let staged = snapshot(&[Status::INDEX_MODIFIED], None, false);
        assert_eq!(classic_primary_action(Some(&staged), "  ", false), Some(PublishBranch));
        assert_eq!(classic_primary_action(Some(&staged), "message", false), Some(Commit));
        assert_eq!(classic_primary_action(Some(&staged), "message", true), None);
        let conflicts = snapshot(&[Status::CONFLICTED, Status::INDEX_MODIFIED], None, false);
        assert_eq!(classic_primary_action(Some(&conflicts), "message", false), Some(Fetch));
        let stageable = snapshot(&[Status::WT_MODIFIED, Status::WT_NEW], None, false);
        assert_eq!(classic_primary_action(Some(&stageable), "", false), Some(PublishBranch));
        let limited = snapshot(&[Status::WT_MODIFIED], None, true);
        assert_eq!(classic_primary_action(Some(&limited), "", false), Some(PublishBranch));
        let mut stale = stageable.clone();
        stale.upstream_configured = true;
        assert_eq!(classic_primary_action(Some(&stale), "", false), Some(Fetch));
        let mut no_branch = stageable.clone();
        no_branch.branch = "(detached or unborn HEAD)".into();
        assert_eq!(classic_primary_action(Some(&no_branch), "", false), Some(StageAll));
        let mut detached = staged.clone();
        detached.branch = "HEAD".into();
        assert_eq!(classic_primary_action(Some(&detached), "", false), Some(Fetch));
        // A tracked branch without upstream changes can Stage All, not Publish.
        let tracked_stageable = snapshot(&[Status::WT_MODIFIED], Some((0, 0)), false);
        assert_eq!(classic_primary_action(Some(&tracked_stageable), "", false), Some(StageAll));
        for (ahead, behind, expected) in [
            (0, 0, Fetch),
            (0, 3, Pull),
            (2, 0, Push),
            (2, 3, Sync),
        ] {
            let repo = snapshot(&[], Some((ahead, behind)), false);
            assert_eq!(classic_primary_action(Some(&repo), "", false), Some(expected));
        }
    }

    #[test]
    fn configured_but_unfetched_upstream_shows_fetch_not_publish() {
        let dir = tempfile::tempdir().unwrap();
        let repo = git2::Repository::init(dir.path()).unwrap();
        let signature = git2::Signature::now("QA", "qa@example.invalid").unwrap();
        let tree_oid = repo.index().unwrap().write_tree().unwrap();
        let tree = repo.find_tree(tree_oid).unwrap();
        repo.commit(Some("HEAD"), &signature, &signature, "initial", &tree, &[]).unwrap();
        drop(tree);
        let branch = repo.head().unwrap().shorthand().unwrap().to_owned();
        let mut config = repo.config().unwrap();
        config.set_str(&format!("branch.{branch}.remote"), "origin").unwrap();
        config.set_str(&format!("branch.{branch}.merge"), &format!("refs/heads/{branch}")).unwrap();
        let snapshot = GitSnapshot::load(dir.path()).unwrap();
        assert!(snapshot.upstream.is_none());
        assert!(snapshot.upstream_configured);
        assert_eq!(classic_primary_action(Some(&snapshot), "", false), Some(GitPrimaryAction::Fetch));
    }

    #[test]
    fn fetched_local_upstream_ahead_status_is_read_only() {
        let dir = tempfile::tempdir().unwrap();
        let repo = git2::Repository::init(dir.path()).unwrap();
        let relative = Path::new("tracked.txt");
        fs::write(dir.path().join(relative), "first\n").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(relative).unwrap();
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let sig = git2::Signature::now("QA", "qa@example.invalid").unwrap();
        let initial = repo.commit(Some("HEAD"), &sig, &sig, "initial", &tree, &[]).unwrap();
        drop(tree);
        drop(index);
        let branch_name = repo.head().unwrap().shorthand().unwrap().to_owned();
        repo.remote("origin", "https://example.invalid/repo").unwrap();
        repo.reference(&format!("refs/remotes/origin/{branch_name}"), initial, true, "QA remote")
            .unwrap();
        repo.find_branch(&branch_name, git2::BranchType::Local).unwrap()
            .set_upstream(Some(&format!("origin/{branch_name}"))).unwrap();
        let before_head = repo.head().unwrap().target();
        let before_index = fs::read(repo.path().join("index")).unwrap();
        let state = GitSnapshot::load(dir.path()).unwrap();
        assert_eq!(state.upstream.as_ref().map(|track| (track.ahead, track.behind)), Some((0, 0)));
        assert_eq!(repo.head().unwrap().target(), before_head);
        assert_eq!(fs::read(repo.path().join("index")).unwrap(), before_index);
        fs::write(dir.path().join(relative), "second\n").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(relative).unwrap();
        index.write().unwrap();
        let next_tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let parent = repo.find_commit(initial).unwrap();
        repo.commit(Some("HEAD"), &sig, &sig, "second", &next_tree, &[&parent]).unwrap();
        drop(next_tree);
        drop(index);
        let ahead = GitSnapshot::load(dir.path()).unwrap();
        assert_eq!(ahead.upstream.as_ref().map(|track| (track.ahead, track.behind)), Some((1, 0)));
    }

    #[test]
    fn all_changes_preview_is_bounded_and_never_writes_git_or_worktree() {
        let dir = tempfile::tempdir().unwrap();
        let repo = git2::Repository::init(dir.path()).unwrap();
        let file = dir.path().join("a.txt");
        fs::write(&file, "base\n").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(Path::new("a.txt")).unwrap();
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let sig = git2::Signature::now("QA", "qa@example.invalid").unwrap();
        repo.commit(Some("HEAD"), &sig, &sig, "base", &tree, &[]).unwrap();
        drop(tree);
        drop(index);
        fs::write(&file, "modified\n").unwrap();
        fs::write(dir.path().join("untracked.txt"), "new\n").unwrap();
        let before_head = repo.head().unwrap().target();
        let before_index = fs::read(repo.path().join("index")).unwrap();
        let before_file = fs::read(&file).unwrap();
        let result = read_all_changes_diff(dir.path()).unwrap();
        assert!(result.text.contains("a.txt"));
        assert!(result.text.contains("untracked.txt"));
        assert!(result.text.contains("read-only"));
        assert!(result.text.len() <= MAX_ALL_CHANGES_BYTES + 200);
        assert_eq!(repo.head().unwrap().target(), before_head);
        assert_eq!(fs::read(repo.path().join("index")).unwrap(), before_index);
        assert_eq!(fs::read(&file).unwrap(), before_file);
    }
}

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

fn safe_relative(path: &Path) -> bool {
    path.components().all(|c| matches!(c, Component::Normal(_))) && !path.as_os_str().is_empty()
}

/// Git history can include deleted files, so do not canonicalize or require
/// the worktree target to exist. Refuse traversal/absolute/non-Unicode paths
/// before handing a pathspec to the read-only History view.
pub fn git_history_file_filter(relative: &Path) -> Result<String, String> {
    if !safe_relative(relative) {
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
    if !safe_relative(relative) {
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
    let repo = git2::Repository::discover(workspace).map_err(|error| error.to_string())?;
    read_repository_file_diff(&repo, relative, area)
}

pub fn read_scoped_file_diff(scope: &GitSourceControlScope, relative: &Path, area: GitChangeArea) -> Result<String, String> {
    read_repository_file_diff(&scope.open_repository()?, relative, area)
}

fn read_repository_file_diff(repo: &git2::Repository, relative: &Path, area: GitChangeArea) -> Result<String, String> {
    if !safe_relative(relative) {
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
    if !safe_relative(relative) {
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
    if !safe_relative(relative) {
        return Err("Unsafe Git original path".into());
    }
    let repo = git2::Repository::discover(workspace).map_err(|e| e.to_string())?;
    let root = dunce::canonicalize(repo.workdir().ok_or("No Git working tree")?)
        .map_err(|e| e.to_string())?;
    let workspace = dunce::canonicalize(workspace).map_err(|e| e.to_string())?;
    if root != workspace {
        return Err("Original requires the currently selected worktree root".into());
    }
    read_repository_original_snapshot(&repo, relative, area)
}

/// Lookup uses repository-relative paths. The immutable tab identity is
/// workspace-relative, so parent and child files cannot alias.
pub fn read_scoped_git_original_snapshot(
    scope: &GitSourceControlScope,
    relative: &Path,
    area: GitChangeArea,
) -> Result<GitOriginalSnapshot, String> {
    if !safe_relative(relative) {
        return Err("Unsafe Git original path".into());
    }
    let repo = scope.open_repository()?;
    let mut snapshot = read_repository_original_snapshot(&repo, relative, area)?;
    snapshot.relative = scope.to_workspace_relative(relative).ok_or("Unsafe Git original path")?;
    Ok(snapshot)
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
            tree.get_path(relative)
                .map_err(|_| "New file: no committed HEAD original".to_string())?
                .id()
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
            let index = repo.index().map_err(|e| e.to_string())?;
            index
                .get_path(relative, 0)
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
    if !safe_relative(relative) {
        return Err("Unsafe Git path".into());
    }
    if start_line >= MAX_PAGED_DIFF_LINES {
        return Err("Git diff paging safety limit reached".into());
    }
    let repo = git2::Repository::discover(workspace).map_err(|e| e.to_string())?;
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
    if !safe_relative(relative) {
        return Err("Unsafe Git path".into());
    }
    if start_line >= MAX_PAGED_DIFF_LINES {
        return Err("Git diff paging safety limit reached".into());
    }
    if area == GitChangeArea::Conflicts {
        return Err("Resolve the Git conflict before opening a file diff".into());
    }
    let repo = git2::Repository::discover(workspace).map_err(|error| error.to_string())?;
    read_repository_file_diff_page_for_area(&repo, relative, area, start_line)
}

/// Reopen the selected nested worktree for every page; never fall back to
/// the parent repository when the nested Git metadata disappears.
pub fn read_scoped_file_diff_page(
    scope: &GitSourceControlScope,
    relative: &Path,
    area: GitChangeArea,
    start_line: usize,
) -> Result<GitPatchPage, String> {
    if !safe_relative(relative) || start_line >= MAX_PAGED_DIFF_LINES || area == GitChangeArea::Conflicts {
        return Err("Invalid scoped Git page target".into());
    }
    let repo = scope.open_repository()?;
    read_repository_file_diff_page_for_area(&repo, relative, area, start_line)
}

fn read_repository_file_diff_page_for_area(
    repo: &git2::Repository,
    relative: &Path,
    area: GitChangeArea,
    start_line: usize,
) -> Result<GitPatchPage, String> {
    use git2::Status;
    let status = repo
        .status_file(relative)
        .map_err(|error| error.to_string())?;
    let valid = match area {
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
    let patch = match area {
        GitChangeArea::Staged => {
            let tree = repo.head().ok().and_then(|head| head.peel_to_tree().ok());
            repo.diff_tree_to_index(tree.as_ref(), None, Some(&mut opts))
        }
        GitChangeArea::Changes => repo.diff_index_to_workdir(None, Some(&mut opts)),
        GitChangeArea::Untracked | GitChangeArea::Conflicts => unreachable!(),
    }
    .map_err(|error| error.to_string())?;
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
mod tests {
    use super::*;

    #[test]
    fn scoped_selection_ranges_and_exact_batch_validation() {
        let row = |path: &str, area| GitChangeRow { relative: path.into(), area, label: "M" };
        let rows = vec![
            row("same.txt", GitChangeArea::Staged),
            row("a.txt", GitChangeArea::Changes),
            row("same.txt", GitChangeArea::Changes),
            row("c.txt", GitChangeArea::Changes),
            row("new.txt", GitChangeArea::Untracked),
        ];
        let mut selection = ScopedChangeSelection::default();
        assert!(selection.select(rows[1].clone(), &rows, false, false));
        assert!(selection.select(rows[3].clone(), &rows, false, true));
        assert_eq!(selection.eligible(&rows, true), rows[1..4]);
        assert!(selection.select(rows[0].clone(), &rows, true, false));
        assert_eq!(selection.eligible(&rows, false), vec![rows[0].clone()]);
        assert!(selection.select(rows[2].clone(), &rows, true, false));
        let staged = selection.eligible(&rows, true);
        assert_eq!(staged, vec![rows[1].clone(), rows[3].clone()]);
        assert_eq!(reviewed_scoped_batch_paths(&rows, &rows, &staged, true).unwrap(), vec![PathBuf::from("a.txt"), PathBuf::from("c.txt")]);
        assert!(reviewed_scoped_batch_paths(&rows, &rows[..3], &staged, true).is_err());
        assert!(reviewed_scoped_batch_paths(&rows, &rows, &staged, false).is_err());
        assert!(reviewed_scoped_batch_paths(&rows, &rows, &[rows[1].clone(), rows[1].clone()], true).is_err());
        let stale = row("not-visible.txt", GitChangeArea::Changes);
        assert!(!selection.select(stale, &rows, false, false));
        selection.clear();
        assert!(selection.eligible(&rows, true).is_empty());
    }

    #[test]
    fn scoped_filter_preserves_full_status_and_invalidates_old_selection_and_actions() {
        use git2::Status;
        let change = |path: &str, status| GitChange { relative: path.into(), label: "M", status };
        let snapshot = GitSnapshot {
            branch: "main".into(), upstream: None, upstream_configured: false,
            has_stashes: false, has_head_commit: true,
            changed_files: vec![
                change("Src/Alpha.rs", Status::WT_MODIFIED),
                change("Src/文件.rs", Status::WT_MODIFIED | Status::INDEX_MODIFIED),
                change("test/other.rs", Status::WT_MODIFIED),
                change("notes.txt", Status::WT_NEW),
                change("hidden-conflict.txt", Status::CONFLICTED),
            ],
            truncated: false, repository_root: PathBuf::from("child"),
        };
        let mut filter = ScopedChangeFilter::default();
        let mut selection = ScopedChangeSelection::default();
        let all = filter.rows(&snapshot);
        let revision = filter.revision();
        let other = all.iter().find(|r| r.relative == Path::new("test/other.rs")).unwrap().clone();
        assert!(selection.select(other.clone(), &all, false, false));
        assert!(!filter.update(String::new(), &mut selection));
        assert!(selection.contains(&other));
        assert!(filter.update(" sRc/ ".into(), &mut selection));
        let filtered = filter.rows(&snapshot);
        assert_eq!(filtered.len(), 3);
        assert!(filtered.iter().all(|row| row.relative.starts_with("Src")));
        assert!(!selection.contains(&other));
        assert!(!filter.contains(&snapshot, &other, filter.revision()));
        let matching: Vec<_> = filtered.iter().filter(|row| row.area == GitChangeArea::Changes).cloned().collect();
        assert!(filter.group_is_current(&snapshot, GitChangeArea::Changes, &matching, filter.revision()));
        assert!(!filter.group_is_current(&snapshot, GitChangeArea::Changes, &matching, revision));
        assert!(selection.select(matching[0].clone(), &filtered, false, false));
        assert!(selection.select(matching[1].clone(), &filtered, false, true));
        assert_eq!(selection.eligible(&filtered, true), matching);
        let prior = filter.revision();
        assert!(filter.update("文件".into(), &mut selection));
        assert_eq!(filter.rows(&snapshot).len(), 2);
        assert!(!filter.group_is_current(&snapshot, GitChangeArea::Changes, &matching, prior));
        assert!(selection.eligible(&filter.rows(&snapshot), true).is_empty());
        assert!(filter.update("nothing matches".into(), &mut selection));
        assert!(filter.rows(&snapshot).is_empty());
        assert_eq!(snapshot.visible_rows(""), all);
        assert!(all.iter().any(|row| row.area == GitChangeArea::Conflicts));
        assert!(all.iter().any(|row| row.area == GitChangeArea::Staged));
        assert!(filter.update(String::new(), &mut selection));
        assert_eq!(filter.rows(&snapshot), all);
        let mut truncated = snapshot.clone();
        truncated.truncated = true;
        let group: Vec<_> = all.iter().filter(|r| r.area == GitChangeArea::Changes).cloned().collect();
        assert!(!filter.group_is_current(&truncated, GitChangeArea::Changes, &group, filter.revision()));
    }

    #[test]
    fn source_control_scope_reads_and_stages_only_the_selected_repository() {
        let temp = tempfile::tempdir().unwrap();
        let parent = git2::Repository::init(temp.path()).unwrap();
        let root = dunce::canonicalize(temp.path()).unwrap();
        let nested = root.join("packages/child");
        fs::create_dir_all(&nested).unwrap();
        let child = git2::Repository::init(&nested).unwrap();
        for (repo, path, branch) in [(&parent, root.as_path(), "parent-only"), (&child, nested.as_path(), "child-only")] {
            fs::write(path.join("same.txt"), "base\n").unwrap();
            let mut index = repo.index().unwrap();
            index.add_path(Path::new("same.txt")).unwrap();
            index.write().unwrap();
            let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
            let sig = git2::Signature::now("Test", "test@example.invalid").unwrap();
            let oid = repo.commit(Some("HEAD"), &sig, &sig, "base", &tree, &[]).unwrap();
            repo.branch(branch, &repo.find_commit(oid).unwrap(), false).unwrap();
            fs::write(path.join("same.txt"), branch).unwrap();
        }
        let scope = GitSourceControlScope::new(&root, Some(Path::new("packages/child"))).unwrap();
        let snapshot = GitSnapshot::load_scoped(&scope).unwrap();
        assert_eq!(snapshot.repository_root, nested);
        assert!(snapshot.visible_rows("").iter().any(|row| row.relative == Path::new("same.txt")));
        let branches = scope.local_branch_names().unwrap();
        assert!(branches.contains(&"child-only".to_owned()));
        assert!(!branches.contains(&"parent-only".to_owned()));
        assert_eq!(scope.to_workspace_relative(Path::new("deleted.txt")), Some(PathBuf::from("packages/child/deleted.txt")));
        assert_eq!(scope.to_source_relative(Path::new("packages/child/deleted.txt")), Some(PathBuf::from("deleted.txt")));
        assert_eq!(scope.to_source_relative(Path::new("packages/child")), Some(PathBuf::new()));
        assert!(scope.to_source_relative(Path::new("packages/child-other/same.txt")).is_none());
        assert!(scope.to_workspace_relative(Path::new("../same.txt")).is_none());
        assert!(scope.to_source_relative(Path::new("packages/child/../same.txt")).is_none());
        let writer = crate::git_actions::GitActions::open_scoped(&scope).unwrap();
        let patch = read_scoped_file_diff(&scope, Path::new("same.txt"), GitChangeArea::Changes).unwrap();
        assert!(patch.contains("child-only"));
        assert!(!patch.contains("parent-only"));
        writer.stage_file(Path::new("same.txt")).unwrap();
        assert!(child.status_file(Path::new("same.txt")).unwrap().contains(git2::Status::INDEX_MODIFIED));
        assert!(!parent.status_file(Path::new("same.txt")).unwrap().contains(git2::Status::INDEX_MODIFIED));
        assert!(parent.status_file(Path::new("same.txt")).unwrap().contains(git2::Status::WT_MODIFIED));
        let staged = read_scoped_file_diff(&scope, Path::new("same.txt"), GitChangeArea::Staged).unwrap();
        assert!(staged.contains("child-only"));
        writer.unstage_file(Path::new("same.txt")).unwrap();
        assert!(!child.status_file(Path::new("same.txt")).unwrap().contains(git2::Status::INDEX_MODIFIED));
        writer.stage_file(Path::new("same.txt")).unwrap();
        child.config().unwrap().set_str("user.name", "Test").unwrap();
        child.config().unwrap().set_str("user.email", "test@example.invalid").unwrap();
        let parent_head = parent.head().unwrap().target();
        let child_head = child.head().unwrap().target();
        writer.commit("scoped commit").unwrap();
        assert_ne!(child.head().unwrap().target(), child_head);
        assert_eq!(parent.head().unwrap().target(), parent_head);
    }

    #[test]
    fn scoped_paged_diff_and_originals_use_exact_area_and_child_repository() {
        let temp = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(temp.path()).unwrap();
        let child_root = root.join("nested");
        fs::create_dir_all(&child_root).unwrap();
        let parent = git2::Repository::init(&root).unwrap();
        let child = git2::Repository::init(&child_root).unwrap();
        let base = "child-head\n".repeat(1600);
        for (repo, directory, content) in [(&parent, &root, "parent-head\n".to_owned()), (&child, &child_root, base.clone())] {
            fs::write(directory.join("same.txt"), content).unwrap();
            let mut index = repo.index().unwrap();
            index.add_path(Path::new("same.txt")).unwrap();
            index.write().unwrap();
            let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
            let sig = git2::Signature::now("Fixture", "fixture@example.invalid").unwrap();
            repo.commit(Some("HEAD"), &sig, &sig, "base", &tree, &[]).unwrap();
        }
        fs::write(root.join("same.txt"), "parent dirty\n").unwrap();
        let staged = "child-index\n".repeat(1600);
        let working = "child-worktree\n".repeat(1600);
        fs::write(child_root.join("same.txt"), &staged).unwrap();
        let scope = GitSourceControlScope::new(&root, Some(Path::new("nested"))).unwrap();
        crate::git_actions::GitActions::open_scoped(&scope).unwrap().stage_file(Path::new("same.txt")).unwrap();
        fs::write(child_root.join("same.txt"), &working).unwrap();
        let parent_index = fs::read(parent.path().join("index")).unwrap();
        let child_index = fs::read(child.path().join("index")).unwrap();
        let path = Path::new("same.txt");
        let original = read_scoped_git_original_snapshot(&scope, path, GitChangeArea::Staged).unwrap();
        assert_eq!(original.relative, Path::new("nested/same.txt"));
        assert_eq!(original.content, base);
        let indexed = read_scoped_git_original_snapshot(&scope, path, GitChangeArea::Changes).unwrap();
        assert_eq!(indexed.relative, original.relative);
        assert_eq!(indexed.content, staged);
        assert_ne!(indexed.blob_oid, original.blob_oid);
        for (area, expected, unexpected) in [
            (GitChangeArea::Staged, "+child-index", "+child-worktree"),
            (GitChangeArea::Changes, "+child-worktree", "-child-head"),
        ] {
            let mut start = 0;
            let mut pages = 0;
            let mut saw_expected = false;
            loop {
                let page = read_scoped_file_diff_page(&scope, path, area, start).unwrap();
                assert_eq!(page.start_line, start);
                assert!(page.text.len() <= MAX_PATCH_BYTES + 128);
                assert!(!page.text.contains("parent dirty"));
                assert!(!page.text.contains(unexpected));
                saw_expected |= page.text.contains(expected);
                pages += 1;
                match page.next_line {
                    Some(next) => { assert!(next > start && pages < 32); start = next; }
                    None => break,
                }
            }
            assert!(saw_expected && pages > 1);
        }
        fs::write(child_root.join("new.txt"), "new child file\n").unwrap();
        let new_file = Path::new("new.txt");
        let page = read_scoped_file_diff_page(&scope, new_file, GitChangeArea::Untracked, 0).unwrap();
        assert!(page.text.contains("new child file") && page.next_line.is_none());
        let parent_head = parent.head().unwrap().target();
        let child_head = child.head().unwrap().target();
        let all = read_scoped_all_changes_diff(&scope).unwrap();
        assert!(all.text.contains("# STAGED CHANGES · same.txt"));
        assert!(all.text.contains("# CHANGES · same.txt"));
        assert!(all.text.contains("# UNTRACKED · new.txt"));
        // This fixture's removed lines alone exceed the per-file budget.
        // Verify the two different bases rather than expecting later adds.
        assert!(all.text.contains("-child-head"));
        assert!(all.text.contains("-child-index"));
        assert!(all.text.contains("new child file"));
        assert!(!all.text.contains("parent dirty"));
        assert!(!all.text.contains("parent-head"));
        assert!(all.text.contains("file preview limited"));
        assert!(all.text.len() <= MAX_ALL_CHANGES_BYTES + 200);
        assert!(all.next_line.is_none());
        assert_eq!(parent.head().unwrap().target(), parent_head);
        assert_eq!(child.head().unwrap().target(), child_head);
        assert!(read_scoped_git_original_snapshot(&scope, new_file, GitChangeArea::Untracked).is_err());
        assert!(read_scoped_file_diff_page(&scope, new_file, GitChangeArea::Untracked, 1).is_err());
        assert!(read_scoped_file_diff_page(&scope, path, GitChangeArea::Conflicts, 0).is_err());
        assert!(read_scoped_file_diff_page(&scope, Path::new("../same.txt"), GitChangeArea::Changes, 0).is_err());
        assert_eq!(fs::read(parent.path().join("index")).unwrap(), parent_index);
        assert_eq!(fs::read(child.path().join("index")).unwrap(), child_index);
        assert_eq!(fs::read_to_string(child_root.join("same.txt")).unwrap(), working);
        drop(child);
        fs::rename(child_root.join(".git"), child_root.join(".retired-git")).unwrap();
        assert!(read_scoped_all_changes_diff(&scope).is_err(),
            "a missing nested repository must never show the enclosing repository's patches");
        assert!(read_scoped_file_diff_page(&scope, path, GitChangeArea::Changes, 0).is_err());
        assert!(read_scoped_git_original_snapshot(&scope, path, GitChangeArea::Staged).is_err());
    }

    #[test]
    fn scoped_batch_stage_unstage_preserves_parent_index_and_worktree() {
        let temp = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(temp.path()).unwrap();
        let parent = git2::Repository::init(&root).unwrap();
        let nested = root.join("packages/child");
        fs::create_dir_all(&nested).unwrap();
        let child = git2::Repository::init(&nested).unwrap();
        for (repo, path) in [(&parent, root.as_path()), (&child, nested.as_path())] {
            for name in ["same.txt", "deleted.txt", "untouched.txt"] {
                fs::write(path.join(name), "base").unwrap();
            }
            let mut index = repo.index().unwrap();
            for name in ["same.txt", "deleted.txt", "untouched.txt"] { index.add_path(Path::new(name)).unwrap(); }
            index.write().unwrap();
            let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
            let sig = git2::Signature::now("Test", "test@example.invalid").unwrap();
            repo.commit(Some("HEAD"), &sig, &sig, "base", &tree, &[]).unwrap();
        }
        fs::write(root.join("same.txt"), "parent dirty").unwrap();
        fs::write(nested.join("same.txt"), "child dirty").unwrap();
        fs::remove_file(nested.join("deleted.txt")).unwrap();
        fs::write(nested.join("new.txt"), "new").unwrap();
        fs::write(nested.join("untouched.txt"), "not selected").unwrap();
        let parent_index = fs::read(parent.path().join("index")).unwrap();
        let scope = GitSourceControlScope::new(&root, Some(Path::new("packages/child"))).unwrap();
        let reviewed = GitSnapshot::load_scoped(&scope).unwrap().visible_rows("");
        let selected = reviewed.iter().filter(|row| row.area.can_stage() && row.relative != Path::new("untouched.txt")).cloned().collect::<Vec<_>>();
        assert_eq!(selected.len(), 3);
        let live = GitSnapshot::load_scoped(&scope).unwrap().visible_rows("");
        let writer = crate::git_actions::GitActions::open_scoped(&scope).unwrap();
        let paths = reviewed_scoped_batch_paths(&reviewed, &live, &selected, true).unwrap();
        assert_eq!(writer.stage_files(&paths).unwrap(), 3);
        let staged = GitSnapshot::load_scoped(&scope).unwrap().visible_rows("");
        assert_eq!(staged.iter().filter(|r| r.area.can_unstage()).count(), 3);
        assert!(staged.iter().any(|r| r.relative == Path::new("untouched.txt") && r.area == GitChangeArea::Changes));
        assert!(reviewed_scoped_batch_paths(&reviewed, &staged, &selected, true).is_err());
        let unstage = staged.iter().filter(|r| r.area.can_unstage()).cloned().collect::<Vec<_>>();
        assert_eq!(writer.unstage_files(&reviewed_scoped_batch_paths(&staged, &staged, &unstage, false).unwrap()).unwrap(), 3);
        let after = GitSnapshot::load_scoped(&scope).unwrap().visible_rows("");
        assert!(!after.iter().any(|r| r.area.can_unstage()));
        assert_eq!(after, reviewed);
        assert_eq!(fs::read(parent.path().join("index")).unwrap(), parent_index);
        assert_eq!(fs::read_to_string(root.join("same.txt")).unwrap(), "parent dirty");
        assert_eq!(fs::read_to_string(nested.join("same.txt")).unwrap(), "child dirty");
        assert_eq!(fs::read_to_string(nested.join("new.txt")).unwrap(), "new");
        assert!(!nested.join("deleted.txt").exists());
    }

    #[test]
    fn source_control_scope_switches_only_reviewed_clean_child_branches() {
        let temp = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(temp.path()).unwrap();
        let parent = git2::Repository::init(&root).unwrap();
        let child_path = root.join("nested");
        fs::create_dir(&child_path).unwrap();
        let child = git2::Repository::init(&child_path).unwrap();
        for (repo, path, content) in [(&parent, root.as_path(), "parent"), (&child, child_path.as_path(), "child")] {
            fs::write(path.join("same.txt"), content).unwrap();
            let mut index = repo.index().unwrap();
            index.add_path(Path::new("same.txt")).unwrap();
            index.write().unwrap();
            let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
            let sig = git2::Signature::now("Test", "test@example.invalid").unwrap();
            let base = repo.commit(Some("HEAD"), &sig, &sig, "base", &tree, &[]).unwrap();
            repo.branch("shared-topic", &repo.find_commit(base).unwrap(), false).unwrap();
        }
        let scope = GitSourceControlScope::new(&root, Some(Path::new("nested"))).unwrap();
        let target = scope.local_branch_targets().unwrap().into_iter().find(|b| b.name == "shared-topic").unwrap();
        let parent_head = parent.head().unwrap().target();
        let parent_branch = parent.head().unwrap().shorthand().unwrap().to_owned();
        let child_branch = child.head().unwrap().shorthand().unwrap().to_owned();
        let writer = crate::git_actions::GitActions::open_scoped(&scope).unwrap();
        // A parent branch with the same name is not a valid child target.
        let wrong_oid = parent.find_branch("shared-topic", git2::BranchType::Local).unwrap().get().target().unwrap().to_string();
        assert_ne!(wrong_oid, target.oid);
        assert!(writer.switch_reviewed_branch(&target.name, &wrong_oid).is_err());
        fs::write(child_path.join("same.txt"), "dirty").unwrap();
        assert!(writer.switch_reviewed_branch(&target.name, &target.oid).is_err());
        assert_eq!(child.head().unwrap().shorthand().unwrap(), child_branch.as_str());
        fs::write(child_path.join("same.txt"), "child").unwrap();
        let manager = crate::worktree_manager::WorktreeManager::discover(&child_path).unwrap();
        let linked = manager.create_existing(&target.name).unwrap();
        let refused = writer.switch_reviewed_branch(&target.name, &target.oid);
        manager.remove(&linked, true).unwrap();
        assert!(refused.unwrap_err().contains("another worktree"));
        writer.switch_reviewed_branch(&target.name, &target.oid).unwrap();
        assert_eq!(child.head().unwrap().shorthand().unwrap(), target.name.as_str());
        assert_eq!(parent.head().unwrap().target(), parent_head);
        assert_eq!(parent.head().unwrap().shorthand().unwrap(), parent_branch.as_str());
        assert_eq!(fs::read_to_string(root.join("same.txt")).unwrap(), "parent");
        assert_eq!(fs::read_to_string(child_path.join("same.txt")).unwrap(), "child");
    }

    #[test]
    fn source_control_scope_rejects_parent_fallback_and_stale_nested_root() {
        let temp = tempfile::tempdir().unwrap();
        let parent = git2::Repository::init(temp.path()).unwrap();
        let root = dunce::canonicalize(temp.path()).unwrap();
        fs::create_dir_all(root.join("ordinary")).unwrap();
        assert!(GitSourceControlScope::new(&root, Some(Path::new("ordinary"))).is_err());
        assert!(GitSourceControlScope::new(&root, Some(Path::new("../outside"))).is_err());
        assert!(GitSourceControlScope::new(&root, Some(Path::new(""))).is_err());
        assert_eq!(GitSourceControlScope::new(&root, None).unwrap().repository_root(), root);
        let nested = root.join("nested");
        fs::create_dir(&nested).unwrap();
        drop(git2::Repository::init(&nested).unwrap());
        let scope = GitSourceControlScope::new(&root, Some(Path::new("nested"))).unwrap();
        drop(parent);
        fs::rename(nested.join(".git"), nested.join(".git-saved")).unwrap();
        assert!(GitSnapshot::load_scoped(&scope).is_err());
        assert!(scope.local_branch_names().is_err());
        assert!(read_scoped_file_diff(&scope, Path::new("same.txt"), GitChangeArea::Changes).is_err());
        assert!(crate::git_actions::GitActions::open_scoped(&scope).is_err());
    }

    #[test]
    fn deleted_file_history_filter_is_lexical_and_cannot_escape_workspace() {
        // Deleted files no longer exist on disk, but their Git history is valid.
        assert_eq!(
            git_history_file_filter(Path::new("docs/deleted file.md")).unwrap(),
            "docs/deleted file.md"
        );
        assert!(git_history_file_filter(Path::new("../outside.txt")).is_err());
        assert!(git_history_file_filter(Path::new("docs/../outside.txt")).is_err());
        assert!(git_history_file_filter(Path::new("./file.txt")).is_err());
        assert!(git_history_file_filter(Path::new("")).is_err());
        assert!(git_history_file_filter(Path::new("/outside.txt")).is_err());
    }

    #[test]
    fn refresh_gate_queues_manual_refresh_and_coalesces_many_requests() {
        let mut gate = GitRefreshGate::default();
        assert!(gate.request());
        assert!(!gate.request());
        assert!(!gate.request());
        assert!(gate.complete(), "one extra refresh must run");
        assert!(gate.active(), "work must stay marked active");
        assert!(!gate.complete());
        assert!(!gate.active());
        assert!(gate.request(), "refresh remains available after completion");
        gate.reset();
        assert!(!gate.active());
        assert!(gate.request(), "a new worktree starts a fresh refresh");
    }

    #[test]
    fn staged_and_working_changes_are_distinct_and_filterable() {
        let temp = tempfile::tempdir().unwrap();
        let repo = git2::Repository::init(temp.path()).unwrap();
        fs::write(temp.path().join("shared.txt"), "base\n").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(Path::new("shared.txt")).unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let signature = git2::Signature::now("Test", "test@example.invalid").unwrap();
        repo.commit(Some("HEAD"), &signature, &signature, "base", &tree, &[])
            .unwrap();
        drop(tree);
        fs::write(temp.path().join("shared.txt"), "staged\n").unwrap();
        index.add_path(Path::new("shared.txt")).unwrap();
        index.write().unwrap();
        drop(index);
        fs::write(temp.path().join("shared.txt"), "working\n").unwrap();
        fs::write(temp.path().join("new.txt"), "untracked\n").unwrap();
        let snapshot = GitSnapshot::load(temp.path()).unwrap();
        let rows = snapshot.visible_rows("");
        assert_eq!(rows.len(), 3);
        assert!(rows
            .iter()
            .any(|r| r.area == GitChangeArea::Staged && r.relative == Path::new("shared.txt")));
        assert!(rows
            .iter()
            .any(|r| r.area == GitChangeArea::Changes && r.relative == Path::new("shared.txt")));
        assert!(rows
            .iter()
            .any(|r| r.area == GitChangeArea::Untracked && r.relative == Path::new("new.txt")));
        assert_eq!(snapshot.visible_rows("SHARED").len(), 2);
        assert!(snapshot.visible_rows("nonexistent").is_empty());
    }

    #[test]
    fn immutable_original_snapshots_keep_exact_head_and_index_content() {
        let dir = tempfile::tempdir().unwrap();
        let repo = git2::Repository::init(dir.path()).unwrap();
        repo.config()
            .unwrap()
            .set_bool("core.autocrlf", false)
            .unwrap();
        fs::write(dir.path().join("same.txt"), "committed\n").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(Path::new("same.txt")).unwrap();
        let sig = git2::Signature::now("Test", "test@example.invalid").unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        repo.commit(Some("HEAD"), &sig, &sig, "initial", &tree, &[])
            .unwrap();
        drop(tree);
        fs::write(dir.path().join("same.txt"), "staged\n").unwrap();
        index.add_path(Path::new("same.txt")).unwrap();
        index.write().unwrap();
        drop(index);
        fs::write(dir.path().join("same.txt"), "working\n").unwrap();
        let head =
            read_git_original_snapshot(dir.path(), Path::new("same.txt"), GitChangeArea::Staged)
                .unwrap();
        let indexed =
            read_git_original_snapshot(dir.path(), Path::new("same.txt"), GitChangeArea::Changes)
                .unwrap();
        assert_eq!(head.content, "committed\n");
        assert_eq!(indexed.content, "staged\n");
        assert_ne!(head.blob_oid, indexed.blob_oid);
        assert!(head.title().contains("HEAD"));
        assert!(indexed.title().contains("INDEX"));
        assert_eq!(
            fs::read_to_string(dir.path().join("same.txt")).unwrap(),
            "working\n"
        );
        fs::write(dir.path().join("untracked.txt"), "untracked").unwrap();
        assert!(read_git_original_snapshot(
            dir.path(),
            Path::new("untracked.txt"),
            GitChangeArea::Untracked
        )
        .is_err());
        assert!(read_git_original_snapshot(
            dir.path(),
            Path::new("../escape"),
            GitChangeArea::Staged
        )
        .is_err());
    }

    #[test]
    fn area_aware_diff_and_original_preserve_staged_vs_unstaged() {
        let temp = tempfile::tempdir().unwrap();
        let repo = git2::Repository::init(temp.path()).unwrap();
        repo.config()
            .unwrap()
            .set_bool("core.autocrlf", false)
            .unwrap();
        fs::write(temp.path().join("shared.txt"), "head-only\n").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(Path::new("shared.txt")).unwrap();
        let signature = git2::Signature::now("Test", "test@example.invalid").unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        repo.commit(Some("HEAD"), &signature, &signature, "initial", &tree, &[])
            .unwrap();
        drop(tree);
        fs::write(temp.path().join("shared.txt"), "index-only\n").unwrap();
        index.add_path(Path::new("shared.txt")).unwrap();
        index.write().unwrap();
        drop(index);
        fs::write(temp.path().join("shared.txt"), "worktree-only\n").unwrap();
        fs::write(temp.path().join("untracked.txt"), "do not stage\n").unwrap();
        let path = Path::new("shared.txt");
        let staged = read_file_diff_for_area(temp.path(), path, GitChangeArea::Staged).unwrap();
        assert!(staged.contains("+index-only"), "{staged}");
        assert!(!staged.contains("worktree-only"), "{staged}");
        let changes = read_file_diff_for_area(temp.path(), path, GitChangeArea::Changes).unwrap();
        assert!(changes.contains("+worktree-only"), "{changes}");
        assert!(!changes.contains("head-only"), "{changes}");
        let head_original =
            read_git_original_for_area(temp.path(), path, GitChangeArea::Staged).unwrap();
        let index_original =
            read_git_original_for_area(temp.path(), path, GitChangeArea::Changes).unwrap();
        assert!(head_original.contains("head-only"));
        assert!(!head_original.contains("index-only"));
        assert!(index_original.contains("index-only"));
        assert!(!index_original.contains("worktree-only"));
        let untracked = read_file_diff_for_area(
            temp.path(),
            Path::new("untracked.txt"),
            GitChangeArea::Untracked,
        )
        .unwrap();
        assert!(untracked.contains("do not stage"));
        assert!(read_git_original_for_area(
            temp.path(),
            Path::new("untracked.txt"),
            GitChangeArea::Untracked
        )
        .unwrap()
        .contains("no Git original"));
        let row_count = GitSnapshot::load(temp.path())
            .unwrap()
            .visible_rows("")
            .len();
        assert_eq!(row_count, 3);
        assert_eq!(
            fs::read_to_string(temp.path().join("shared.txt")).unwrap(),
            "worktree-only\n"
        );
    }

    #[test]
    fn g02_exact_staged_and_worktree_pages_never_mix_for_one_file() {
        let temp = tempfile::tempdir().unwrap();
        let repo = git2::Repository::init(temp.path()).unwrap();
        repo.config()
            .unwrap()
            .set_bool("core.autocrlf", false)
            .unwrap();
        let relative = Path::new("dual.txt");
        let path = temp.path().join(relative);
        fs::write(&path, "head line\n").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(relative).unwrap();
        let sig = git2::Signature::now("Diff QA", "qa@example.invalid").unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        repo.commit(Some("HEAD"), &sig, &sig, "base", &tree, &[])
            .unwrap();
        drop(tree);
        fs::write(&path, "index line\n").unwrap();
        index.add_path(relative).unwrap();
        index.write().unwrap();
        drop(index);
        fs::write(&path, "worktree line\n").unwrap();
        let original_head = repo.head().unwrap().target();
        let index_blob = repo.index().unwrap().get_path(relative, 0).unwrap().id;
        let staged =
            read_file_diff_page_for_area(temp.path(), relative, GitChangeArea::Staged, 0).unwrap();
        let working =
            read_file_diff_page_for_area(temp.path(), relative, GitChangeArea::Changes, 0).unwrap();
        assert!(staged.text.contains("+index line"), "{staged:?}");
        assert!(!staged.text.contains("worktree line"), "{staged:?}");
        assert!(working.text.contains("+worktree line"), "{working:?}");
        assert!(!working.text.contains("+index line"), "{working:?}");
        assert_eq!(staged.next_line, None);
        assert_eq!(working.next_line, None);
        assert!(
            read_file_diff_page_for_area(temp.path(), relative, GitChangeArea::Untracked, 0)
                .is_err()
        );
        assert!(read_file_diff_page_for_area(
            temp.path(),
            Path::new("../dual.txt"),
            GitChangeArea::Staged,
            0
        )
        .is_err());
        assert_eq!(repo.head().unwrap().target(), original_head);
        assert_eq!(
            repo.index().unwrap().get_path(relative, 0).unwrap().id,
            index_blob
        );
        assert_eq!(fs::read_to_string(path).unwrap(), "worktree line\n");
    }
    #[test]
    fn area_aware_preview_rejects_stale_status_and_unsafe_paths() {
        let temp = tempfile::tempdir().unwrap();
        let repo = git2::Repository::init(temp.path()).unwrap();
        fs::write(temp.path().join("tracked.txt"), "base").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(Path::new("tracked.txt")).unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let sig = git2::Signature::now("Test", "test@example.invalid").unwrap();
        repo.commit(Some("HEAD"), &sig, &sig, "base", &tree, &[])
            .unwrap();
        index.write().unwrap();
        drop(tree);
        drop(index);
        assert!(read_file_diff_for_area(
            temp.path(),
            Path::new("tracked.txt"),
            GitChangeArea::Changes
        )
        .is_err());
        assert!(read_git_original_for_area(
            temp.path(),
            Path::new("tracked.txt"),
            GitChangeArea::Staged
        )
        .is_err());
        for path in ["../escape", "."] {
            assert!(
                read_file_diff_for_area(temp.path(), Path::new(path), GitChangeArea::Staged)
                    .is_err()
            );
            assert!(read_git_original_for_area(
                temp.path(),
                Path::new(path),
                GitChangeArea::Changes
            )
            .is_err());
        }
    }

    #[test]
    fn read_only_git_status_and_unified_diff_support_unicode_paths() {
        let temp = tempfile::tempdir().unwrap();
        let repo = git2::Repository::init(temp.path()).unwrap();
        fs::write(temp.path().join("existing.rs"), "before\n").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(Path::new("existing.rs")).unwrap();
        let tree_oid = index.write_tree().unwrap();
        index.write().unwrap();
        drop(index);
        let tree = repo.find_tree(tree_oid).unwrap();
        let signature = git2::Signature::now("Alera Test", "test@local.invalid").unwrap();
        repo.commit(Some("HEAD"), &signature, &signature, "fixture", &tree, &[])
            .unwrap();
        drop(tree);
        fs::write(temp.path().join("existing.rs"), "after\n").unwrap();
        fs::write(temp.path().join("中文檔案.txt"), "測試文字").unwrap();
        let snapshot = GitSnapshot::load(temp.path()).unwrap();
        assert_eq!(snapshot.changed_files.len(), 2);
        assert!(snapshot
            .changed_files
            .iter()
            .any(|x| x.relative == Path::new("中文檔案.txt")));
        let patch = read_file_diff(temp.path(), Path::new("existing.rs")).unwrap();
        assert!(
            patch.contains("+after"),
            "expected Git unified addition, got: {patch}"
        );
        assert!(read_file_diff(temp.path(), Path::new("中文檔案.txt"))
            .unwrap()
            .contains("測試文字"));
        assert!(read_file_diff(temp.path(), Path::new("../escape")).is_err());
    }

    #[test]
    fn staged_patch_preview_does_not_change_head_index_or_worktree_bytes() {
        let temp = tempfile::tempdir().unwrap();
        let repo = git2::Repository::init(temp.path()).unwrap();
        let relative = Path::new("example.rs");
        let file = temp.path().join(relative);
        fs::write(&file, "fn main() { println!(\"before\"); }\n").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(relative).unwrap();
        let base_tree_id = index.write_tree().unwrap();
        index.write().unwrap();
        let base_tree = repo.find_tree(base_tree_id).unwrap();
        let signature = git2::Signature::now("Alera QA", "test@local.invalid").unwrap();
        repo.commit(
            Some("HEAD"),
            &signature,
            &signature,
            "baseline",
            &base_tree,
            &[],
        )
        .unwrap();
        drop(base_tree);
        fs::write(&file, "fn main() { println!(\"staged\"); }\n").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(relative).unwrap();
        index.write().unwrap();
        let staged_id = index.get_path(relative, 0).unwrap().id;
        drop(index);

        let head_before = repo.head().unwrap().target().unwrap();
        let bytes_before = fs::read(&file).unwrap();
        let patch = read_file_diff(temp.path(), relative).unwrap();
        assert!(
            patch.contains("+fn main() { println!(\"staged\"); }"),
            "{patch}"
        );
        assert_eq!(repo.head().unwrap().target(), Some(head_before));
        assert_eq!(
            repo.index().unwrap().get_path(relative, 0).unwrap().id,
            staged_id
        );
        assert_eq!(fs::read(file).unwrap(), bytes_before);
    }

    #[test]
    fn untracked_large_patch_is_bounded_and_cannot_escape_workspace() {
        let temp = tempfile::tempdir().unwrap();
        git2::Repository::init(temp.path()).unwrap();
        let path = temp.path().join("large-untracked.txt");
        let text = "x".repeat(MAX_PATCH_BYTES + 2048);
        fs::write(&path, &text).unwrap();
        let message = read_file_diff(temp.path(), Path::new("large-untracked.txt")).unwrap();
        assert!(message.contains("too large"), "{message}");
        assert!(message.len() < MAX_PATCH_BYTES);
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
        assert!(read_file_diff(temp.path(), Path::new("../large-untracked.txt")).is_err());
        assert!(read_file_diff(temp.path(), &path).is_err());
    }

    #[test]
    fn untracked_file_at_exact_size_limit_does_not_overflow_paged_preview() {
        let temp = tempfile::tempdir().unwrap();
        git2::Repository::init(temp.path()).unwrap();
        let relative = Path::new("exactly-limit.txt");
        let path = temp.path().join(relative);
        let contents = "x".repeat(MAX_PATCH_BYTES);
        fs::write(&path, &contents).unwrap();
        let page = read_file_diff_page(temp.path(), relative, 0).unwrap();
        assert!(page.text.len() <= MAX_PATCH_BYTES + 64);
        assert!(
            page.text.contains("preview truncated"),
            "Untracked preview header must not silently exceed page limit"
        );
        assert!(page.next_line.is_none());
        assert_eq!(fs::read_to_string(path).unwrap(), contents);
    }

    #[test]
    fn oversized_tracked_ascii_patch_explicitly_reports_truncation_without_writes() {
        let temp = tempfile::tempdir().unwrap();
        let repo = git2::Repository::init(temp.path()).unwrap();
        let relative = Path::new("large-ascii.txt");
        let path = temp.path().join(relative);
        fs::write(&path, "baseline\n").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(relative).unwrap();
        let tree_oid = index.write_tree().unwrap();
        index.write().unwrap();
        drop(index);
        let tree = repo.find_tree(tree_oid).unwrap();
        let signature = git2::Signature::now("Alera QA", "test@local.invalid").unwrap();
        repo.commit(Some("HEAD"), &signature, &signature, "baseline", &tree, &[])
            .unwrap();
        drop(tree);
        let content = "plain ASCII content in a tracked change\n".repeat(3_000);
        fs::write(&path, &content).unwrap();
        let head_before = repo.head().unwrap().target();
        let index_before = repo.index().unwrap().get_path(relative, 0).unwrap().id;

        let preview = read_file_diff(temp.path(), relative).unwrap();
        assert!(preview.starts_with("diff --git "), "{preview:?}");
        assert!(
            preview.ends_with("\n… diff preview truncated"),
            "A partial tracked patch must carry a visible truncation warning"
        );
        assert!(preview.len() <= MAX_PATCH_BYTES + 64);
        assert!(preview.is_char_boundary(preview.len()));
        assert_eq!(fs::read_to_string(path).unwrap(), content);
        assert_eq!(repo.head().unwrap().target(), head_before);
        assert_eq!(
            repo.index().unwrap().get_path(relative, 0).unwrap().id,
            index_before
        );
    }

    #[test]
    fn truncated_tracked_unicode_patch_stays_valid_utf8_and_bounded() {
        let temp = tempfile::tempdir().unwrap();
        let repo = git2::Repository::init(temp.path()).unwrap();
        let relative = Path::new("unicode.txt");
        let file = temp.path().join(relative);
        fs::write(&file, "original\n").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(relative).unwrap();
        let tree_id = index.write_tree().unwrap();
        index.write().unwrap();
        drop(index);
        let tree = repo.find_tree(tree_id).unwrap();
        let sig = git2::Signature::now("Alera QA", "test@local.invalid").unwrap();
        repo.commit(Some("HEAD"), &sig, &sig, "initial", &tree, &[])
            .unwrap();
        drop(tree);
        let content = "中文修改🙂\n".repeat(6_000);
        fs::write(&file, &content).unwrap();
        let patch = read_file_diff(temp.path(), relative).unwrap();
        assert!(patch.ends_with("\n… diff preview truncated"));
        assert!(patch.len() <= MAX_PATCH_BYTES + 64);
        assert!(patch.is_char_boundary(patch.len()));
        assert_eq!(fs::read_to_string(file).unwrap(), content);
    }

    #[test]
    fn large_tracked_patch_can_be_read_across_bounded_pages_without_git_writes() {
        let temp = tempfile::tempdir().unwrap();
        let repo = git2::Repository::init(temp.path()).unwrap();
        let relative = Path::new("pages.txt");
        let file = temp.path().join(relative);
        fs::write(&file, "original\n").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(relative).unwrap();
        let tree_id = index.write_tree().unwrap();
        index.write().unwrap();
        drop(index);
        let tree = repo.find_tree(tree_id).unwrap();
        let sig = git2::Signature::now("Alera Test", "test@local.invalid").unwrap();
        repo.commit(Some("HEAD"), &sig, &sig, "initial", &tree, &[])
            .unwrap();
        drop(tree);
        let modified = (0..2_500)
            .map(|index| format!("line-{index:04} 中文🙂 checked and safe\n"))
            .collect::<String>();
        fs::write(&file, &modified).unwrap();
        let head_before = repo.head().unwrap().target();
        let index_before = repo.index().unwrap().get_path(relative, 0).unwrap().id;

        let mut cursor = 0;
        let mut pages = 0;
        let mut seen_text = String::new();
        loop {
            let page = read_file_diff_page(temp.path(), relative, cursor).unwrap();
            assert_eq!(page.start_line, cursor);
            assert!(!page.clipped_long_line);
            assert!(!page.text.is_empty());
            assert!(page.text.len() <= MAX_PATCH_BYTES);
            seen_text.push_str(&page.text);
            pages += 1;
            assert!(pages < 16, "Pagination must always advance");
            match page.next_line {
                Some(next) => {
                    assert!(next > cursor, "The next cursor must make progress");
                    cursor = next;
                }
                None => break,
            }
        }
        assert!(pages >= 3, "Expected more than two bounded pages");
        assert!(seen_text.contains("line-0000 中文🙂"));
        assert!(seen_text.contains("line-2499 中文🙂"));
        let first_again = read_file_diff_page(temp.path(), relative, 0).unwrap();
        assert_eq!(first_again.start_line, 0);
        assert_eq!(first_again.text, seen_text[..first_again.text.len()]);
        assert_eq!(fs::read_to_string(file).unwrap(), modified);
        assert_eq!(repo.head().unwrap().target(), head_before);
        assert_eq!(
            repo.index().unwrap().get_path(relative, 0).unwrap().id,
            index_before
        );
        assert!(read_file_diff_page(temp.path(), Path::new("../escape"), 0).is_err());
        assert!(read_file_diff_page(temp.path(), relative, MAX_PAGED_DIFF_LINES).is_err());
        assert!(read_file_diff_page(temp.path(), relative, cursor + 99_000).is_err());
    }

    #[test]
    fn staged_only_patch_pages_without_changing_head_index_or_disk() {
        let temp = tempfile::tempdir().unwrap();
        let repo = git2::Repository::init(temp.path()).unwrap();
        let relative = Path::new("staged.rs");
        let path = temp.path().join(relative);
        fs::write(&path, "before\n").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(relative).unwrap();
        let tree_id = index.write_tree().unwrap();
        index.write().unwrap();
        drop(index);
        let tree = repo.find_tree(tree_id).unwrap();
        let sig = git2::Signature::now("Alera Test", "test@local.invalid").unwrap();
        repo.commit(Some("HEAD"), &sig, &sig, "initial", &tree, &[])
            .unwrap();
        drop(tree);
        let staged_text = (0..2_000)
            .map(|i| format!("let staged_line_{i:04} = true;\n"))
            .collect::<String>();
        fs::write(&path, &staged_text).unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(relative).unwrap();
        index.write().unwrap();
        drop(index);
        let head_before = repo.head().unwrap().target();
        let staged_oid = repo.index().unwrap().get_path(relative, 0).unwrap().id;
        let mut cursor = 0;
        let mut seen = String::new();
        let mut pages = 0;
        loop {
            let page = read_file_diff_page(temp.path(), relative, cursor).unwrap();
            seen.push_str(&page.text);
            pages += 1;
            assert!(pages < 12);
            if let Some(next) = page.next_line {
                assert!(next > cursor);
                cursor = next;
            } else {
                break;
            }
        }
        assert!(pages > 1);
        assert!(seen.contains("+let staged_line_0000 = true;"));
        assert!(seen.contains("+let staged_line_1999 = true;"));
        assert_eq!(repo.head().unwrap().target(), head_before);
        assert_eq!(
            repo.index().unwrap().get_path(relative, 0).unwrap().id,
            staged_oid
        );
        assert_eq!(fs::read_to_string(path).unwrap(), staged_text);
    }

    #[test]
    fn paged_preview_clips_oversized_single_line_with_explicit_warning() {
        let temp = tempfile::tempdir().unwrap();
        let repo = git2::Repository::init(temp.path()).unwrap();
        let relative = Path::new("long.txt");
        let file = temp.path().join(relative);
        fs::write(&file, "old\n").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(relative).unwrap();
        let tree_id = index.write_tree().unwrap();
        index.write().unwrap();
        drop(index);
        let tree = repo.find_tree(tree_id).unwrap();
        let sig = git2::Signature::now("Alera Test", "test@local.invalid").unwrap();
        repo.commit(Some("HEAD"), &sig, &sig, "initial", &tree, &[])
            .unwrap();
        drop(tree);
        let changed = format!("{}\nEND\n", "很長🙂".repeat(MAX_PATCH_BYTES));
        fs::write(&file, &changed).unwrap();
        let mut cursor = 0;
        let mut clipped = false;
        let mut found_end = false;
        for _ in 0..8 {
            let page = read_file_diff_page(temp.path(), relative, cursor).unwrap();
            clipped |= page.clipped_long_line && page.text.contains("was clipped");
            found_end |= page.text.contains("+END");
            if let Some(next) = page.next_line {
                assert!(next > cursor);
                cursor = next;
            } else {
                break;
            }
        }
        assert!(
            clipped,
            "A single oversized line must not be shown as complete"
        );
        assert!(found_end, "Later complete lines must remain accessible");
        assert_eq!(fs::read_to_string(file).unwrap(), changed);
    }
}
