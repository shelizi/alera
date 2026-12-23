use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

use alera_core::git as core_git;
use alera_core::git_cli::git_in_dir;
use git2::{
    build::CheckoutBuilder, BranchType, DiffOptions, ErrorCode, Index, IndexEntry, IndexTime,
    ObjectType, Oid, Repository, RepositoryState, Signature, StashApplyOptions, StashSaveOptions,
};

#[path = "git_ancestry_impl.rs"]
mod git_ancestry_impl;
#[path = "git_archive_ops.rs"]
pub mod git_archive_ops;
#[path = "git_branch.rs"]
pub mod git_branch;
#[path = "git_commit_ops.rs"]
pub mod git_commit_ops;
#[path = "git_commit_state_impl.rs"]
mod git_commit_state_impl;
#[path = "git_diff_impl.rs"]
mod git_diff_impl;
#[path = "git_intraline.rs"]
pub mod git_intraline;
pub use git_intraline::GitIntralineRange;
#[path = "git_diff_paths.rs"]
pub(in crate::api) mod git_diff_paths;
#[path = "git_head_helpers.rs"]
mod git_head_helpers;
#[path = "git_history_impl.rs"]
mod git_history_impl;
#[path = "git_hosted_review.rs"]
pub mod git_hosted_review;
#[path = "git_merge_ops.rs"]
pub mod git_merge_ops;
#[path = "git_range_impl.rs"]
mod git_range_impl;
#[path = "git_remote_ops.rs"]
pub mod git_remote_ops;
#[path = "git_tag_ops.rs"]
pub mod git_tag_ops;

#[cfg(test)]
use git_branch::{
    branch_exists, current_branch, is_valid_branch_name, list_branches, refresh_source_branch,
};
use git_commit_state_impl::{commit_parent_commits, current_head_commit, repository_has_conflicts};

pub struct GitWorktreeEntry {
    pub path: String,
    pub branch: String,
}

pub struct GitRemote {
    pub name: String,
    pub url: Option<String>,
}

pub struct GitRepositoryState {
    pub branch: String,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub has_conflicts: bool,
    pub head_message: Option<String>,
    pub merge_in_progress: bool,
    pub merge_message: Option<String>,
}

pub struct GitStashEntry {
    pub index: u32,
    pub reference: String,
    pub message: String,
    pub oid: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GitChangeArea {
    Untracked,
    Unstaged,
    Staged,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GitDiffWhitespaceMode {
    Normal,
    IgnoreEol,
    IgnoreChanges,
    IgnoreAll,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GitChangeStatus {
    Modified,
    Added,
    Deleted,
    Renamed,
    Copied,
    Untracked,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GitChangeTreeRowKind {
    Directory,
    File,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GitDiffLineKind {
    Addition,
    Deletion,
    Hunk,
    Header,
    Context,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitSubmoduleStatus {
    pub commit_changed: bool,
    pub tracked_changes: bool,
    pub untracked_changes: bool,
    pub inspectable: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitChangeEntry {
    pub path: String,
    pub old_path: Option<String>,
    pub area: GitChangeArea,
    pub status: GitChangeStatus,
    pub added: Option<u32>,
    pub removed: Option<u32>,
    pub is_binary: bool,
    pub is_large: bool,
    pub submodule: Option<GitSubmoduleStatus>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitChangeTreeRow {
    pub kind: GitChangeTreeRowKind,
    pub name: String,
    pub path: String,
    pub depth: u32,
    pub file_count: u32,
    /// Index into `GitStatusResult.entries` for file rows. Directory rows have
    /// no entry index, so no GitChangeEntry is duplicated across the bridge.
    pub entry_index: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitChangeGroup {
    pub area: GitChangeArea,
    /// Indices into `GitStatusResult.entries`, sorted by path for this area.
    /// Keeping references instead of cloned entries prevents status payloads
    /// from serializing every change a second time across FRB.
    pub entry_indices: Vec<u32>,
    /// Presentation-neutral directory/file projection using flat entry indices.
    pub tree_rows: Vec<GitChangeTreeRow>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitStatusResult {
    pub entries: Vec<GitChangeEntry>,
    pub groups: Vec<GitChangeGroup>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitDiffLine {
    pub text: String,
    pub kind: GitDiffLineKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GitDiffSideBySideRowKind {
    Passthrough,
    Pair,
}

/// Presentation-neutral side-by-side projection into `GitDiffFile.lines`.
/// Text remains stored only once in the flat line list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitDiffSideBySideRow {
    pub kind: GitDiffSideBySideRowKind,
    /// Header/hunk line index for passthrough rows.
    pub line_index: Option<u32>,
    pub left_line_index: Option<u32>,
    pub left_line_number: Option<u32>,
    pub right_line_index: Option<u32>,
    pub right_line_number: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GitDiffFullFileRowKind {
    ContextRange,
    Line,
}

/// Compact projection for read-only single-column full-file rendering.
/// Full-file text remains in the decoded blob and diff text remains in `lines`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitDiffFullFileRow {
    pub kind: GitDiffFullFileRowKind,
    pub start_index: Option<u32>,
    pub end_index: Option<u32>,
    pub full_line_index: Option<u32>,
    pub diff_line_index: Option<u32>,
    pub line_number: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GitDiffFullFileSideBySideRowKind {
    ContextRange,
    Pair,
}

/// Compact alignment plan for read-only full-file side-by-side rendering.
/// Full-file text stays in the separately decoded old/new blobs; this plan only
/// carries line indices and fallback diff-line indices.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitDiffFullFileSideBySideRow {
    pub kind: GitDiffFullFileSideBySideRowKind,
    pub old_start_index: Option<u32>,
    pub old_end_index: Option<u32>,
    pub new_start_index: Option<u32>,
    pub new_end_index: Option<u32>,
    pub left_diff_line_index: Option<u32>,
    pub right_diff_line_index: Option<u32>,
}

pub struct GitDiffFile {
    pub intraline_ranges: Vec<Vec<GitIntralineRange>>,
    pub path: String,
    pub old_path: Option<String>,
    pub area: GitChangeArea,
    pub status: GitChangeStatus,
    pub lines: Vec<GitDiffLine>,
    /// Native alignment projection for diff-only side-by-side rendering.
    pub side_by_side_rows: Vec<GitDiffSideBySideRow>,
    /// Compact native projection for read-only single-column full-file rendering.
    pub full_file_rows: Vec<GitDiffFullFileRow>,
    /// Compact native alignment plan for read-only full-file side-by-side rendering.
    pub full_file_side_by_side_rows: Vec<GitDiffFullFileSideBySideRow>,
    pub added: Option<u32>,
    pub removed: Option<u32>,
    pub is_binary: bool,
    pub is_large: bool,
    pub is_gitlink: bool,
    pub truncated: bool,
    pub line_preview_truncated: bool,
}

pub struct GitDiffResult {
    pub files: Vec<GitDiffFile>,
    pub truncated: bool,
}

/// One bounded page of a combined working-tree diff.
pub struct GitDiffPage {
    pub files: Vec<GitDiffFile>,
    pub truncated: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitFileRevision {
    pub oid: String,
    pub short_oid: String,
    pub subject: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GitHistoryRefCategory {
    Branches,
    RemoteBranches,
    Tags,
    Commits,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitHistoryItemRef {
    pub id: String,
    pub name: String,
    pub revision: Option<String>,
    pub category: Option<GitHistoryRefCategory>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitHistoryItem {
    pub id: String,
    pub parent_ids: Vec<String>,
    pub subject: String,
    pub message: String,
    pub display_id: Option<String>,
    pub author: Option<String>,
    pub author_email: Option<String>,
    pub timestamp: Option<i64>,
    pub references: Vec<GitHistoryItemRef>,
}

pub struct GitHistoryResult {
    pub items: Vec<GitHistoryItem>,
    pub current_ref: Option<GitHistoryItemRef>,
    pub remote_ref: Option<GitHistoryItemRef>,
    pub base_ref: Option<GitHistoryItemRef>,
    pub merge_base: Option<String>,
    pub has_incoming_changes: bool,
    pub has_outgoing_changes: bool,
    pub has_more: bool,
    pub limit: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GitCommitCompareStatus {
    Ready,
    InvalidCommit,
    Error,
}

pub struct GitCommitChangeEntry {
    pub path: String,
    pub old_path: Option<String>,
    pub status: GitChangeStatus,
    pub added: Option<u32>,
    pub removed: Option<u32>,
}

pub struct GitCommitCompareSummary {
    pub commit_oid: String,
    pub parent_oid: Option<String>,
    pub compare_ref: String,
    pub base_ref: String,
    pub changed_files: u32,
    pub status: GitCommitCompareStatus,
    pub error_message: Option<String>,
}

pub struct GitCommitCompareResult {
    pub summary: GitCommitCompareSummary,
    pub entries: Vec<GitCommitChangeEntry>,
}

/// One commit on the range from merge-base(base, HEAD) to HEAD.
pub struct GitRangeCommit {
    pub oid: String,
    pub subject: String,
    pub message: String,
}

/// One file changed between merge-base(base, HEAD) and HEAD.
pub struct GitRangeFile {
    pub path: String,
    pub status: GitChangeStatus,
    pub added: Option<u32>,
    pub removed: Option<u32>,
}

/// Tree-to-tree range summary used for AI pull-request prompts.
pub struct GitRangeContext {
    pub base_ref: String,
    pub head_oid: String,
    pub head_branch: Option<String>,
    pub merge_base: Option<String>,
    pub commits: Vec<GitRangeCommit>,
    pub files: Vec<GitRangeFile>,
    pub patch: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitErrorKind {
    NotARepository,
    AccessDenied,
    BranchNotFound,
    BranchAlreadyExists,
    InvalidBranchName,
    WorktreeAlreadyExists,
    WorktreeNotFound,
    CloneFailed,
    GitCli,
    DetachedHead,
    NoUpstream,
    RemoteNotFound,
    NothingToCommit,
    Conflict,
    WorkspaceScope,
    MissingIdentity,
    Internal,
}

#[derive(Debug)]
pub struct GitError {
    pub kind: GitErrorKind,
    pub context: String,
}

impl GitError {
    fn new(kind: GitErrorKind, context: impl Into<String>) -> Self {
        Self {
            kind,
            context: context.into(),
        }
    }

    pub(in crate::api) fn from_git2(error: git2::Error) -> Self {
        let message = error.message().to_string();
        let lowered = message.to_lowercase();
        let kind = if lowered.contains("permission denied")
            || lowered.contains("operation not permitted")
        {
            GitErrorKind::AccessDenied
        } else {
            GitErrorKind::Internal
        };
        Self::new(kind, message)
    }

    fn from_io(error: std::io::Error) -> Self {
        let message = error.to_string();
        let lowered = message.to_lowercase();
        let kind = if lowered.contains("permission denied")
            || lowered.contains("operation not permitted")
        {
            GitErrorKind::AccessDenied
        } else {
            GitErrorKind::Internal
        };
        Self::new(kind, message)
    }
}

impl From<core_git::GitError> for GitError {
    fn from(error: core_git::GitError) -> Self {
        let kind = match error.kind {
            core_git::GitErrorKind::NotARepository => GitErrorKind::NotARepository,
            core_git::GitErrorKind::AccessDenied => GitErrorKind::AccessDenied,
            core_git::GitErrorKind::BranchNotFound => GitErrorKind::BranchNotFound,
            core_git::GitErrorKind::BranchAlreadyExists => GitErrorKind::BranchAlreadyExists,
            core_git::GitErrorKind::InvalidBranchName => GitErrorKind::InvalidBranchName,
            core_git::GitErrorKind::WorktreeAlreadyExists => GitErrorKind::WorktreeAlreadyExists,
            core_git::GitErrorKind::WorktreeNotFound => GitErrorKind::WorktreeNotFound,
            core_git::GitErrorKind::GitCli => GitErrorKind::GitCli,
            core_git::GitErrorKind::DetachedHead => GitErrorKind::DetachedHead,
            core_git::GitErrorKind::Conflict => GitErrorKind::Conflict,
            core_git::GitErrorKind::RemoteNotFound => GitErrorKind::RemoteNotFound,
            core_git::GitErrorKind::Internal => GitErrorKind::Internal,
        };
        GitError::new(kind, error.context)
    }
}

pub(in crate::api) fn open_repo(path: &str) -> Result<Repository, GitError> {
    // `discover` (rather than `open`) so operations work when `path` is a
    // subdirectory of the work tree, matching `is_git_repository` and the
    // behaviour of `git -C <path> ...`.
    Repository::discover(path).map_err(|error| match error.code() {
        ErrorCode::NotFound => GitError::new(GitErrorKind::NotARepository, path),
        _ => GitError::from_git2(error),
    })
}

use git_head_helpers::head_branch_name;

pub fn is_git_repository(path: String) -> Result<bool, GitError> {
    match Repository::discover(&path) {
        Ok(repo) => Ok(repo.workdir().is_some()),
        Err(error) => match error.code() {
            ErrorCode::NotFound => Ok(false),
            _ => {
                let lowered = error.message().to_lowercase();
                if lowered.contains("permission denied")
                    || lowered.contains("operation not permitted")
                {
                    Err(GitError::new(GitErrorKind::AccessDenied, path))
                } else {
                    Ok(false)
                }
            }
        },
    }
}

pub fn git_repository_root(path: String) -> Result<Option<String>, GitError> {
    match Repository::discover(&path) {
        Ok(repo) => Ok(repo.workdir().map(|workdir| {
            workdir
                .to_string_lossy()
                .trim_end_matches(['/', '\\'])
                .to_string()
        })),
        Err(error) => match error.code() {
            ErrorCode::NotFound => Ok(None),
            _ => {
                let lowered = error.message().to_lowercase();
                if lowered.contains("permission denied")
                    || lowered.contains("operation not permitted")
                {
                    Err(GitError::new(GitErrorKind::AccessDenied, path))
                } else {
                    Ok(None)
                }
            }
        },
    }
}

pub fn is_ancestor(
    path: String,
    ancestor_ref: String,
    descendant_ref: String,
) -> Result<bool, GitError> {
    git_ancestry_impl::is_ancestor(path, ancestor_ref, descendant_ref)
}

pub(in crate::api) fn git_reading_diff_patch_internal(
    path: String,
    file_path: Option<String>,
    old_path: Option<String>,
    area: Option<GitChangeArea>,
    commit_oid: Option<String>,
    parent_oid: Option<String>,
    base_ref: Option<String>,
) -> Result<Vec<u8>, GitError> {
    git_diff_impl::git_reading_diff_patch::git_reading_diff_patch(
        path, file_path, old_path, area, commit_oid, parent_oid, base_ref,
    )
}

pub fn git_status(path: String) -> Result<GitStatusResult, GitError> {
    git_diff_impl::git_status(path)
}

#[cfg(test)]
pub(super) fn legacy_git_status_for_test(path: String) -> Result<GitStatusResult, GitError> {
    git_diff_impl::legacy_git_status_for_test(path)
}

pub(super) fn git_status_entries_for_explorer(
    path: String,
) -> Result<Vec<GitChangeEntry>, GitError> {
    git_diff_impl::git_status_entries_for_explorer(path)
}

pub fn git_status_for_path(path: String, file_path: String) -> Result<GitStatusResult, GitError> {
    git_diff_impl::git_status_for_path(path, file_path)
}

pub fn git_submodule_status(
    path: String,
    submodule_path: String,
    area: GitChangeArea,
) -> Result<GitStatusResult, GitError> {
    git_diff_impl::git_submodule_status(path, submodule_path, area)
}

pub fn git_diff(
    path: String,
    file_path: String,
    area: GitChangeArea,
) -> Result<GitDiffResult, GitError> {
    git_diff_impl::git_diff(path, file_path, area)
}

pub fn git_diff_all(path: String, file_path: Option<String>) -> Result<GitDiffResult, GitError> {
    git_diff_impl::git_diff_all(path, file_path)
}

/// Ordered unique workspace-relative changes for progressive diff pagination.
/// None requests the combined renderer for nested dirty submodules.
pub fn git_diff_changed_paths(path: String) -> Result<Option<Vec<String>>, GitError> {
    git_diff_impl::git_diff_changed_paths(path)
}

pub fn git_diff_all_page(path: String, file_paths: Vec<String>) -> Result<GitDiffPage, GitError> {
    git_diff_impl::git_diff_all_page(path, file_paths)
}

pub fn git_diff_with_whitespace(
    path: String,
    file_path: String,
    area: GitChangeArea,
    whitespace_mode: GitDiffWhitespaceMode,
) -> Result<GitDiffResult, GitError> {
    git_diff_impl::git_diff_with_whitespace(path, file_path, area, whitespace_mode)
}

pub fn git_diff_all_with_whitespace(
    path: String,
    file_path: Option<String>,
    whitespace_mode: GitDiffWhitespaceMode,
) -> Result<GitDiffResult, GitError> {
    git_diff_impl::git_diff_all_with_whitespace(path, file_path, whitespace_mode)
}

pub fn git_diff_all_page_with_whitespace(
    path: String,
    file_paths: Vec<String>,
    whitespace_mode: GitDiffWhitespaceMode,
) -> Result<GitDiffPage, GitError> {
    git_diff_impl::git_diff_all_page_with_whitespace(path, file_paths, whitespace_mode)
}

pub fn git_latest_file_revision(
    path: String,
    file_path: String,
    git_ref: String,
) -> Result<Option<GitFileRevision>, GitError> {
    git_diff_impl::git_latest_file_revision(path, file_path, git_ref)
}

pub fn git_file_revision_diff_with_whitespace(
    path: String,
    file_path: String,
    revision_oid: String,
    whitespace_mode: GitDiffWhitespaceMode,
) -> Result<GitDiffResult, GitError> {
    git_diff_impl::git_file_revision_diff_with_whitespace(
        path,
        file_path,
        revision_oid,
        whitespace_mode,
    )
}

pub fn git_history(
    path: String,
    limit: Option<u32>,
    base_ref: Option<String>,
    include_all_refs: Option<bool>,
    offset: Option<u32>,
) -> Result<GitHistoryResult, GitError> {
    git_history_impl::git_history(path, limit, base_ref, include_all_refs, offset, None)
}

/// Walks precisely the requested ref tips, including their shared ancestry.
/// An empty ref list produces no commits, including when HEAD has commits.
pub fn git_history_for_refs(
    path: String,
    refs: Vec<String>,
    limit: Option<u32>,
    offset: Option<u32>,
    file_path: Option<String>,
) -> Result<GitHistoryResult, GitError> {
    git_history_impl::git_history_with_refs(
        path,
        limit,
        None,
        Some(true),
        offset,
        file_path,
        Some(refs),
    )
}

pub fn git_file_history(
    path: String,
    file_path: String,
    limit: Option<u32>,
    offset: Option<u32>,
) -> Result<GitHistoryResult, GitError> {
    git_history_impl::git_history(path, limit, None, Some(true), offset, Some(file_path))
}

pub fn git_commit_compare(
    path: String,
    commit_id: String,
) -> Result<GitCommitCompareResult, GitError> {
    git_diff_impl::git_commit_compare(path, commit_id)
}

pub fn git_compare_range(
    path: String,
    base_ref: String,
    head_ref: String,
) -> Result<GitCommitCompareResult, GitError> {
    git_diff_impl::git_compare_range(path, base_ref, head_ref)
}

pub fn git_commit_diff(
    path: String,
    commit_oid: String,
    parent_oid: Option<String>,
    file_path: Option<String>,
    old_path: Option<String>,
) -> Result<GitDiffResult, GitError> {
    git_diff_impl::git_commit_diff(path, commit_oid, parent_oid, file_path, old_path)
}

pub fn git_commit_diff_with_whitespace(
    path: String,
    commit_oid: String,
    parent_oid: Option<String>,
    file_path: Option<String>,
    old_path: Option<String>,
    whitespace_mode: GitDiffWhitespaceMode,
) -> Result<GitDiffResult, GitError> {
    git_diff_impl::git_commit_diff_with_whitespace(
        path,
        commit_oid,
        parent_oid,
        file_path,
        old_path,
        whitespace_mode,
    )
}

/// Summarizes commits and the tree-to-tree patch from merge-base([base_ref],
/// [head_ref]) to [head_ref]. HEAD is used when no explicit head is provided.
pub fn git_range_context(
    path: String,
    base_ref: String,
    commit_limit: Option<u32>,
    head_ref: Option<String>,
) -> Result<GitRangeContext, GitError> {
    git_range_impl::git_range_context(path, base_ref, commit_limit, head_ref)
}

pub fn git_repository_state(path: String) -> Result<GitRepositoryState, GitError> {
    let repo = open_repo(&path)?;
    let branch = head_branch_name(&repo);
    let mut upstream = None;
    let mut ahead = 0;
    let mut behind = 0;

    if branch != "HEAD" {
        if let Ok(local) = repo.find_branch(&branch, BranchType::Local) {
            if let Ok(upstream_branch) = local.upstream() {
                upstream = upstream_branch
                    .name()
                    .map_err(GitError::from_git2)?
                    .map(ToString::to_string);
                if let (Some(local_oid), Some(upstream_oid)) =
                    (local.get().target(), upstream_branch.get().target())
                {
                    let counts = repo
                        .graph_ahead_behind(local_oid, upstream_oid)
                        .map_err(GitError::from_git2)?;
                    ahead = counts.0 as u32;
                    behind = counts.1 as u32;
                }
            }
        }
    }

    let head_message = current_head_commit(&repo)?.and_then(|commit| {
        commit
            .message()
            .ok()
            .map(|message| message.trim_end_matches(['\r', '\n']).to_string())
    });

    let merge_in_progress = repo.state() == RepositoryState::Merge;
    let merge_message = if merge_in_progress {
        read_merge_message(&repo)
    } else {
        None
    };

    Ok(GitRepositoryState {
        branch,
        upstream,
        ahead,
        behind,
        has_conflicts: repository_has_conflicts(&repo)?,
        head_message,
        merge_in_progress,
        merge_message,
    })
}

fn read_merge_message(repo: &Repository) -> Option<String> {
    let raw = repo
        .message()
        .ok()
        .or_else(|| std::fs::read_to_string(repo.path().join("MERGE_MSG")).ok())?;
    let cleaned = raw
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n");
    let trimmed = cleaned.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

pub fn git_stage(path: String, file_path: Option<String>) -> Result<(), GitError> {
    let repo = open_repo(&path)?;
    if let Some(file_path) = file_path {
        return stage_selected_path(&repo, &path, &file_path);
    }
    let entries = git_diff_impl::git_status_entries_only(&path, None)?;
    stage_status_entries(&repo, &path, &entries)
}

pub fn git_stage_area(
    path: String,
    area: GitChangeArea,
    file_path: Option<String>,
) -> Result<(), GitError> {
    let repo = open_repo(&path)?;
    // Keep the complete scoped status before filtering an area/folder:
    // a narrower status pathspec can lose rename endpoints.
    let entries = git_diff_impl::git_status_entries_only(&path, None)?;
    let entries = entries_for_area_and_scope(entries, area, file_path.as_deref());
    stage_status_entries(&repo, &path, &entries)
}

pub fn git_unstage(path: String, file_path: Option<String>) -> Result<(), GitError> {
    let repo = open_repo(&path)?;
    if let Some(file_path) = file_path {
        return unstage_selected_path(&repo, &path, &file_path);
    }
    let entries = git_diff_impl::git_status_entries_only(&path, None)?;
    unstage_status_entries(&repo, &path, &entries)
}

pub fn git_unstage_area(
    path: String,
    area: GitChangeArea,
    file_path: Option<String>,
) -> Result<(), GitError> {
    let repo = open_repo(&path)?;
    // Keep the complete scoped status before filtering an area/folder:
    // a narrower status pathspec can lose rename endpoints.
    let entries = git_diff_impl::git_status_entries_only(&path, None)?;
    let entries = entries_for_area_and_scope(entries, area, file_path.as_deref());
    unstage_status_entries(&repo, &path, &entries)
}

pub fn git_discard(path: String, file_path: Option<String>) -> Result<(), GitError> {
    let repo = open_repo(&path)?;
    let reject_dirty_submodules = file_path.is_some();
    let entries = git_diff_impl::git_status_entries_only(&path, file_path.as_deref())?;
    let pathspecs = scoped_pathspecs(&repo, &path, file_path.as_deref())?;
    discard_status_entries(&repo, &path, &entries, &pathspecs, reject_dirty_submodules)
}

pub fn git_discard_area(
    path: String,
    area: GitChangeArea,
    file_path: Option<String>,
) -> Result<(), GitError> {
    let repo = open_repo(&path)?;
    // Keep the complete scoped status before filtering an area/folder:
    // a narrower status pathspec can lose rename endpoints.
    let entries = git_diff_impl::git_status_entries_only(&path, None)?;
    let entries = entries_for_area_and_scope(entries, area, file_path.as_deref());
    let pathspecs = scoped_pathspecs(&repo, &path, file_path.as_deref())?;
    discard_status_entries(&repo, &path, &entries, &pathspecs, false)
}

fn discard_status_entries(
    repo: &Repository,
    path: &str,
    entries: &[GitChangeEntry],
    pathspecs: &[String],
    reject_dirty_submodules: bool,
) -> Result<(), GitError> {
    let mut skipped_submodules = HashSet::new();
    for entry in entries.iter().filter(|entry| {
        entry.area == GitChangeArea::Unstaged
            && entry
                .submodule
                .as_ref()
                .is_some_and(|status| status.commit_changed && status.inspectable)
    }) {
        let discarded = git_diff_impl::discard_submodule_gitlink(
            repo,
            path,
            &entry.path,
            !reject_dirty_submodules,
        )?;
        if !discarded {
            skipped_submodules.insert(entry.path.clone());
        }
    }

    let has_tracked_unstaged = entries.iter().any(|entry| {
        entry.area == GitChangeArea::Unstaged
            && is_parent_discardable(entry)
            && !skipped_submodules.contains(&entry.path)
    });
    if has_tracked_unstaged {
        let mut checkout = CheckoutBuilder::new();
        checkout.force();
        let has_non_discardable_submodule = !skipped_submodules.is_empty()
            || entries.iter().any(|entry| {
                entry.area == GitChangeArea::Unstaged
                    && entry.submodule.is_some()
                    && !is_parent_discardable(entry)
            });
        if has_non_discardable_submodule {
            checkout.disable_pathspec_match(true);
            for entry in entries.iter().filter(|entry| {
                entry.area == GitChangeArea::Unstaged
                    && is_parent_discardable(entry)
                    && !skipped_submodules.contains(&entry.path)
            }) {
                for workspace_path in entry.old_path.iter().chain(std::iter::once(&entry.path)) {
                    checkout.path(repo_relative_path(repo, path, workspace_path)?);
                }
            }
        } else if pathspecs != [String::from(".")] {
            checkout.disable_pathspec_match(true);
            for pathspec in pathspecs {
                checkout.path(pathspec);
            }
        }
        repo.checkout_index(None, Some(&mut checkout))
            .map_err(GitError::from_git2)?;
    }

    for entry in entries.iter().filter(|entry| {
        entry.area == GitChangeArea::Untracked
            || (entry.area == GitChangeArea::Unstaged
                && entry.status == GitChangeStatus::Renamed
                && entry.old_path.as_deref() != Some(entry.path.as_str()))
    }) {
        delete_workspace_relative_path(path, &entry.path)?;
    }

    Ok(())
}

fn entries_for_area_and_scope(
    entries: Vec<GitChangeEntry>,
    area: GitChangeArea,
    file_path: Option<&str>,
) -> Vec<GitChangeEntry> {
    entries
        .into_iter()
        .filter(|entry| {
            entry.area == area
                && file_path.is_none_or(|file_path| {
                    workspace_path_is_in_scope(&entry.path, file_path)
                        || entry
                            .old_path
                            .as_deref()
                            .is_some_and(|old_path| workspace_path_is_in_scope(old_path, file_path))
                })
        })
        .collect()
}

fn workspace_path_is_in_scope(path: &str, scope: &str) -> bool {
    scope.is_empty()
        || path == scope
        || path
            .strip_prefix(scope)
            .is_some_and(|remainder| remainder.starts_with('/'))
}

pub fn git_commit(path: String, message: String) -> Result<String, GitError> {
    let repo = open_repo(&path)?;
    if repository_has_conflicts(&repo)? {
        return Err(GitError::new(
            GitErrorKind::Conflict,
            "resolve conflicts before committing",
        ));
    }
    let message = message.trim();
    if message.is_empty() {
        return Err(GitError::new(
            GitErrorKind::NothingToCommit,
            "empty message",
        ));
    }

    let mut index = repo.index().map_err(GitError::from_git2)?;
    let (parents, cleanup_state) = commit_parent_commits(&repo)?;
    let first_parent = parents.first();
    reject_out_of_scope_staged_entries(&repo, &path, first_parent, &index)?;
    let tree_id = index.write_tree().map_err(GitError::from_git2)?;
    let tree = repo.find_tree(tree_id).map_err(GitError::from_git2)?;
    let repo_state = repo.state();
    // Completing a merge commit with a tree matching HEAD (for example when
    // accepting current for every conflict) must still record both parents.
    if repo_state != RepositoryState::Merge {
        if let Some(parent) = first_parent {
            if parent.tree_id() == tree_id {
                return Err(GitError::new(
                    GitErrorKind::NothingToCommit,
                    "no staged changes",
                ));
            }
        }
    }
    let signature = git_signature(&repo)?;
    let parents = parents.iter().collect::<Vec<_>>();
    let oid = repo
        .commit(
            Some("HEAD"),
            &signature,
            &signature,
            message,
            &tree,
            &parents,
        )
        .map_err(GitError::from_git2)?;
    if cleanup_state {
        repo.cleanup_state().map_err(GitError::from_git2)?;
    }
    Ok(oid.to_string())
}

pub fn git_commit_amend(path: String, message: String) -> Result<String, GitError> {
    let repo = open_repo(&path)?;
    if repository_has_conflicts(&repo)? {
        return Err(GitError::new(
            GitErrorKind::Conflict,
            "resolve conflicts before amending",
        ));
    }
    let message = message.trim();
    if message.is_empty() {
        return Err(GitError::new(
            GitErrorKind::NothingToCommit,
            "empty message",
        ));
    }

    let head = current_head_commit(&repo)?.ok_or_else(|| {
        GitError::new(
            GitErrorKind::NothingToCommit,
            "no commit to amend on this branch",
        )
    })?;
    if repo.state() != RepositoryState::Clean {
        return Err(GitError::new(
            GitErrorKind::Conflict,
            "finish or abort the in-progress git operation before amending",
        ));
    }

    let mut index = repo.index().map_err(GitError::from_git2)?;
    reject_out_of_scope_staged_entries(&repo, &path, Some(&head), &index)?;
    let tree_id = index.write_tree().map_err(GitError::from_git2)?;
    if head.tree_id() == tree_id {
        return Err(GitError::new(
            GitErrorKind::NothingToCommit,
            "no staged changes",
        ));
    }
    let tree = repo.find_tree(tree_id).map_err(GitError::from_git2)?;
    let author = head.author();
    let committer = git_signature(&repo)?;
    let oid = head
        .amend(
            Some("HEAD"),
            Some(&author),
            Some(&committer),
            None,
            Some(message),
            Some(&tree),
        )
        .map_err(GitError::from_git2)?;
    Ok(oid.to_string())
}

pub fn git_fetch(path: String) -> Result<(), GitError> {
    git_cli_in_path(&path, &["fetch", "--all", "--prune"])
}

pub fn git_pull(path: String) -> Result<(), GitError> {
    if let Err(error) = git_cli_in_path(&path, &["pull"]) {
        if let Ok(repo) = open_repo(&path) {
            if repo.state() == RepositoryState::Merge
                && repository_has_conflicts(&repo).unwrap_or(false)
            {
                return Err(GitError::new(GitErrorKind::Conflict, error.context));
            }
        }
        return Err(error);
    }
    Ok(())
}

/// Fast-forwards the selected branch without checking it out here. If it is
/// already checked out, the owning worktree performs the fast-forward.
pub fn git_pull_branch(path: String, branch: String) -> Result<(), GitError> {
    let repo = open_repo(&path)?;
    let local = repo
        .find_branch(&branch, BranchType::Local)
        .map_err(|error| match error.code() {
            ErrorCode::NotFound => GitError::new(GitErrorKind::BranchNotFound, &branch),
            _ => GitError::from_git2(error),
        })?;
    local.upstream().map_err(|error| match error.code() {
        ErrorCode::NotFound => GitError::new(GitErrorKind::NoUpstream, &branch),
        _ => GitError::from_git2(error),
    })?;
    drop(local);
    drop(repo);
    core_git::refresh_source_branch(&path, &branch).map_err(Into::into)
}

pub fn git_push(path: String) -> Result<(), GitError> {
    let repo = open_repo(&path)?;
    let state = git_repository_state(path.clone())?;
    if state.branch == "HEAD" {
        return Err(GitError::new(
            GitErrorKind::DetachedHead,
            "cannot push detached HEAD",
        ));
    }
    if state.upstream.is_some() {
        return git_cli_in_path(&path, &["push"]);
    }
    if repo.find_remote("origin").is_err() {
        return Err(GitError::new(
            GitErrorKind::RemoteNotFound,
            "remote origin not found",
        ));
    }
    git_cli_in_path(&path, &["push", "-u", "origin", &state.branch])
}

/// Pushes a local branch using an explicit source ref and its upstream
/// destination, without moving HEAD or force-updating the remote.
pub fn git_push_branch(path: String, branch: String) -> Result<(), GitError> {
    let repo = open_repo(&path)?;
    repo.find_branch(&branch, BranchType::Local)
        .map_err(|error| match error.code() {
            ErrorCode::NotFound => GitError::new(GitErrorKind::BranchNotFound, &branch),
            _ => GitError::from_git2(error),
        })?;
    let config = repo.config().map_err(GitError::from_git2)?;
    let remote = config
        .get_string(&format!("branch.{branch}.remote"))
        .unwrap_or_else(|_| "origin".to_owned());
    if remote == "." || repo.find_remote(&remote).is_err() {
        return Err(GitError::new(GitErrorKind::RemoteNotFound, remote));
    }
    let configured_merge = config.get_string(&format!("branch.{branch}.merge")).ok();
    let destination = match configured_merge.as_deref() {
        Some(name) => name
            .strip_prefix("refs/heads/")
            .filter(|name| !name.is_empty())
            .ok_or_else(|| GitError::new(GitErrorKind::GitCli, "unsupported upstream ref"))?,
        None => branch.as_str(),
    };
    let refspec = format!("refs/heads/{branch}:refs/heads/{destination}");
    if configured_merge.is_some() {
        git_cli_in_path(&path, &["push", &remote, &refspec])
    } else {
        git_cli_in_path(&path, &["push", "--set-upstream", &remote, &refspec])
    }
}

pub fn git_list_stashes(path: String) -> Result<Vec<GitStashEntry>, GitError> {
    let mut repo = open_repo(&path)?;
    let mut entries = Vec::new();
    repo.stash_foreach(|index, message, oid| {
        entries.push(GitStashEntry {
            index: index as u32,
            reference: format!("stash@{{{index}}}"),
            message: message.to_string(),
            oid: oid.to_string(),
        });
        true
    })
    .map_err(GitError::from_git2)?;
    Ok(entries)
}

pub fn git_stash(path: String) -> Result<(), GitError> {
    let mut repo = open_repo(&path)?;
    let signature = Signature::now("Alera", "alera@example.com").map_err(GitError::from_git2)?;
    let mut options = StashSaveOptions::new(signature);
    options.flags(Some(git2::StashFlags::DEFAULT));
    reject_out_of_scope_tracked_changes(&repo, &path)?;
    repo.stash_save_ext(Some(&mut options))
        .map_err(|error| match error.code() {
            ErrorCode::NotFound => GitError::new(GitErrorKind::NothingToCommit, "nothing to stash"),
            _ => GitError::from_git2(error),
        })?;
    Ok(())
}

pub fn git_stash_pop(path: String, stash_index: u32) -> Result<(), GitError> {
    let mut repo = open_repo(&path)?;
    reject_out_of_scope_stash_pop(&mut repo, &path, stash_index)?;
    let mut options = StashApplyOptions::new();
    repo.stash_pop(stash_index as usize, Some(&mut options))
        .map_err(GitError::from_git2)?;
    Ok(())
}

fn reject_out_of_scope_staged_entries(
    repo: &Repository,
    workspace_path: &str,
    parent: Option<&git2::Commit<'_>>,
    index: &Index,
) -> Result<(), GitError> {
    let scope = workspace_repo_relative_path(repo, workspace_path)?;
    if scope == "." {
        return Ok(());
    }

    let parent_tree = if let Some(parent) = parent {
        Some(parent.tree().map_err(GitError::from_git2)?)
    } else {
        None
    };
    let mut options = DiffOptions::new();
    let diff = repo
        .diff_tree_to_index(parent_tree.as_ref(), Some(index), Some(&mut options))
        .map_err(GitError::from_git2)?;
    for delta in diff.deltas() {
        let old_path = delta.old_file().path().map(pathspec_string);
        let new_path = delta.new_file().path().map(pathspec_string);
        for path in old_path.iter().chain(new_path.iter()) {
            if !repo_path_is_in_scope(path, &scope) {
                return Err(GitError::new(
                    GitErrorKind::WorkspaceScope,
                    format!("staged change outside workspace: {path}"),
                ));
            }
        }
    }
    Ok(())
}

fn repo_path_is_in_scope(path: &str, scope: &str) -> bool {
    scope == "."
        || path == scope
        || path
            .strip_prefix(scope)
            .is_some_and(|remainder| remainder.starts_with('/'))
}

fn reject_out_of_scope_tracked_changes(
    repo: &Repository,
    workspace_path: &str,
) -> Result<(), GitError> {
    let scope = workspace_repo_relative_path(repo, workspace_path)?;
    if scope == "." {
        return Ok(());
    }
    let workdir = repo
        .workdir()
        .ok_or_else(|| GitError::new(GitErrorKind::NotARepository, workspace_path))?;
    let entries = git_diff_impl::git_status_entries_only(&workdir.to_string_lossy(), None)?;
    for entry in entries
        .iter()
        .filter(|entry| entry.area != GitChangeArea::Untracked)
    {
        if let Some(old_path) = entry.old_path.as_deref() {
            if !repo_path_is_in_scope(old_path, &scope) {
                return Err(GitError::new(
                    GitErrorKind::WorkspaceScope,
                    format!("tracked change outside workspace: {old_path}"),
                ));
            }
        }
        if !repo_path_is_in_scope(&entry.path, &scope) {
            return Err(GitError::new(
                GitErrorKind::WorkspaceScope,
                format!("tracked change outside workspace: {}", entry.path),
            ));
        }
    }
    Ok(())
}

fn reject_out_of_scope_stash_pop(
    repo: &mut Repository,
    workspace_path: &str,
    stash_index: u32,
) -> Result<(), GitError> {
    let scope = workspace_repo_relative_path(repo, workspace_path)?;
    if scope == "." {
        return Ok(());
    }

    let stash_oid = stash_oid(repo, stash_index)?;
    let stash = repo.find_commit(stash_oid).map_err(GitError::from_git2)?;
    let stash_tree = stash.tree().map_err(GitError::from_git2)?;
    let head = stash.parent(0).map_err(GitError::from_git2)?;
    let head_tree = head.tree().map_err(GitError::from_git2)?;

    reject_tree_diff_out_of_scope(
        repo,
        Some(&head_tree),
        Some(&stash_tree),
        &scope,
        "stash change outside workspace",
    )?;

    if stash.parent_count() > 1 {
        let index_parent = stash.parent(1).map_err(GitError::from_git2)?;
        let index_tree = index_parent.tree().map_err(GitError::from_git2)?;
        reject_tree_diff_out_of_scope(
            repo,
            Some(&head_tree),
            Some(&index_tree),
            &scope,
            "stash index change outside workspace",
        )?;
    }

    if stash.parent_count() > 2 {
        let untracked_parent = stash.parent(2).map_err(GitError::from_git2)?;
        let untracked_tree = untracked_parent.tree().map_err(GitError::from_git2)?;
        reject_tree_diff_out_of_scope(
            repo,
            None,
            Some(&untracked_tree),
            &scope,
            "stash untracked change outside workspace",
        )?;
    }

    Ok(())
}

fn stash_oid(repo: &mut Repository, stash_index: u32) -> Result<Oid, GitError> {
    let mut oid = None;
    repo.stash_foreach(|index, _, stash_oid| {
        if index as u32 == stash_index {
            oid = Some(*stash_oid);
            return false;
        }
        true
    })
    .map_err(GitError::from_git2)?;
    oid.ok_or_else(|| GitError::new(GitErrorKind::Internal, "stash not found"))
}

fn reject_tree_diff_out_of_scope(
    repo: &Repository,
    old_tree: Option<&git2::Tree<'_>>,
    new_tree: Option<&git2::Tree<'_>>,
    scope: &str,
    context: &str,
) -> Result<(), GitError> {
    let diff = repo
        .diff_tree_to_tree(old_tree, new_tree, None)
        .map_err(GitError::from_git2)?;
    for delta in diff.deltas() {
        let old_path = delta.old_file().path().map(pathspec_string);
        let new_path = delta.new_file().path().map(pathspec_string);
        for path in old_path.iter().chain(new_path.iter()) {
            if !repo_path_is_in_scope(path, scope) {
                return Err(GitError::new(
                    GitErrorKind::WorkspaceScope,
                    format!("{context}: {path}"),
                ));
            }
        }
    }
    Ok(())
}

fn stage_selected_path(
    repo: &Repository,
    workspace_path: &str,
    file_path: &str,
) -> Result<(), GitError> {
    let entries = git_diff_impl::git_status_entries_only(workspace_path, Some(file_path))?;
    stage_status_entries(repo, workspace_path, &entries)
}

fn stage_status_entries(
    repo: &Repository,
    workspace_path: &str,
    entries: &[GitChangeEntry],
) -> Result<(), GitError> {
    let mut paths = MutationPathResolver::new(repo, workspace_path);
    stage_status_entries_with_resolver(repo, entries, |path| paths.resolve(path))
}

fn stage_status_entries_with_resolver(
    repo: &Repository,
    entries: &[GitChangeEntry],
    mut resolve_path: impl FnMut(&str) -> Result<String, GitError>,
) -> Result<(), GitError> {
    let mut index = repo.index().map_err(GitError::from_git2)?;
    for entry in entries
        .iter()
        .filter(|entry| entry.area != GitChangeArea::Staged && !is_submodule_worktree_only(entry))
    {
        if let Some(old_path) = entry.old_path.as_deref() {
            let repo_path = resolve_path(old_path)?;
            remove_index_path_if_present(&mut index, Path::new(&repo_path))?;
        }
        let repo_path = resolve_path(&entry.path)?;
        let path = Path::new(&repo_path);
        if entry.status == GitChangeStatus::Deleted || !repo_workdir_path_exists(repo, path)? {
            remove_index_path_if_present(&mut index, path)?;
        } else {
            index.add_path(path).map_err(GitError::from_git2)?;
        }
    }
    index.write().map_err(GitError::from_git2)?;
    Ok(())
}

fn is_submodule_worktree_only(entry: &GitChangeEntry) -> bool {
    entry.area == GitChangeArea::Unstaged
        && entry
            .submodule
            .as_ref()
            .is_some_and(|status| !status.commit_changed)
}

fn is_parent_discardable(entry: &GitChangeEntry) -> bool {
    entry
        .submodule
        .as_ref()
        .is_none_or(|status| status.commit_changed && status.inspectable)
}

fn unstage_selected_path(
    repo: &Repository,
    workspace_path: &str,
    file_path: &str,
) -> Result<(), GitError> {
    let entries = git_diff_impl::git_status_entries_only(workspace_path, Some(file_path))?;
    unstage_status_entries(repo, workspace_path, &entries)
}

fn unstage_status_entries(
    repo: &Repository,
    workspace_path: &str,
    entries: &[GitChangeEntry],
) -> Result<(), GitError> {
    let mut paths = MutationPathResolver::new(repo, workspace_path);
    unstage_status_entries_with_resolver(repo, entries, |path| paths.resolve(path))
}

fn unstage_status_entries_with_resolver(
    repo: &Repository,
    entries: &[GitChangeEntry],
    resolve_path: impl FnMut(&str) -> Result<String, GitError>,
) -> Result<(), GitError> {
    unstage_status_entries_with_lookup(repo, entries, resolve_path, MAX_DIRECT_HEAD_PATHS)
}

fn unstage_status_entries_with_lookup(
    repo: &Repository,
    entries: &[GitChangeEntry],
    mut resolve_path: impl FnMut(&str) -> Result<String, GitError>,
    direct_path_limit: usize,
) -> Result<(), GitError> {
    let mut paths = entries
        .iter()
        .filter(|entry| entry.area == GitChangeArea::Staged)
        .flat_map(|entry| entry.old_path.iter().chain(std::iter::once(&entry.path)))
        .cloned()
        .collect::<Vec<_>>();
    paths.sort();
    paths.dedup();
    if paths.is_empty() {
        return Ok(());
    }

    let mut index = repo.index().map_err(GitError::from_git2)?;
    let head = repo
        .head()
        .ok()
        .and_then(|head| head.peel(ObjectType::Commit).ok());
    let mut head_entries = if let Some(head) = head.as_ref() {
        let commit = head
            .as_commit()
            .ok_or_else(|| GitError::new(GitErrorKind::Internal, "HEAD is not a commit"))?;
        let tree = commit.tree().map_err(GitError::from_git2)?;
        Some(HeadIndexEntries::new(
            tree,
            paths.len() <= direct_path_limit,
        )?)
    } else {
        None
    };

    for path in paths {
        let repo_path = resolve_path(&path)?;
        let path = Path::new(&repo_path);
        let head_entry = match head_entries.as_mut() {
            Some(entries) => entries.get(&repo_path)?,
            None => None,
        };
        if let Some(head_entry) = head_entry {
            index.add(&head_entry).map_err(GitError::from_git2)?;
        } else {
            remove_index_path_if_present(&mut index, path)?;
        }
    }
    index.write().map_err(GitError::from_git2)?;
    Ok(())
}

// Limit direct tree lookups to a small selection (including rename sources).
// A large selection retains the original one-pass full HEAD index strategy.
const MAX_DIRECT_HEAD_PATHS: usize = 32;

struct HeadIndexEntries<'repo> {
    tree: git2::Tree<'repo>,
    full_index: Option<Index>,
}

impl<'repo> HeadIndexEntries<'repo> {
    fn new(tree: git2::Tree<'repo>, direct: bool) -> Result<Self, GitError> {
        let mut entries = Self {
            tree,
            full_index: None,
        };
        if !direct {
            entries.load_full_index()?;
        }
        Ok(entries)
    }

    fn load_full_index(&mut self) -> Result<(), GitError> {
        let mut index = Index::new().map_err(GitError::from_git2)?;
        index.read_tree(&self.tree).map_err(GitError::from_git2)?;
        self.full_index = Some(index);
        Ok(())
    }

    fn get(&mut self, path: &str) -> Result<Option<IndexEntry>, GitError> {
        if let Some(index) = self.full_index.as_ref() {
            return Ok(index.get_path(Path::new(path), 0));
        }

        match self.tree.get_path(Path::new(path)) {
            Ok(entry) => {
                if entry.kind() == Some(ObjectType::Tree) {
                    // read_tree flattens trees; directories have no stage-0 entry.
                    return Ok(None);
                }
                let mode = entry.filemode_raw() as u32;
                if matches!(mode, 0o100644 | 0o100755 | 0o120000 | 0o160000) {
                    // libgit2 1.9 read_tree_cb on a fresh detached Index
                    // zero-initializes stat/extended flags, copies the raw
                    // tree mode and OID, and encodes the path length.
                    // Index::add also recalculates the name-length mask.
                    return Ok(Some(IndexEntry {
                        ctime: IndexTime::new(0, 0),
                        mtime: IndexTime::new(0, 0),
                        dev: 0,
                        ino: 0,
                        mode,
                        uid: 0,
                        gid: 0,
                        file_size: 0,
                        id: entry.id(),
                        flags: path.len().min(0x0fff) as u16,
                        flags_extended: 0,
                        path: path.as_bytes().to_vec(),
                    }));
                }
                // Retain the library's original behavior for legacy or
                // unexpected raw modes rather than inventing an index entry.
            }
            Err(error) if error.code() == ErrorCode::NotFound => return Ok(None),
            Err(_) => {
                // Non-missing lookup failures use the authoritative fallback,
                // so an unreadable object is not interpreted as a deletion.
            }
        }

        self.load_full_index()?;
        Ok(self
            .full_index
            .as_ref()
            .expect("loaded HEAD index")
            .get_path(Path::new(path), 0))
    }
}

/// Pin the canonical roots once for a single index mutation. Never retain
/// them across operations, and never cache file existence or file contents.
/// Laziness preserves the old no-op path, including a stage with no entries.
struct MutationPathResolver<'repo> {
    repo: &'repo Repository,
    workspace_path: &'repo str,
    roots: Option<(PathBuf, PathBuf)>,
}

impl<'repo> MutationPathResolver<'repo> {
    fn new(repo: &'repo Repository, workspace_path: &'repo str) -> Self {
        Self {
            repo,
            workspace_path,
            roots: None,
        }
    }

    fn resolve(&mut self, workspace_relative_path: &str) -> Result<String, GitError> {
        if self.roots.is_none() {
            let workspace = dunce::canonicalize(self.workspace_path).map_err(GitError::from_io)?;
            let workdir = canonical_repository_workdir(self.repo, self.workspace_path)?;
            self.roots = Some((workspace, workdir));
        }
        let (workspace, workdir) = self.roots.as_ref().expect("initialized roots");
        repo_relative_path_from_roots(workspace, workdir, workspace_relative_path)
    }
}

fn repo_relative_path(
    repo: &Repository,
    workspace_path: &str,
    workspace_relative_path: &str,
) -> Result<String, GitError> {
    let workspace = dunce::canonicalize(workspace_path).map_err(GitError::from_io)?;
    repo_relative_path_from_workspace(repo, workspace_path, &workspace, workspace_relative_path)
}

fn workspace_repo_relative_path(
    repo: &Repository,
    workspace_path: &str,
) -> Result<String, GitError> {
    let workspace = dunce::canonicalize(workspace_path).map_err(GitError::from_io)?;
    repo_relative_path_from_workspace(repo, workspace_path, &workspace, "")
}

fn canonical_repository_workdir(
    repo: &Repository,
    workspace_path: &str,
) -> Result<PathBuf, GitError> {
    let workdir = repo
        .workdir()
        .ok_or_else(|| GitError::new(GitErrorKind::NotARepository, workspace_path))?;
    dunce::canonicalize(workdir).map_err(GitError::from_io)
}

fn repo_relative_path_from_workspace(
    repo: &Repository,
    workspace_path: &str,
    workspace: &Path,
    workspace_relative_path: &str,
) -> Result<String, GitError> {
    let workdir = canonical_repository_workdir(repo, workspace_path)?;
    repo_relative_path_from_roots(workspace, &workdir, workspace_relative_path)
}

fn repo_relative_path_from_roots(
    workspace: &Path,
    workdir: &Path,
    workspace_relative_path: &str,
) -> Result<String, GitError> {
    // Keep the exact lexical path and repository-boundary validation for
    // every entry, including deleted and rename-source paths that no longer
    // exist on disk. Do not canonicalize individual file paths.
    let target = workspace.join(relative_path(workspace_relative_path)?);
    let relative = target
        .strip_prefix(workdir)
        .map_err(|_| GitError::new(GitErrorKind::Internal, "path outside repository"))?;
    Ok(pathspec_string(relative))
}

fn remove_index_path_if_present(index: &mut Index, path: &Path) -> Result<(), GitError> {
    if index.get_path(path, 0).is_some() {
        index.remove_path(path).map_err(GitError::from_git2)?;
    }
    Ok(())
}

fn repo_workdir_path_exists(repo: &Repository, path: &Path) -> Result<bool, GitError> {
    let workdir = repo
        .workdir()
        .ok_or_else(|| GitError::new(GitErrorKind::NotARepository, "bare repository"))?;
    Ok(workdir.join(path).exists())
}

fn git_signature(repo: &Repository) -> Result<Signature<'_>, GitError> {
    repo.signature().map_err(|_| {
        GitError::new(
            GitErrorKind::MissingIdentity,
            "Configure Git user.name and user.email before committing.",
        )
    })
}

fn scoped_pathspecs(
    repo: &Repository,
    workspace_path: &str,
    file_path: Option<&str>,
) -> Result<Vec<String>, GitError> {
    let workdir = repo
        .workdir()
        .ok_or_else(|| GitError::new(GitErrorKind::NotARepository, workspace_path))?;
    let workdir = dunce::canonicalize(workdir).map_err(GitError::from_io)?;
    let workspace = dunce::canonicalize(workspace_path).map_err(GitError::from_io)?;
    let target = match file_path {
        Some(file_path) => workspace.join(relative_path(file_path)?),
        None => workspace,
    };
    let relative = target
        .strip_prefix(&workdir)
        .map_err(|_| GitError::new(GitErrorKind::Internal, "path outside repository"))?;
    let pathspec = pathspec_string(relative);
    Ok(vec![pathspec])
}

fn pathspec_string(path: &Path) -> String {
    let value = path
        .components()
        .filter_map(|component| match component {
            Component::Normal(part) => Some(part.to_string_lossy().to_string()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/");
    if value.is_empty() {
        ".".to_string()
    } else {
        value
    }
}

fn relative_path(path: &str) -> Result<PathBuf, GitError> {
    let source = Path::new(path);
    if source.is_absolute() {
        return Err(GitError::new(GitErrorKind::Internal, path));
    }
    let mut out = PathBuf::new();
    for component in source.components() {
        match component {
            Component::Normal(part) => out.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(GitError::new(GitErrorKind::Internal, path));
            }
        }
    }
    Ok(out)
}

fn delete_workspace_relative_path(workspace_path: &str, relative: &str) -> Result<(), GitError> {
    let root = dunce::canonicalize(workspace_path).map_err(GitError::from_io)?;
    let path = root.join(relative_path(relative)?);
    if !path.starts_with(&root) {
        return Err(GitError::new(GitErrorKind::Internal, relative));
    }
    let metadata = match std::fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(GitError::from_io(error)),
    };
    if metadata.is_dir() && !metadata.file_type().is_symlink() {
        std::fs::remove_dir_all(&path).map_err(GitError::from_io)
    } else {
        std::fs::remove_file(&path).map_err(GitError::from_io)
    }
}

fn git_cli_in_path(path: &str, args: &[&str]) -> Result<(), GitError> {
    git_in_dir(Path::new(path), args)
        .map(|_| ())
        .map_err(|error| GitError::new(GitErrorKind::GitCli, error.message))
}

/// Adds a linked worktree at `path` for `target_branch`. By default this creates
/// `target_branch` from `source_branch`; when `reuse_existing_branch` is true,
/// `target_branch` must already exist locally.
pub fn create_worktree(
    repo_path: String,
    target_branch: String,
    path: String,
    source_branch: String,
    reuse_existing_branch: bool,
) -> Result<(), GitError> {
    core_git::create_worktree(
        &repo_path,
        &target_branch,
        &path,
        &source_branch,
        reuse_existing_branch,
    )
    .map_err(Into::into)
}

/// Removes the worktree whose checkout lives at `path`, deleting the working
/// tree files. Mirrors `git worktree remove --force <path>`.
pub fn remove_worktree(repo_path: String, path: String, force: bool) -> Result<(), GitError> {
    core_git::remove_worktree(&repo_path, &path, force).map_err(Into::into)
}

/// Force-deletes a local branch. Mirrors `git branch -D <branch>`.
pub fn delete_branch(repo_path: String, branch: String, force: bool) -> Result<(), GitError> {
    core_git::delete_branch(&repo_path, &branch, force).map_err(Into::into)
}

/// Lists the main work tree plus every linked worktree, with each entry's
/// branch short name. Mirrors `git worktree list --porcelain` (the main work
/// tree is included so callers can use its presence as a liveness guard).
pub fn list_worktrees(repo_path: String) -> Result<Vec<GitWorktreeEntry>, GitError> {
    core_git::list_worktrees(&repo_path)
        .map(|entries| {
            entries
                .into_iter()
                .map(|entry| GitWorktreeEntry {
                    path: entry.path,
                    branch: entry.branch,
                })
                .collect()
        })
        .map_err(Into::into)
}

/// Lists the repository's configured remotes with their fetch URLs. Used to
/// detect the git hosting provider (GitHub, Azure DevOps, ...) from the remote
/// identity. Remotes without a URL yield `None`.
pub fn list_remotes(path: String) -> Result<Vec<GitRemote>, GitError> {
    let repo = open_repo(&path)?;
    let names = repo.remotes().map_err(GitError::from_git2)?;
    let mut remotes = Vec::new();
    for name in names.iter() {
        let Some(name) = name.map_err(GitError::from_git2)? else {
            continue;
        };
        let url = match repo.find_remote(name) {
            Ok(remote) => remote.url().ok().map(ToString::to_string),
            Err(_) => None,
        };
        remotes.push(GitRemote {
            name: name.to_string(),
            url,
        });
    }
    Ok(remotes)
}

/// Splits `destination_path` into the parent directory to run `git` in and the
/// final path component to use as the clone target. Cloning `basename` from
/// inside `parent` yields exactly `parent/basename`, so a relative destination
/// is not double-prefixed by `git -C <parent>`.
fn split_clone_destination(destination_path: &str) -> Result<(String, String), GitError> {
    let destination = Path::new(destination_path);
    let name = destination
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| {
            GitError::new(
                GitErrorKind::CloneFailed,
                format!("invalid destination path: {destination_path}"),
            )
        })?;
    let parent = destination
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .and_then(|parent| parent.to_str())
        .unwrap_or(".");
    Ok((parent.to_string(), name.to_string()))
}

/// Clones a repository into `destination_path` using the system `git` CLI so
/// the user's credential helper authenticates private remotes. Mirrors
/// `git clone --progress -- <url> <destination_path>`.
pub fn clone_repository(url: String, destination_path: String) -> Result<(), GitError> {
    let (parent, name) = split_clone_destination(&destination_path)?;

    git_in_dir(
        Path::new(&parent),
        &["clone", "--progress", "--", &url, &name],
    )
    .map_err(|error| GitError::new(GitErrorKind::CloneFailed, error.message))?;
    Ok(())
}

#[cfg(test)]
#[path = "git_tests.rs"]
mod git_tests;
