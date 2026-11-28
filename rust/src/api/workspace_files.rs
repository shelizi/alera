use std::fs;
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

mod editor_text;
mod explorer_session;
mod explorer_tree;
mod listing;
mod source_control_watcher;
mod text_encoding;
mod watch_events;
mod watcher;

use crate::frb_generated::StreamSink;
use editor_text::{editor_text_file_from_raw, encode_workspace_editor_text_for_save};
use text_encoding::{decode_workspace_text_bytes_impl, encode_workspace_text_bytes_impl};

const MAX_TEXT_FILE_BYTES: u64 = 10 * 1024 * 1024;
const COPY_SUFFIX: &str = " copy";
const PROTECTED_NAMES: [&str; 3] = [".git", ".hg", ".svn"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkspaceFileKind {
    File,
    Directory,
    Symlink,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkspaceFileGitStatus {
    Untracked,
    Added,
    Modified,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkspaceFileErrorKind {
    InvalidPath,
    OutsideWorkspace,
    NotFound,
    AlreadyExists,
    ProtectedPath,
    Unsupported,
    Conflict,
    Io,
}

#[derive(Debug)]
pub struct WorkspaceFileError {
    pub kind: WorkspaceFileErrorKind,
    pub context: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceFileEntry {
    pub relative_path: String,
    pub name: String,
    pub kind: WorkspaceFileKind,
    pub size: u64,
    pub modified_millis: i64,
    pub content_token: String,
    pub is_ignored: bool,
    pub is_hidden: bool,
    pub is_symlink: bool,
    pub is_protected: bool,
    pub has_children_hint: bool,
    pub git_status: Option<WorkspaceFileGitStatus>,
}

pub struct WorkspaceTextFile {
    pub content: String,
    pub content_token: String,
    pub modified_millis: i64,
    pub size: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkspaceTextEncoding {
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
    Big5,
    Gbk,
    ShiftJis,
    EucJp,
    EucKr,
    Windows1252,
}

#[derive(Debug, Clone)]
pub struct WorkspaceDecodedText {
    pub content: String,
    pub encoding: WorkspaceTextEncoding,
}

pub struct WorkspaceEditorTextFile {
    pub raw_content: String,
    pub display_content: String,
    pub content_token: String,
    pub modified_millis: i64,
    pub size: u64,
    pub encoding: WorkspaceTextEncoding,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkspaceExplorerTreeNodeKind {
    Root,
    Folder,
    File,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceExplorerDirectoryChildren {
    pub relative_path: String,
    pub children: Vec<WorkspaceFileEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceExplorerTreeNode {
    pub id: String,
    pub name: String,
    pub kind: WorkspaceExplorerTreeNodeKind,
    pub parent_id: String,
    pub virtual_path: String,
    pub source_path: String,
    pub entry_id: Option<String>,
    pub child_ids: Vec<String>,
    pub is_expanded: bool,
    pub is_virtual: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceExplorerEntryBinding {
    pub node_id: String,
    pub relative_path: String,
}

#[derive(Debug, Clone)]
pub struct WorkspaceExplorerTreeProjection {
    pub directories: Vec<WorkspaceExplorerDirectoryChildren>,
    pub nodes: Vec<WorkspaceExplorerTreeNode>,
    pub entry_bindings: Vec<WorkspaceExplorerEntryBinding>,
}

/// Client-held versioned handle for the native Explorer tree snapshot.
#[derive(Debug, Clone)]
pub struct WorkspaceExplorerProjectionHandle {
    pub id: u64,
    pub version: u64,
}

/// A compact diff relative to the previous native projection version.
/// The Flutter client updates its existing TreeData rather than receiving a
/// complete list of all loaded directories and tree nodes on each refresh.
#[derive(Debug, Clone)]
pub struct WorkspaceExplorerProjectionDelta {
    pub version: u64,
    pub changed_directories: Vec<WorkspaceExplorerDirectoryChildren>,
    pub removed_directory_paths: Vec<String>,
    pub changed_nodes: Vec<WorkspaceExplorerTreeNode>,
    pub removed_node_ids: Vec<String>,
    pub changed_bindings: Vec<WorkspaceExplorerEntryBinding>,
    pub removed_binding_node_ids: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct WorkspaceExplorerWatcherHandle {
    pub id: String,
}

#[derive(Debug, Clone)]
pub struct WorkspaceExplorerWatchBatch {
    pub directory_relative_paths: Vec<String>,
    pub changed_relative_paths: Vec<String>,
    /// Verified existing ordinary-file modifications eligible for a bounded
    /// deferred Quick Open reconciliation. All other changed paths retain
    /// the prompt refresh policy. None means the producer has no hints.
    pub deferred_quick_open_paths: Option<Vec<String>>,
    pub coalesced_event_count: u32,
}

#[derive(Debug, Clone)]
pub struct SourceControlWatcherHandle {
    pub id: String,
}

#[derive(Debug, Clone)]
pub struct SourceControlWatchSignal {
    pub coalesced_event_count: u32,
}

#[derive(Debug, Clone)]
pub struct WorkspaceQuickOpenSession {
    pub id: String,
    pub indexed_file_count: u32,
}

/// An incremental refresh is provisional until a scheduled full scan.
#[derive(Debug, Clone)]
pub struct WorkspaceQuickOpenRefresh {
    pub session: WorkspaceQuickOpenSession,
    pub incremental: bool,
}

#[derive(Debug, Clone)]
pub struct WorkspaceQuickOpenMatch {
    pub relative_path: String,
    pub score: i32,
    pub is_directory: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodexSavedPromptScope {
    User,
    Repo,
}

#[derive(Debug, Clone)]
pub struct CodexSavedPrompt {
    pub name: String,
    pub description: String,
    pub argument_hint: Option<String>,
    pub body: String,
    pub scope: CodexSavedPromptScope,
}

impl WorkspaceFileError {
    fn new(kind: WorkspaceFileErrorKind, context: impl Into<String>) -> Self {
        Self {
            kind,
            context: context.into(),
        }
    }

    fn from_io(error: io::Error, context: impl Into<String>) -> Self {
        let context = context.into();
        let kind = match error.kind() {
            io::ErrorKind::NotFound => WorkspaceFileErrorKind::NotFound,
            io::ErrorKind::AlreadyExists => WorkspaceFileErrorKind::AlreadyExists,
            io::ErrorKind::PermissionDenied => WorkspaceFileErrorKind::Io,
            _ => WorkspaceFileErrorKind::Io,
        };
        Self::new(kind, format!("{context}: {error}"))
    }
}

pub fn list_workspace_children(
    workspace_path: String,
    relative_path: String,
    hide_ignored: bool,
    hide_hidden: bool,
) -> Result<Vec<WorkspaceFileEntry>, WorkspaceFileError> {
    listing::list_workspace_children_filtered(
        workspace_path,
        relative_path,
        hide_ignored,
        hide_hidden,
    )
}

pub fn start_workspace_quick_open_session(
    workspace_path: String,
    excluded_directories: Vec<String>,
) -> Result<WorkspaceQuickOpenSession, WorkspaceFileError> {
    alera_core::workspace_files::start_workspace_quick_open_session(
        workspace_path,
        excluded_directories,
    )
    .map(|session| WorkspaceQuickOpenSession {
        id: session.id,
        indexed_file_count: session.indexed_file_count,
    })
    .map_err(shared_workspace_file_error)
}

pub fn refresh_workspace_quick_open_session(
    workspace_path: String,
    excluded_directories: Vec<String>,
    previous: WorkspaceQuickOpenSession,
) -> Result<WorkspaceQuickOpenRefresh, WorkspaceFileError> {
    alera_core::workspace_files::refresh_workspace_quick_open_session(
        workspace_path,
        excluded_directories,
        alera_core::workspace_files::WorkspaceQuickOpenSession {
            id: previous.id,
            indexed_file_count: previous.indexed_file_count,
        },
    )
    .map(|(session, incremental)| WorkspaceQuickOpenRefresh {
        session: WorkspaceQuickOpenSession {
            id: session.id,
            indexed_file_count: session.indexed_file_count,
        },
        incremental,
    })
    .map_err(shared_workspace_file_error)
}

pub fn search_workspace_quick_open_session(
    session: WorkspaceQuickOpenSession,
    query: String,
    limit: u32,
    include_gitignored: bool,
) -> Result<Vec<WorkspaceQuickOpenMatch>, WorkspaceFileError> {
    alera_core::workspace_files::search_workspace_quick_open_session(
        alera_core::workspace_files::WorkspaceQuickOpenSession {
            id: session.id,
            indexed_file_count: session.indexed_file_count,
        },
        query,
        limit,
        include_gitignored,
    )
    .map(map_quick_open_matches)
    .map_err(shared_workspace_file_error)
}

/// Search files and directories from the same native index. Ctrl+P continues
/// to use search_workspace_quick_open_session (files only).
pub fn search_workspace_explorer_filter_session(
    session: WorkspaceQuickOpenSession,
    query: String,
    limit: u32,
    include_gitignored: bool,
) -> Result<Vec<WorkspaceQuickOpenMatch>, WorkspaceFileError> {
    alera_core::workspace_files::search_workspace_explorer_filter_session(
        alera_core::workspace_files::WorkspaceQuickOpenSession {
            id: session.id,
            indexed_file_count: session.indexed_file_count,
        },
        query,
        limit,
        include_gitignored,
    )
    .map(map_quick_open_matches)
    .map_err(shared_workspace_file_error)
}

fn map_quick_open_matches(
    matches: Vec<alera_core::workspace_files::WorkspaceQuickOpenMatch>,
) -> Vec<WorkspaceQuickOpenMatch> {
    matches
        .into_iter()
        .map(|item| WorkspaceQuickOpenMatch {
            relative_path: item.relative_path,
            score: item.score,
            is_directory: item.is_directory,
        })
        .collect()
}

pub fn stop_workspace_quick_open_session(session: WorkspaceQuickOpenSession) {
    alera_core::workspace_files::stop_workspace_quick_open_session(
        alera_core::workspace_files::WorkspaceQuickOpenSession {
            id: session.id,
            indexed_file_count: session.indexed_file_count,
        },
    )
}

pub fn list_codex_saved_prompts(
    workspace_path: String,
) -> Result<Vec<CodexSavedPrompt>, WorkspaceFileError> {
    alera_core::workspace_files::list_codex_saved_prompts(workspace_path)
        .map(|prompts| {
            prompts
                .into_iter()
                .map(|prompt| CodexSavedPrompt {
                    name: prompt.name,
                    description: prompt.description,
                    argument_hint: prompt.argument_hint,
                    body: prompt.body,
                    scope: match prompt.scope {
                        alera_core::workspace_files::CodexSavedPromptScope::User => {
                            CodexSavedPromptScope::User
                        }
                        alera_core::workspace_files::CodexSavedPromptScope::Repo => {
                            CodexSavedPromptScope::Repo
                        }
                    },
                })
                .collect()
        })
        .map_err(shared_workspace_file_error)
}

fn shared_workspace_file_error(
    error: alera_core::workspace_files::WorkspaceFileError,
) -> WorkspaceFileError {
    let kind = match error.kind {
        alera_core::workspace_files::WorkspaceFileErrorKind::InvalidPath => {
            WorkspaceFileErrorKind::InvalidPath
        }
        alera_core::workspace_files::WorkspaceFileErrorKind::OutsideWorkspace => {
            WorkspaceFileErrorKind::OutsideWorkspace
        }
        alera_core::workspace_files::WorkspaceFileErrorKind::NotFound => {
            WorkspaceFileErrorKind::NotFound
        }
        alera_core::workspace_files::WorkspaceFileErrorKind::Conflict => {
            WorkspaceFileErrorKind::Conflict
        }
        alera_core::workspace_files::WorkspaceFileErrorKind::Unsupported => {
            WorkspaceFileErrorKind::Unsupported
        }
        alera_core::workspace_files::WorkspaceFileErrorKind::Io => WorkspaceFileErrorKind::Io,
    };
    WorkspaceFileError::new(kind, error.context)
}

pub fn project_workspace_explorer_tree(
    workspace_name: String,
    workspace_path: String,
    directories: Vec<WorkspaceExplorerDirectoryChildren>,
    replacement: Option<WorkspaceExplorerDirectoryChildren>,
) -> WorkspaceExplorerTreeProjection {
    explorer_tree::project_tree(workspace_name, workspace_path, directories, replacement)
}

/// Initialize a retained native tree from the optional Flutter cache once.
pub fn start_workspace_explorer_projection_session(
    workspace_name: String,
    workspace_path: String,
    directories: Vec<WorkspaceExplorerDirectoryChildren>,
) -> Result<WorkspaceExplorerProjectionHandle, WorkspaceFileError> {
    explorer_session::start(workspace_name, workspace_path, directories)
}

/// Update just one directory and return node/metadata deltas, rejecting a
/// stale handle version rather than corrupting a newer native snapshot.
pub fn update_workspace_explorer_projection_session(
    handle: WorkspaceExplorerProjectionHandle,
    replacement: WorkspaceExplorerDirectoryChildren,
) -> Result<WorkspaceExplorerProjectionDelta, WorkspaceFileError> {
    explorer_session::update(handle, replacement)
}

/// Release retained tree memory when an Explorer view resets or unmounts.
pub fn stop_workspace_explorer_projection_session(handle: WorkspaceExplorerProjectionHandle) {
    explorer_session::stop(handle);
}

pub fn start_workspace_explorer_watcher(
    workspace_path: String,
) -> Result<WorkspaceExplorerWatcherHandle, WorkspaceFileError> {
    watcher::start_workspace_explorer_watcher(workspace_path)
}

pub fn update_workspace_explorer_watcher(
    handle: WorkspaceExplorerWatcherHandle,
    watched_relative_paths: Vec<String>,
) -> Result<(), WorkspaceFileError> {
    watcher::update_workspace_explorer_watcher(handle, watched_relative_paths)
}

pub fn watch_workspace_explorer_events(
    handle: WorkspaceExplorerWatcherHandle,
    sink: StreamSink<WorkspaceExplorerWatchBatch>,
) {
    watcher::watch_workspace_explorer_events(handle, sink);
}

pub fn stop_workspace_explorer_watcher(handle: WorkspaceExplorerWatcherHandle) {
    watcher::stop_workspace_explorer_watcher(handle);
}

pub fn start_source_control_watcher(
    workspace_path: String,
) -> Result<SourceControlWatcherHandle, WorkspaceFileError> {
    source_control_watcher::start_source_control_watcher(workspace_path)
}

pub fn watch_source_control_events(
    handle: SourceControlWatcherHandle,
    sink: StreamSink<SourceControlWatchSignal>,
) {
    source_control_watcher::watch_source_control_events(handle, sink);
}

pub fn stop_source_control_watcher(handle: SourceControlWatcherHandle) {
    source_control_watcher::stop_source_control_watcher(handle);
}

// The caller already resolved and checked the regular file and its length.
// Reuse that length instead of fs::read's additional metadata probe. Bound
// the actual read too, in case the file grew between stat and opening it.
fn read_checked_text_bytes(
    path: &Path,
    relative_path: &str,
    metadata: &fs::Metadata,
) -> Result<Vec<u8>, WorkspaceFileError> {
    let file =
        fs::File::open(path).map_err(|error| WorkspaceFileError::from_io(error, relative_path))?;
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take(MAX_TEXT_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| WorkspaceFileError::from_io(error, relative_path))?;
    if bytes.len() as u64 > MAX_TEXT_FILE_BYTES {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::Unsupported,
            relative_path,
        ));
    }
    Ok(bytes)
}

pub fn read_workspace_text_file(
    workspace_path: String,
    relative_path: String,
) -> Result<WorkspaceTextFile, WorkspaceFileError> {
    let root = workspace_root(&workspace_path)?;
    read_workspace_text_file_in_root(&root, &relative_path)
}

// Save already has a canonical workspace root. Reuse it, but resolve the
// target and read the actual disk contents again for authoritative readback.
fn read_workspace_text_file_in_root(
    root: &Path,
    relative_path: &str,
) -> Result<WorkspaceTextFile, WorkspaceFileError> {
    let path = resolve_existing(root, relative_path)?;
    let metadata =
        fs::metadata(&path).map_err(|error| WorkspaceFileError::from_io(error, relative_path))?;
    if !metadata.is_file() {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::Unsupported,
            relative_path,
        ));
    }
    if metadata.len() > MAX_TEXT_FILE_BYTES {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::Unsupported,
            format!("{} exceeds {} bytes", relative_path, MAX_TEXT_FILE_BYTES),
        ));
    }
    let bytes = read_checked_text_bytes(&path, relative_path, &metadata)?;
    if bytes.contains(&0) {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::Unsupported,
            relative_path,
        ));
    }
    let content = String::from_utf8(bytes)
        .map_err(|_| WorkspaceFileError::new(WorkspaceFileErrorKind::Unsupported, relative_path))?;
    let modified_millis = modified_millis(&metadata);
    Ok(WorkspaceTextFile {
        content,
        content_token: content_token(&metadata),
        modified_millis,
        size: metadata.len(),
    })
}

pub fn decode_workspace_text_bytes(
    bytes: Vec<u8>,
    encoding: Option<WorkspaceTextEncoding>,
) -> Result<WorkspaceDecodedText, WorkspaceFileError> {
    decode_workspace_text_bytes_impl(&bytes, encoding)
}

pub fn read_workspace_editor_text_file(
    workspace_path: String,
    relative_path: String,
    tab_size: i32,
    encoding: Option<WorkspaceTextEncoding>,
) -> Result<WorkspaceEditorTextFile, WorkspaceFileError> {
    let root = workspace_root(&workspace_path)?;
    read_workspace_editor_text_file_in_root(&root, &relative_path, tab_size, encoding)
}

fn read_workspace_editor_text_file_in_root(
    root: &Path,
    relative_path: &str,
    tab_size: i32,
    encoding: Option<WorkspaceTextEncoding>,
) -> Result<WorkspaceEditorTextFile, WorkspaceFileError> {
    let path = resolve_existing(root, relative_path)?;
    let metadata =
        fs::metadata(&path).map_err(|error| WorkspaceFileError::from_io(error, relative_path))?;
    if !metadata.is_file() || metadata.len() > MAX_TEXT_FILE_BYTES {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::Unsupported,
            relative_path,
        ));
    }
    let bytes = read_checked_text_bytes(&path, relative_path, &metadata)?;
    let decoded = decode_workspace_text_bytes_impl(&bytes, encoding)?;
    let file = WorkspaceTextFile {
        content: decoded.content,
        content_token: content_token(&metadata),
        modified_millis: modified_millis(&metadata),
        size: metadata.len(),
    };
    Ok(editor_text_file_from_raw(file, tab_size, decoded.encoding))
}

pub fn write_workspace_text_file(
    workspace_path: String,
    relative_path: String,
    content: String,
    expected_content_token: Option<String>,
    overwrite_if_changed: bool,
) -> Result<WorkspaceTextFile, WorkspaceFileError> {
    let root = workspace_root(&workspace_path)?;
    reject_protected(&relative_path)?;
    let path = resolve_existing(&root, &relative_path)?;
    let canonical_relative_path = relative_string(&root, &path)?;
    reject_protected(&canonical_relative_path)?;
    let metadata =
        fs::metadata(&path).map_err(|error| WorkspaceFileError::from_io(error, &relative_path))?;
    if !metadata.is_file() {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::Unsupported,
            relative_path,
        ));
    }
    if !overwrite_if_changed {
        if let Some(expected) = expected_content_token {
            let current = content_token(&metadata);
            if expected != current {
                return Err(WorkspaceFileError::new(
                    WorkspaceFileErrorKind::Conflict,
                    relative_path,
                ));
            }
        }
    }
    fs::write(&path, content.as_bytes())
        .map_err(|error| WorkspaceFileError::from_io(error, &relative_path))?;
    read_workspace_text_file_in_root(&root, &canonical_relative_path)
}

// FRB exposes this as named arguments on the Dart side, so keep the boundary flat.
#[allow(clippy::too_many_arguments)]
pub fn write_workspace_editor_text_file(
    workspace_path: String,
    relative_path: String,
    current_display_content: String,
    original_raw_content: Option<String>,
    original_display_content: Option<String>,
    expected_content_token: Option<String>,
    overwrite_if_changed: bool,
    tab_size: i32,
    encoding: WorkspaceTextEncoding,
) -> Result<WorkspaceEditorTextFile, WorkspaceFileError> {
    let root = workspace_root(&workspace_path)?;
    reject_protected(&relative_path)?;
    let path = resolve_existing(&root, &relative_path)?;
    let canonical_relative_path = relative_string(&root, &path)?;
    reject_protected(&canonical_relative_path)?;
    let metadata =
        fs::metadata(&path).map_err(|error| WorkspaceFileError::from_io(error, &relative_path))?;
    if !metadata.is_file() {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::Unsupported,
            relative_path,
        ));
    }
    if !overwrite_if_changed {
        if let Some(expected) = expected_content_token {
            let current = content_token(&metadata);
            if expected != current {
                return Err(WorkspaceFileError::new(
                    WorkspaceFileErrorKind::Conflict,
                    relative_path,
                ));
            }
        }
    }

    // Native-backed C4 sessions intentionally do not retain duplicate full
    // raw/display Dart Strings. On Save, recover the original tab layout from
    // disk after the content-token check so unchanged lines still preserve
    // tabs exactly without paying that memory cost during normal editing.
    let disk_original = if original_raw_content.is_none() || original_display_content.is_none() {
        Some(read_workspace_editor_text_file_in_root(
            &root,
            &canonical_relative_path,
            tab_size,
            Some(encoding),
        )?)
    } else {
        None
    };
    let original_raw = original_raw_content
        .as_deref()
        .or_else(|| disk_original.as_ref().map(|file| file.raw_content.as_str()));
    let original_display = original_display_content.as_deref().or_else(|| {
        disk_original
            .as_ref()
            .map(|file| file.display_content.as_str())
    });
    let content = encode_workspace_editor_text_for_save(
        &current_display_content,
        original_raw,
        original_display,
    );
    let bytes = encode_workspace_text_bytes_impl(&content, encoding)?;
    fs::write(&path, bytes).map_err(|error| WorkspaceFileError::from_io(error, &relative_path))?;
    read_workspace_editor_text_file_in_root(
        &root,
        &canonical_relative_path,
        tab_size,
        Some(encoding),
    )
}

pub fn create_workspace_file(
    workspace_path: String,
    parent_relative_path: String,
    name: String,
) -> Result<WorkspaceFileEntry, WorkspaceFileError> {
    let root = workspace_root(&workspace_path)?;
    let parent = resolve_existing(&root, &parent_relative_path)?;
    let relative_path = join_relative(&parent_relative_path, &sanitize_name(&name)?)?;
    reject_protected(&relative_path)?;
    let path = resolve_new_child(&root, &parent, &name)?;
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|error| WorkspaceFileError::from_io(error, &relative_path))?;
    entry_for_path(&root, &path, false)?.ok_or_else(|| {
        WorkspaceFileError::new(WorkspaceFileErrorKind::NotFound, relative_path.clone())
    })
}

pub fn create_workspace_directory(
    workspace_path: String,
    parent_relative_path: String,
    name: String,
) -> Result<WorkspaceFileEntry, WorkspaceFileError> {
    let root = workspace_root(&workspace_path)?;
    let parent = resolve_existing(&root, &parent_relative_path)?;
    let relative_path = join_relative(&parent_relative_path, &sanitize_name(&name)?)?;
    reject_protected(&relative_path)?;
    let path = resolve_new_child(&root, &parent, &name)?;
    fs::create_dir(&path).map_err(|error| WorkspaceFileError::from_io(error, &relative_path))?;
    entry_for_path(&root, &path, false)?.ok_or_else(|| {
        WorkspaceFileError::new(WorkspaceFileErrorKind::NotFound, relative_path.clone())
    })
}

pub fn rename_workspace_entry(
    workspace_path: String,
    relative_path: String,
    new_name: String,
) -> Result<WorkspaceFileEntry, WorkspaceFileError> {
    let root = workspace_root(&workspace_path)?;
    reject_protected(&relative_path)?;
    let path = resolve_existing(&root, &relative_path)?;
    let parent = path.parent().ok_or_else(|| {
        WorkspaceFileError::new(WorkspaceFileErrorKind::InvalidPath, relative_path.clone())
    })?;
    let new_name = sanitize_name(&new_name)?;
    let destination = parent.join(&new_name);
    if destination.exists() {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::AlreadyExists,
            new_name,
        ));
    }
    ensure_inside_existing_parent(&root, &destination)?;
    fs::rename(&path, &destination)
        .map_err(|error| WorkspaceFileError::from_io(error, &relative_path))?;
    entry_for_path(&root, &destination, false)?.ok_or_else(|| {
        WorkspaceFileError::new(WorkspaceFileErrorKind::NotFound, relative_path.clone())
    })
}

pub fn copy_workspace_entry(
    workspace_path: String,
    relative_path: String,
    target_parent_relative_path: String,
) -> Result<WorkspaceFileEntry, WorkspaceFileError> {
    let root = workspace_root(&workspace_path)?;
    reject_protected(&relative_path)?;
    let source = resolve_existing_no_follow(&root, &relative_path)?;
    let source_metadata = fs::symlink_metadata(&source)
        .map_err(|error| WorkspaceFileError::from_io(error, &relative_path))?;
    if source_metadata.file_type().is_symlink() {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::Unsupported,
            relative_path,
        ));
    }
    let target_parent = resolve_existing(&root, &target_parent_relative_path)?;
    let name = source.file_name().ok_or_else(|| {
        WorkspaceFileError::new(WorkspaceFileErrorKind::InvalidPath, relative_path.clone())
    })?;
    let destination = unique_copy_destination(&target_parent.join(name));
    ensure_not_descendant(&source, &destination)?;
    copy_recursively(&source, &destination)?;
    entry_for_path(&root, &destination, false)?.ok_or_else(|| {
        WorkspaceFileError::new(WorkspaceFileErrorKind::NotFound, relative_path.clone())
    })
}

pub fn move_workspace_entry(
    workspace_path: String,
    relative_path: String,
    target_parent_relative_path: String,
) -> Result<WorkspaceFileEntry, WorkspaceFileError> {
    let root = workspace_root(&workspace_path)?;
    reject_protected(&relative_path)?;
    let source = resolve_existing_no_follow(&root, &relative_path)?;
    let source_metadata = fs::symlink_metadata(&source)
        .map_err(|error| WorkspaceFileError::from_io(error, &relative_path))?;
    if source_metadata.file_type().is_symlink() {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::Unsupported,
            relative_path,
        ));
    }
    let target_parent = resolve_existing(&root, &target_parent_relative_path)?;
    let name = source.file_name().ok_or_else(|| {
        WorkspaceFileError::new(WorkspaceFileErrorKind::InvalidPath, relative_path.clone())
    })?;
    let destination = target_parent.join(name);
    if destination.exists() {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::AlreadyExists,
            destination.to_string_lossy(),
        ));
    }
    ensure_not_descendant(&source, &destination)?;
    fs::rename(&source, &destination)
        .map_err(|error| WorkspaceFileError::from_io(error, &relative_path))?;
    entry_for_path(&root, &destination, false)?.ok_or_else(|| {
        WorkspaceFileError::new(WorkspaceFileErrorKind::NotFound, relative_path.clone())
    })
}

/// Copies or moves absolute filesystem paths into a workspace directory.
pub fn import_workspace_entries(
    workspace_path: String,
    source_paths: Vec<String>,
    target_parent_relative_path: String,
    move_sources: bool,
) -> Result<Vec<WorkspaceFileEntry>, WorkspaceFileError> {
    let root = workspace_root(&workspace_path)?;
    let target_parent = resolve_existing(&root, &target_parent_relative_path)?;
    if source_paths.is_empty() {
        return Ok(Vec::new());
    }

    let mut imported = Vec::with_capacity(source_paths.len());
    for source_path in source_paths {
        let source = PathBuf::from(&source_path);
        if !source.is_absolute() {
            return Err(WorkspaceFileError::new(
                WorkspaceFileErrorKind::InvalidPath,
                source_path,
            ));
        }
        let metadata = fs::symlink_metadata(&source)
            .map_err(|error| WorkspaceFileError::from_io(error, &source_path))?;
        if metadata.file_type().is_symlink() {
            return Err(WorkspaceFileError::new(
                WorkspaceFileErrorKind::Unsupported,
                source_path,
            ));
        }
        if !metadata.is_file() && !metadata.is_dir() {
            return Err(WorkspaceFileError::new(
                WorkspaceFileErrorKind::Unsupported,
                source_path,
            ));
        }

        let name = source.file_name().ok_or_else(|| {
            WorkspaceFileError::new(WorkspaceFileErrorKind::InvalidPath, source_path.clone())
        })?;
        let requested_destination = target_parent.join(name);
        let destination = if move_sources {
            if requested_destination.exists() {
                return Err(WorkspaceFileError::new(
                    WorkspaceFileErrorKind::AlreadyExists,
                    requested_destination.to_string_lossy(),
                ));
            }
            requested_destination
        } else {
            unique_copy_destination(&requested_destination)
        };
        ensure_not_descendant(&source, &destination)?;

        if move_sources {
            move_external_entry(&source, &destination, &source_path)?;
        } else {
            copy_recursively(&source, &destination)?;
        }
        imported.push(entry_for_path(&root, &destination, false)?.ok_or_else(|| {
            WorkspaceFileError::new(WorkspaceFileErrorKind::NotFound, source_path.clone())
        })?);
    }
    Ok(imported)
}

fn move_external_entry(
    source: &Path,
    destination: &Path,
    source_context: &str,
) -> Result<(), WorkspaceFileError> {
    match fs::rename(source, destination) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::CrossesDevices => {
            copy_recursively(source, destination)?;
            let remove_result = if source.is_dir() {
                fs::remove_dir_all(source)
            } else {
                fs::remove_file(source)
            };
            if let Err(remove_error) = remove_result {
                let _ = if destination.is_dir() {
                    fs::remove_dir_all(destination)
                } else {
                    fs::remove_file(destination)
                };
                return Err(WorkspaceFileError::from_io(remove_error, source_context));
            }
            Ok(())
        }
        Err(error) => Err(WorkspaceFileError::from_io(error, source_context)),
    }
}

pub fn delete_workspace_entry(
    workspace_path: String,
    relative_path: String,
    use_trash: bool,
) -> Result<(), WorkspaceFileError> {
    let root = workspace_root(&workspace_path)?;
    reject_protected(&relative_path)?;
    let path = resolve_existing_no_follow(&root, &relative_path)?;
    if use_trash && trash::delete(&path).is_ok() {
        return Ok(());
    }
    let metadata = fs::symlink_metadata(&path)
        .map_err(|error| WorkspaceFileError::from_io(error, &relative_path))?;
    if metadata.is_dir() && !metadata.file_type().is_symlink() {
        fs::remove_dir_all(&path)
            .map_err(|error| WorkspaceFileError::from_io(error, &relative_path))
    } else {
        fs::remove_file(&path).map_err(|error| WorkspaceFileError::from_io(error, &relative_path))
    }
}

fn workspace_root(workspace_path: &str) -> Result<PathBuf, WorkspaceFileError> {
    dunce::canonicalize(workspace_path)
        .map_err(|error| WorkspaceFileError::from_io(error, workspace_path))
}

fn resolve_existing(root: &Path, relative_path: &str) -> Result<PathBuf, WorkspaceFileError> {
    let path = root.join(relative_components(relative_path)?);
    let canonical = dunce::canonicalize(&path)
        .map_err(|error| WorkspaceFileError::from_io(error, relative_path))?;
    if !canonical.starts_with(root) {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::OutsideWorkspace,
            relative_path,
        ));
    }
    Ok(canonical)
}

fn resolve_existing_no_follow(
    root: &Path,
    relative_path: &str,
) -> Result<PathBuf, WorkspaceFileError> {
    let path = root.join(relative_components(relative_path)?);
    let parent = path.parent().ok_or_else(|| {
        WorkspaceFileError::new(WorkspaceFileErrorKind::InvalidPath, relative_path)
    })?;
    let canonical_parent = dunce::canonicalize(parent)
        .map_err(|error| WorkspaceFileError::from_io(error, relative_path))?;
    if !canonical_parent.starts_with(root) {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::OutsideWorkspace,
            relative_path,
        ));
    }
    fs::symlink_metadata(&path)
        .map_err(|error| WorkspaceFileError::from_io(error, relative_path))?;
    Ok(path)
}

fn resolve_new_child(
    root: &Path,
    parent: &Path,
    name: &str,
) -> Result<PathBuf, WorkspaceFileError> {
    let name = sanitize_name(name)?;
    let destination = parent.join(name);
    ensure_inside_existing_parent(root, &destination)?;
    Ok(destination)
}

fn ensure_inside_existing_parent(
    root: &Path,
    destination: &Path,
) -> Result<(), WorkspaceFileError> {
    let parent = destination.parent().ok_or_else(|| {
        WorkspaceFileError::new(
            WorkspaceFileErrorKind::InvalidPath,
            destination.to_string_lossy(),
        )
    })?;
    let canonical_parent = dunce::canonicalize(parent)
        .map_err(|error| WorkspaceFileError::from_io(error, parent.to_string_lossy()))?;
    if !canonical_parent.starts_with(root) {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::OutsideWorkspace,
            destination.to_string_lossy(),
        ));
    }
    Ok(())
}

fn relative_components(relative_path: &str) -> Result<PathBuf, WorkspaceFileError> {
    if relative_path.trim().is_empty() {
        return Ok(PathBuf::new());
    }
    let path = Path::new(relative_path);
    if path.is_absolute() {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::InvalidPath,
            relative_path,
        ));
    }
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => out.push(part),
            Component::CurDir => {}
            _ => {
                return Err(WorkspaceFileError::new(
                    WorkspaceFileErrorKind::InvalidPath,
                    relative_path,
                ));
            }
        }
    }
    Ok(out)
}

fn sanitize_name(name: &str) -> Result<String, WorkspaceFileError> {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed == "."
        || trimmed == ".."
    {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::InvalidPath,
            name,
        ));
    }
    Ok(trimmed.to_string())
}

fn reject_protected(relative_path: &str) -> Result<(), WorkspaceFileError> {
    if is_protected_relative_path(relative_path) {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::ProtectedPath,
            relative_path,
        ));
    }
    Ok(())
}

fn is_protected_relative_path(relative_path: &str) -> bool {
    relative_path
        .split('/')
        .any(|component| PROTECTED_NAMES.contains(&component))
}

fn is_protected_child_name(name: &std::ffi::OsStr) -> bool {
    name.to_str()
        .is_some_and(|name| PROTECTED_NAMES.contains(&name))
}

fn is_protected_child_path(path: &Path) -> bool {
    path.file_name().is_some_and(is_protected_child_name)
}

// One canonical parent per listing. The optimized path is read-only and
// requires an exact OS-string parent match; unusual spellings and entries
// from a different parent retain the full existing relative-path checks.
struct ListingRelativePrefix<'a> {
    directory: &'a Path,
    prefix: String,
    protected: bool,
}

impl<'a> ListingRelativePrefix<'a> {
    fn new(root: &Path, directory: &'a Path) -> Result<Self, WorkspaceFileError> {
        let mut prefix = relative_string(root, directory)?;
        let protected = is_protected_relative_path(&prefix);
        if !prefix.is_empty() {
            prefix.push('/');
        }
        Ok(Self {
            directory,
            prefix,
            protected,
        })
    }
}

fn listing_relative_path(
    root: &Path,
    path: &Path,
    name: &str,
    prefix: Option<&ListingRelativePrefix<'_>>,
) -> Result<Option<String>, WorkspaceFileError> {
    if let Some(prefix) = prefix {
        if path
            .parent()
            .is_some_and(|parent| parent.as_os_str() == prefix.directory.as_os_str())
        {
            if prefix.protected || is_protected_relative_path(name) {
                return Ok(None);
            }
            let mut relative = String::with_capacity(prefix.prefix.len() + name.len());
            relative.push_str(&prefix.prefix);
            relative.push_str(name);
            return Ok(Some(relative));
        }
    }
    let relative = relative_string(root, path)?;
    Ok((!is_protected_relative_path(&relative)).then_some(relative))
}
fn entry_for_path(
    root: &Path,
    path: &Path,
    hide_ignored: bool,
) -> Result<Option<WorkspaceFileEntry>, WorkspaceFileError> {
    entry_for_path_filtered(root, path, hide_ignored, false, None, None)
}

fn entry_for_path_filtered(
    root: &Path,
    path: &Path,
    hide_ignored: bool,
    hide_hidden: bool,
    enumerated_metadata: Option<fs::Metadata>,
    listing_prefix: Option<&ListingRelativePrefix<'_>>,
) -> Result<Option<WorkspaceFileEntry>, WorkspaceFileError> {
    let metadata = match enumerated_metadata {
        Some(metadata) => metadata,
        None => fs::symlink_metadata(path)
            .map_err(|error| WorkspaceFileError::from_io(error, path.to_string_lossy()))?,
    };
    let Some(name) = path
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
    else {
        return Ok(None);
    };
    let is_hidden = is_hidden_entry(&name, &metadata);
    if hide_hidden && is_hidden {
        return Ok(None);
    }
    let Some(relative_path) = listing_relative_path(root, path, &name, listing_prefix)? else {
        return Ok(None);
    };
    let file_type = metadata.file_type();
    let is_symlink = file_type.is_symlink();
    let kind = if is_symlink {
        WorkspaceFileKind::Symlink
    } else if metadata.is_dir() {
        WorkspaceFileKind::Directory
    } else if metadata.is_file() {
        WorkspaceFileKind::File
    } else {
        WorkspaceFileKind::Other
    };
    let has_children_hint = if matches!(kind, WorkspaceFileKind::Directory) {
        if hide_ignored {
            match listing::hide_ignored_directory_kind(path) {
                listing::HideIgnoredDirectoryKind::Listable
                | listing::HideIgnoredDirectoryKind::Unknown => true,
                listing::HideIgnoredDirectoryKind::Empty => false,
                listing::HideIgnoredDirectoryKind::IgnoredOnly => return Ok(None),
            }
        } else {
            listing::has_unprotected_child(path).unwrap_or(false)
        }
    } else {
        false
    };
    let size = metadata.len();
    let modified_millis = modified_millis(&metadata);
    Ok(Some(WorkspaceFileEntry {
        relative_path,
        name,
        kind,
        size,
        modified_millis,
        content_token: format!("{size}:{modified_millis}"),
        is_ignored: false,
        is_hidden,
        is_symlink,
        is_protected: false,
        has_children_hint,
        git_status: None,
    }))
}

fn is_hidden_entry(name: &str, metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;

        let _ = name;
        const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
        metadata.file_attributes() & FILE_ATTRIBUTE_HIDDEN != 0
    }
    #[cfg(not(windows))]
    {
        let _ = metadata;
        name.starts_with('.')
    }
}

fn relative_string(root: &Path, path: &Path) -> Result<String, WorkspaceFileError> {
    let relative = path.strip_prefix(root).map_err(|_| {
        WorkspaceFileError::new(
            WorkspaceFileErrorKind::OutsideWorkspace,
            path.to_string_lossy(),
        )
    })?;
    // Components already borrow the original OS string. Append their
    // lossy UTF-8 views directly, avoiding a Vec and an owned String per
    // component before joining. Keep the existing non-normal-component
    // policy and platform-specific path parsing exactly as before.
    let mut parts = relative
        .components()
        .filter_map(|component| match component {
            Component::Normal(part) => Some(part),
            _ => None,
        });
    let Some(first) = parts.next() else {
        return Ok(String::new());
    };
    let mut result = String::with_capacity(relative.as_os_str().len());
    result.push_str(&first.to_string_lossy());
    for part in parts {
        result.push('/');
        result.push_str(&part.to_string_lossy());
    }
    Ok(result)
}

fn join_relative(parent: &str, name: &str) -> Result<String, WorkspaceFileError> {
    let parent = parent.trim_matches('/');
    if parent.is_empty() {
        Ok(name.to_string())
    } else {
        Ok(format!("{parent}/{name}"))
    }
}

fn modified_millis(metadata: &fs::Metadata) -> i64 {
    metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_millis().min(i64::MAX as u128) as i64)
        .unwrap_or(0)
}

fn content_token(metadata: &fs::Metadata) -> String {
    format!("{}:{}", metadata.len(), modified_millis(metadata))
}

fn unique_copy_destination(initial: &Path) -> PathBuf {
    if !initial.exists() {
        return initial.to_path_buf();
    }
    let parent = initial.parent().unwrap_or_else(|| Path::new(""));
    let stem = initial
        .file_stem()
        .map(|stem| stem.to_string_lossy().to_string())
        .unwrap_or_else(|| "item".to_string());
    let extension = initial
        .extension()
        .map(|extension| format!(".{}", extension.to_string_lossy()))
        .unwrap_or_default();
    let mut index = 1;
    loop {
        let suffix = if index == 1 {
            COPY_SUFFIX.to_string()
        } else {
            format!("{COPY_SUFFIX} {index}")
        };
        let candidate = parent.join(format!("{stem}{suffix}{extension}"));
        if !candidate.exists() {
            return candidate;
        }
        index += 1;
    }
}

fn ensure_not_descendant(source: &Path, destination: &Path) -> Result<(), WorkspaceFileError> {
    let canonical_source = dunce::canonicalize(source)
        .map_err(|error| WorkspaceFileError::from_io(error, source.to_string_lossy()))?;
    let canonical_parent = destination
        .parent()
        .and_then(|parent| dunce::canonicalize(parent).ok())
        .unwrap_or_else(|| destination.to_path_buf());
    if canonical_parent.starts_with(&canonical_source) {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::InvalidPath,
            destination.to_string_lossy(),
        ));
    }
    Ok(())
}

fn copy_recursively(source: &Path, destination: &Path) -> Result<(), WorkspaceFileError> {
    let metadata = fs::symlink_metadata(source)
        .map_err(|error| WorkspaceFileError::from_io(error, source.to_string_lossy()))?;
    if metadata.file_type().is_symlink() {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::Unsupported,
            source.to_string_lossy(),
        ));
    }
    if metadata.is_dir() {
        fs::create_dir(destination)
            .map_err(|error| WorkspaceFileError::from_io(error, destination.to_string_lossy()))?;
        for result in fs::read_dir(source)
            .map_err(|error| WorkspaceFileError::from_io(error, source.to_string_lossy()))?
        {
            let entry = result
                .map_err(|error| WorkspaceFileError::from_io(error, source.to_string_lossy()))?;
            copy_recursively(&entry.path(), &destination.join(entry.file_name()))?;
        }
    } else if metadata.is_file() {
        fs::copy(source, destination)
            .map_err(|error| WorkspaceFileError::from_io(error, source.to_string_lossy()))?;
    } else {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::Unsupported,
            source.to_string_lossy(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn relative_string_before_streaming(
        root: &Path,
        path: &Path,
    ) -> Result<String, WorkspaceFileError> {
        let relative = path.strip_prefix(root).map_err(|_| {
            WorkspaceFileError::new(
                WorkspaceFileErrorKind::OutsideWorkspace,
                path.to_string_lossy(),
            )
        })?;
        Ok(relative
            .components()
            .filter_map(|component| match component {
                Component::Normal(part) => Some(part.to_string_lossy().to_string()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("/"))
    }

    #[test]
    fn streaming_relative_paths_match_previous_component_policy() {
        let root = PathBuf::from("workspace");
        let mut paths = vec![
            root.clone(),
            root.join("file.txt"),
            root.join("a/b/c.txt"),
            root.join("a//./b/../file.txt"),
            root.join("./../."),
            root.join("space name/中文/🚀.rs"),
            root.join("a\\b.txt"),
            root.join(".git/info/exclude"),
            PathBuf::from("workspace-other/file.txt"),
            PathBuf::from("elsewhere"),
        ];
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStringExt;
            paths.push(root.join(std::ffi::OsString::from_vec(vec![b'x', 0xff, b'y'])));
        }
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStringExt;
            paths.push(root.join(std::ffi::OsString::from_wide(&[0x78, 0xd800, 0x79])));
            let drive_root = Path::new(r"C:\workspace");
            for path in [
                r"C:\workspace",
                r"C:\workspace\a\b.txt",
                r"C:\workspace/a//b.txt",
                r"C:\workspace\..\outside",
                r"D:\workspace\file.txt",
            ] {
                paths.push(PathBuf::from(path));
                let expected = relative_string_before_streaming(drive_root, Path::new(path));
                let actual = relative_string(drive_root, Path::new(path));
                match (expected, actual) {
                    (Ok(expected), Ok(actual)) => assert_eq!(actual, expected),
                    (Err(expected), Err(actual)) => {
                        assert_eq!(actual.kind, expected.kind);
                        assert_eq!(actual.context, expected.context);
                    }
                    (expected, actual) => panic!("mismatch for {path}: {expected:?} vs {actual:?}"),
                }
            }
        }
        for path in paths {
            let expected = relative_string_before_streaming(&root, &path);
            let actual = relative_string(&root, &path);
            match (expected, actual) {
                (Ok(expected), Ok(actual)) => assert_eq!(actual, expected, "{path:?}"),
                (Err(expected), Err(actual)) => {
                    assert_eq!(actual.kind, expected.kind);
                    assert_eq!(actual.context, expected.context);
                }
                (expected, actual) => panic!("mismatch for {path:?}: {expected:?} vs {actual:?}"),
            }
        }
        assert_eq!(relative_string(&root, &root).unwrap(), "");
        assert_eq!(relative_string(&root, &root.join("a/b")).unwrap(), "a/b");
    }

    #[test]
    #[ignore = "relative path conversion performance benchmark"]
    fn benchmark_streaming_relative_paths() {
        use std::hint::black_box;
        use std::time::{Duration, Instant};

        let root = PathBuf::from("workspace");
        const COUNT: usize = 40_000;
        for depth in [0, 3, 8] {
            let mut directory = root.clone();
            for level in 0..depth {
                directory.push(format!("directory-{level}"));
            }
            let paths: Vec<_> = (0..COUNT)
                .map(|index| {
                    if index % 7 == 0 {
                        directory.join(format!("unicode-中文-{index:05}.rs"))
                    } else {
                        directory.join(format!("file-{index:05}.txt"))
                    }
                })
                .collect();
            for path in &paths {
                assert_eq!(
                    relative_string(&root, path).unwrap(),
                    relative_string_before_streaming(&root, path).unwrap()
                );
            }

            let measure = |optimized| {
                let start = Instant::now();
                for _ in 0..4 {
                    for path in &paths {
                        let result = if optimized {
                            relative_string(black_box(&root), black_box(path))
                        } else {
                            relative_string_before_streaming(black_box(&root), black_box(path))
                        };
                        black_box(result.unwrap());
                    }
                }
                start.elapsed()
            };
            measure(false);
            measure(true);
            let mut before = Vec::new();
            let mut after = Vec::new();
            for round in 0..9 {
                for optimized in if round % 2 == 0 {
                    [false, true]
                } else {
                    [true, false]
                } {
                    let elapsed = measure(optimized);
                    if optimized {
                        after.push(elapsed);
                    } else {
                        before.push(elapsed);
                    }
                }
            }
            fn median_ms(values: &mut [Duration]) -> f64 {
                values.sort();
                values[values.len() / 2].as_secs_f64() * 250.0
            }
            let before = median_ms(&mut before);
            let after = median_ms(&mut after);
            println!("relative paths: depth={depth} rows={COUNT} before_ms={before:.3} after_ms={after:.3} speedup={:.2}x", before / after);
        }
    }
    #[test]
    fn listing_prefix_preserves_relative_paths_and_protected_ancestors() {
        let root = PathBuf::from("workspace");
        for parent in [
            "",
            "a/b/c",
            ".git/objects",
            "a/.hg/store",
            "a/.svn",
            "a/.GIT",
            "a/\u{4e2d}\u{6587}",
        ] {
            let directory = if parent.is_empty() {
                root.clone()
            } else {
                root.join(parent)
            };
            let prefix = ListingRelativePrefix::new(&root, &directory).unwrap();
            let mut paths = vec![
                directory.join("file.txt"),
                directory.join(".git"),
                directory.join(".svn"),
                directory.join("space \u{1f680}.txt"),
                directory.join("a\\b.txt"),
                directory.join("nested/file.txt"),
                directory.join("../elsewhere/file.txt"),
                root.join("other/file.txt"),
                PathBuf::from("workspace-other/file.txt"),
            ];
            #[cfg(unix)]
            {
                use std::os::unix::ffi::OsStringExt;
                paths.push(directory.join(std::ffi::OsString::from_vec(vec![b'x', 0xff, b'y'])));
            }
            #[cfg(windows)]
            {
                use std::os::windows::ffi::OsStringExt;
                paths.push(directory.join(std::ffi::OsString::from_wide(&[0x78, 0xd800, 0x79])));
            }
            for path in paths {
                let name = path.file_name().unwrap().to_string_lossy();
                let expected = listing_relative_path(&root, &path, &name, None);
                let actual = listing_relative_path(&root, &path, &name, Some(&prefix));
                match (expected, actual) {
                    (Ok(expected), Ok(actual)) => assert_eq!(actual, expected, "{path:?}"),
                    (Err(expected), Err(actual)) => {
                        assert_eq!(actual.kind, expected.kind);
                        assert_eq!(actual.context, expected.context);
                    }
                    (expected, actual) => {
                        panic!("mismatch for {path:?}: {expected:?} vs {actual:?}")
                    }
                }
            }
        }
    }

    #[test]
    #[ignore = "directory prefix conversion performance benchmark"]
    fn benchmark_listing_relative_prefix() {
        use std::hint::black_box;
        use std::time::{Duration, Instant};
        let root = std::env::current_dir().unwrap().join("workspace");
        const COUNT: usize = 40_000;
        for depth in [0, 3, 8] {
            let mut directory = root.clone();
            for level in 0..depth {
                directory.push(format!("directory-{level}"));
            }
            let prefix = ListingRelativePrefix::new(&root, &directory).unwrap();
            let paths: Vec<_> = (0..COUNT)
                .map(|index| {
                    let name = if index % 7 == 0 {
                        format!("unicode-\u{4e2d}\u{6587}-{index:05}.rs")
                    } else {
                        format!("file-{index:05}.txt")
                    };
                    let path = directory.join(&name);
                    (path, name)
                })
                .collect();
            for (path, name) in &paths {
                assert_eq!(
                    listing_relative_path(&root, path, name, None).unwrap(),
                    listing_relative_path(&root, path, name, Some(&prefix)).unwrap(),
                );
            }
            let measure = |optimized| {
                let start = Instant::now();
                for _ in 0..4 {
                    for (path, name) in &paths {
                        let result = listing_relative_path(
                            black_box(&root),
                            black_box(path),
                            black_box(name),
                            if optimized {
                                Some(black_box(&prefix))
                            } else {
                                None
                            },
                        )
                        .unwrap();
                        black_box(result);
                    }
                }
                start.elapsed()
            };
            measure(false);
            measure(true);
            let mut before = Vec::new();
            let mut after = Vec::new();
            for round in 0..9 {
                for optimized in if round % 2 == 0 {
                    [false, true]
                } else {
                    [true, false]
                } {
                    let elapsed = measure(optimized);
                    if optimized {
                        after.push(elapsed);
                    } else {
                        before.push(elapsed);
                    }
                }
            }
            fn median_ms(values: &mut [Duration]) -> f64 {
                values.sort();
                values[values.len() / 2].as_secs_f64() * 250.0
            }
            let before = median_ms(&mut before);
            let after = median_ms(&mut after);
            println!("listing prefix: depth={depth} rows={COUNT} before_ms={before:.3} after_ms={after:.3} speedup={:.2}x", before / after);
        }
    }
    #[test]
    fn shared_core_conflict_is_preserved_for_desktop_file_errors() {
        let conflict = alera_core::workspace_files::WorkspaceFileError {
            kind: alera_core::workspace_files::WorkspaceFileErrorKind::Conflict,
            context: "the file changed on disk".into(),
        };
        let mapped = shared_workspace_file_error(conflict);
        assert_eq!(mapped.kind, WorkspaceFileErrorKind::Conflict);
        assert_eq!(mapped.context, "the file changed on disk");
    }

    #[test]
    fn native_watchers_can_start_and_stop_repeatedly_without_pending_events() {
        use std::sync::mpsc;
        use std::time::Duration;

        let workspace = tempfile::tempdir().expect("workspace");
        let path = workspace_path(&workspace);
        let (done_tx, done_rx) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            for _ in 0..5 {
                let explorer = start_workspace_explorer_watcher(path.clone())
                    .expect("start real Explorer watcher");
                let source_control = start_source_control_watcher(path.clone())
                    .expect("start real source control watcher");
                stop_workspace_explorer_watcher(explorer);
                stop_source_control_watcher(source_control);
            }
            done_tx.send(()).unwrap();
        });
        done_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("all real watcher workers stopped");
        worker.join().unwrap();
    }

    fn workspace_path(dir: &tempfile::TempDir) -> String {
        dir.path().to_string_lossy().to_string()
    }

    fn error_kind<T>(result: Result<T, WorkspaceFileError>) -> WorkspaceFileErrorKind {
        match result {
            Ok(_) => panic!("expected workspace file error"),
            Err(error) => error.kind,
        }
    }

    fn create_file_symlink(source: &Path, link: &Path) -> io::Result<()> {
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(source, link)
        }
        #[cfg(windows)]
        {
            std::os::windows::fs::symlink_file(source, link)
        }
    }

    fn test_entry(
        relative_path: &str,
        kind: WorkspaceFileKind,
        has_children_hint: bool,
    ) -> WorkspaceFileEntry {
        WorkspaceFileEntry {
            relative_path: relative_path.to_string(),
            name: relative_path
                .split('/')
                .next_back()
                .unwrap_or(relative_path)
                .to_string(),
            kind,
            size: 0,
            modified_millis: 0,
            content_token: format!("{relative_path}:token"),
            is_ignored: false,
            is_hidden: false,
            is_symlink: false,
            is_protected: false,
            has_children_hint,
            git_status: None,
        }
    }

    #[test]
    fn project_workspace_explorer_tree_adds_lazy_placeholders_and_bindings() {
        let projection = project_workspace_explorer_tree(
            "alera".to_string(),
            "/repo/alera".to_string(),
            Vec::new(),
            Some(WorkspaceExplorerDirectoryChildren {
                relative_path: String::new(),
                children: vec![
                    test_entry("src", WorkspaceFileKind::Directory, true),
                    test_entry("readme.md", WorkspaceFileKind::File, false),
                ],
            }),
        );

        let node_ids = projection
            .nodes
            .iter()
            .map(|node| node.id.as_str())
            .collect::<Vec<_>>();
        assert!(node_ids.contains(&"workspace-root"));
        assert!(node_ids.contains(&"path:src"));
        assert!(node_ids.contains(&"path:readme.md"));
        assert!(node_ids.contains(&"__alera_placeholder__:src"));
        assert!(projection
            .entry_bindings
            .iter()
            .any(|binding| binding.node_id == "path:src" && binding.relative_path == "src"));
    }

    #[test]
    fn project_workspace_explorer_tree_prunes_stale_expanded_subtrees() {
        let projection = project_workspace_explorer_tree(
            "alera".to_string(),
            "/repo/alera".to_string(),
            vec![
                WorkspaceExplorerDirectoryChildren {
                    relative_path: String::new(),
                    children: vec![test_entry("src", WorkspaceFileKind::Directory, true)],
                },
                WorkspaceExplorerDirectoryChildren {
                    relative_path: "src".to_string(),
                    children: vec![test_entry("src/main.dart", WorkspaceFileKind::File, false)],
                },
            ],
            Some(WorkspaceExplorerDirectoryChildren {
                relative_path: String::new(),
                children: Vec::new(),
            }),
        );

        assert_eq!(projection.directories.len(), 1);
        assert!(projection.directories[0].relative_path.is_empty());
        assert!(projection.directories[0].children.is_empty());
        assert!(!projection
            .nodes
            .iter()
            .any(|node| node.id == "path:src" || node.id == "path:src/main.dart"));
    }

    #[cfg(windows)]
    #[test]
    fn list_workspace_children_marks_windows_hidden_attribute() {
        use std::process::Command;

        let workspace = tempfile::tempdir().expect("tempdir");
        let hidden_path = workspace.path().join("hidden.txt");
        fs::write(&hidden_path, "hidden").expect("write hidden file");
        // Test fixture: it runs from a console, so the console-window
        // suppression in `alera_core::child_process` does not apply.
        #[allow(clippy::disallowed_methods)]
        let status = Command::new("attrib")
            .arg("+H")
            .arg(&hidden_path)
            .status()
            .expect("set hidden attribute");
        assert!(status.success());

        let entries =
            list_workspace_children(workspace_path(&workspace), String::new(), false, false)
                .unwrap();
        let hidden = entries
            .iter()
            .find(|entry| entry.name == "hidden.txt")
            .expect("hidden file remains listable");
        assert!(hidden.is_hidden);
    }

    #[test]
    fn list_workspace_children_filters_hidden_entries_when_requested() {
        let workspace = tempfile::tempdir().expect("tempdir");
        let hidden_name = if cfg!(windows) {
            "hidden.txt"
        } else {
            ".hidden"
        };
        let hidden_path = workspace.path().join(hidden_name);
        fs::write(&hidden_path, "hidden").expect("write hidden file");
        fs::write(workspace.path().join("visible.txt"), "visible").expect("write visible file");

        #[cfg(windows)]
        {
            use std::process::Command;

            #[allow(clippy::disallowed_methods)]
            let status = Command::new("attrib")
                .arg("+H")
                .arg(&hidden_path)
                .status()
                .expect("set hidden attribute");
            assert!(status.success());
        }

        let filtered =
            list_workspace_children(workspace_path(&workspace), String::new(), false, true)
                .unwrap();
        let filtered_names = filtered
            .iter()
            .map(|entry| entry.name.as_str())
            .collect::<Vec<_>>();
        assert_eq!(filtered_names, vec!["visible.txt"]);

        let shown =
            list_workspace_children(workspace_path(&workspace), String::new(), false, false)
                .unwrap();
        let shown_names = shown
            .iter()
            .map(|entry| entry.name.as_str())
            .collect::<Vec<_>>();
        assert!(shown_names.contains(&hidden_name));
        assert!(shown_names.contains(&"visible.txt"));
    }

    #[test]
    fn list_workspace_children_omits_git_status_outside_git_repositories() {
        let workspace = tempfile::tempdir().expect("tempdir");
        fs::write(workspace.path().join("note.txt"), "note").expect("write note");

        let entries =
            list_workspace_children(workspace_path(&workspace), String::new(), false, false)
                .unwrap();

        assert_eq!(
            entries
                .iter()
                .find(|entry| entry.name == "note.txt")
                .unwrap()
                .git_status,
            None
        );
    }

    #[test]
    fn list_workspace_children_leaves_git_status_to_the_git_backend() {
        let workspace = tempfile::tempdir().expect("tempdir");
        fs::write(workspace.path().join("note.txt"), "one").expect("write note");

        let entries =
            list_workspace_children(workspace_path(&workspace), String::new(), false, false)
                .unwrap();

        assert_eq!(entries[0].git_status, None);
    }

    #[test]
    fn rejects_parent_relative_paths_before_touching_the_filesystem() {
        let workspace = tempfile::tempdir().expect("tempdir");

        let kind = error_kind(list_workspace_children(
            workspace_path(&workspace),
            "../outside".to_string(),
            false,
            false,
        ));

        assert_eq!(kind, WorkspaceFileErrorKind::InvalidPath);
    }

    #[test]
    fn pinned_workspace_root_reads_fresh_content_and_rechecks_target_scope() {
        let workspace = tempfile::tempdir().expect("tempdir");
        let outside = tempfile::tempdir().expect("outside");
        let root = workspace_root(&workspace_path(&workspace)).expect("root");
        let path = root.join("file.txt");
        fs::write(&path, b"first").expect("initial file");
        let first = read_workspace_text_file_in_root(&root, "file.txt").expect("first read");
        fs::write(&path, b"\tsecond revision\n").expect("external edit");
        let second = read_workspace_editor_text_file_in_root(&root, "file.txt", 4, None)
            .expect("fresh read");
        assert_eq!(second.raw_content, "\tsecond revision\n");
        assert_eq!(second.display_content, "    second revision\n");
        assert_ne!(first.content_token, second.content_token);

        fs::remove_file(&path).expect("remove target");
        let secret = outside.path().join("secret.txt");
        fs::write(&secret, b"outside").expect("outside fixture");
        // Windows may not allow symlink creation for the current process.
        if create_file_symlink(&secret, &path).is_ok() {
            assert_eq!(
                error_kind(read_workspace_text_file_in_root(&root, "file.txt")),
                WorkspaceFileErrorKind::OutsideWorkspace
            );
            assert_eq!(
                error_kind(read_workspace_editor_text_file_in_root(
                    &root, "file.txt", 4, None
                )),
                WorkspaceFileErrorKind::OutsideWorkspace
            );
        }
    }

    #[test]
    fn checked_text_read_rejects_files_that_grow_after_metadata_probe() {
        let workspace = tempfile::tempdir().expect("tempdir");
        let path = workspace.path().join("growing.txt");
        fs::write(&path, b"old").expect("write initial file");
        let metadata = fs::metadata(&path).expect("initial metadata");
        let file = fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .expect("open");
        file.set_len(MAX_TEXT_FILE_BYTES + 1).expect("grow file");
        assert_eq!(
            error_kind(read_checked_text_bytes(&path, "growing.txt", &metadata)),
            WorkspaceFileErrorKind::Unsupported
        );
    }

    #[test]
    fn checked_text_read_accepts_exact_size_limit_and_empty_files() {
        let workspace = tempfile::tempdir().expect("tempdir");
        let path = workspace.path().join("size.txt");
        fs::write(&path, b"").expect("empty file");
        let metadata = fs::metadata(&path).expect("metadata");
        assert!(read_checked_text_bytes(&path, "size.txt", &metadata)
            .unwrap()
            .is_empty());
        fs::write(&path, vec![b'a'; MAX_TEXT_FILE_BYTES as usize]).expect("limit file");
        let metadata = fs::metadata(&path).expect("metadata");
        let bytes = read_checked_text_bytes(&path, "size.txt", &metadata).unwrap();
        assert_eq!(bytes.len() as u64, MAX_TEXT_FILE_BYTES);
        assert!(bytes.iter().all(|byte| *byte == b'a'));
    }

    #[test]
    fn read_workspace_editor_text_file_returns_raw_and_display_content() {
        let workspace = tempfile::tempdir().expect("tempdir");
        fs::write(workspace.path().join("main.dart"), "\tvoid main() {}\n").expect("write file");

        let file = read_workspace_editor_text_file(
            workspace_path(&workspace),
            "main.dart".to_string(),
            4,
            None,
        )
        .expect("read editor file");

        assert_eq!(file.raw_content, "\tvoid main() {}\n");
        assert_eq!(file.display_content, "    void main() {}\n");
        assert_eq!(file.size, 16);
        assert_eq!(file.encoding, WorkspaceTextEncoding::Utf8);
    }

    #[test]
    fn write_workspace_editor_text_file_preserves_raw_tabs_on_unchanged_lines() {
        let workspace = tempfile::tempdir().expect("tempdir");
        fs::write(
            workspace.path().join("main.dart"),
            "\talpha\n\tbeta\n\tgamma\n",
        )
        .expect("write file");
        let initial = read_workspace_editor_text_file(
            workspace_path(&workspace),
            "main.dart".to_string(),
            4,
            None,
        )
        .expect("read editor file");
        let encoding = initial.encoding;

        let saved = write_workspace_editor_text_file(
            workspace_path(&workspace),
            "main.dart".to_string(),
            "    alpha\n    beta changed\n    gamma\n".to_string(),
            Some(initial.raw_content),
            Some(initial.display_content),
            Some(initial.content_token),
            false,
            4,
            encoding,
        )
        .expect("save editor file");

        assert_eq!(
            fs::read_to_string(workspace.path().join("main.dart")).unwrap(),
            "\talpha\n    beta changed\n\tgamma\n"
        );
        assert_eq!(
            saved.display_content,
            "    alpha\n    beta changed\n    gamma\n"
        );
    }

    #[test]
    fn write_workspace_editor_text_file_recovers_original_tabs_for_native_backed_save() {
        let workspace = tempfile::tempdir().expect("tempdir");
        fs::write(
            workspace.path().join("main.dart"),
            "\talpha\n\tbeta\n\tgamma\n",
        )
        .expect("write file");
        let initial = read_workspace_editor_text_file(
            workspace_path(&workspace),
            "main.dart".to_string(),
            4,
            None,
        )
        .expect("read editor file");
        let encoding = initial.encoding;
        let token = initial.content_token;

        let saved = write_workspace_editor_text_file(
            workspace_path(&workspace),
            "main.dart".to_string(),
            "    alpha\n    beta changed\n    gamma\n".to_string(),
            None,
            None,
            Some(token),
            false,
            4,
            encoding,
        )
        .expect("save native-backed editor file");

        assert_eq!(
            fs::read_to_string(workspace.path().join("main.dart")).unwrap(),
            "\talpha\n    beta changed\n\tgamma\n"
        );
        assert_eq!(
            saved.display_content,
            "    alpha\n    beta changed\n    gamma\n"
        );
    }

    #[test]
    fn read_and_write_large_workspace_editor_text_file_smoke() {
        let workspace = tempfile::tempdir().expect("tempdir");
        let mut raw = String::with_capacity(2 * 1024 * 1024);
        while raw.len() < 2 * 1024 * 1024 {
            raw.push_str("\talpha\n\tbeta\n\tgamma\n");
        }
        fs::write(workspace.path().join("large.txt"), &raw).expect("write large file");

        let loaded = read_workspace_editor_text_file(
            workspace_path(&workspace),
            "large.txt".to_string(),
            4,
            None,
        )
        .expect("read large editor file");

        assert!(loaded.raw_content.starts_with('\t'));
        assert!(loaded.display_content.starts_with("    "));
        let encoding = loaded.encoding;

        let saved = write_workspace_editor_text_file(
            workspace_path(&workspace),
            "large.txt".to_string(),
            loaded.display_content.clone(),
            Some(loaded.raw_content),
            Some(loaded.display_content),
            Some(loaded.content_token),
            false,
            4,
            encoding,
        )
        .expect("save large editor file");

        assert_eq!(saved.raw_content, raw);
    }

    #[test]
    fn editor_auto_detects_big5_and_preserves_encoding_on_save() {
        let workspace = tempfile::tempdir().expect("tempdir");
        let (bytes, _, had_errors) = encoding_rs::BIG5.encode("\t繁體中文\n");
        assert!(!had_errors);
        fs::write(workspace.path().join("note.txt"), bytes.as_ref()).expect("write Big5 file");

        let initial = read_workspace_editor_text_file(
            workspace_path(&workspace),
            "note.txt".to_string(),
            4,
            None,
        )
        .expect("read Big5 editor file");
        assert_eq!(initial.encoding, WorkspaceTextEncoding::Big5);
        assert_eq!(initial.raw_content, "\t繁體中文\n");
        assert_eq!(initial.display_content, "    繁體中文\n");
        let encoding = initial.encoding;

        let saved = write_workspace_editor_text_file(
            workspace_path(&workspace),
            "note.txt".to_string(),
            "    繁體中文修改\n".to_string(),
            Some(initial.raw_content),
            Some(initial.display_content),
            Some(initial.content_token),
            false,
            4,
            encoding,
        )
        .expect("save Big5 editor file");

        assert_eq!(saved.encoding, WorkspaceTextEncoding::Big5);
        assert!(
            std::str::from_utf8(&fs::read(workspace.path().join("note.txt")).unwrap()).is_err()
        );
    }

    #[test]
    fn editor_auto_preserves_utf8_bom_on_save() {
        let workspace = tempfile::tempdir().expect("tempdir");
        fs::write(workspace.path().join("note.txt"), b"\xef\xbb\xbfhello\n")
            .expect("write UTF-8 BOM file");

        let initial = read_workspace_editor_text_file(
            workspace_path(&workspace),
            "note.txt".to_string(),
            4,
            None,
        )
        .expect("read UTF-8 BOM editor file");
        assert_eq!(initial.encoding, WorkspaceTextEncoding::Utf8Bom);
        let encoding = initial.encoding;

        write_workspace_editor_text_file(
            workspace_path(&workspace),
            "note.txt".to_string(),
            "hello world\n".to_string(),
            Some(initial.raw_content),
            Some(initial.display_content),
            Some(initial.content_token),
            false,
            4,
            encoding,
        )
        .expect("save UTF-8 BOM editor file");

        assert!(fs::read(workspace.path().join("note.txt"))
            .expect("read bytes")
            .starts_with(b"\xef\xbb\xbf"));
    }

    #[test]
    fn write_workspace_text_file_detects_content_token_conflicts() {
        let workspace = tempfile::tempdir().expect("tempdir");
        fs::write(workspace.path().join("main.dart"), "one").expect("write file");
        let initial = read_workspace_text_file(workspace_path(&workspace), "main.dart".to_string())
            .expect("read file");
        fs::write(workspace.path().join("main.dart"), "external").expect("external write");

        let kind = error_kind(write_workspace_text_file(
            workspace_path(&workspace),
            "main.dart".to_string(),
            "two".to_string(),
            Some(initial.content_token),
            false,
        ));

        assert_eq!(kind, WorkspaceFileErrorKind::Conflict);

        let overwritten = write_workspace_text_file(
            workspace_path(&workspace),
            "main.dart".to_string(),
            "two".to_string(),
            None,
            true,
        )
        .expect("overwrite file");
        assert_eq!(overwritten.content, "two");
    }

    #[test]
    fn write_workspace_text_file_rejects_symlink_escape() {
        let workspace = tempfile::tempdir().expect("tempdir");
        let outside = tempfile::tempdir().expect("outside tempdir");
        let outside_file = outside.path().join("important.txt");
        fs::write(&outside_file, "outside").expect("write outside file");
        let link = workspace.path().join("note.txt");
        if let Err(error) = create_file_symlink(&outside_file, &link) {
            eprintln!("skipping symlink test because symlink creation failed: {error}");
            return;
        }

        let kind = error_kind(write_workspace_text_file(
            workspace_path(&workspace),
            "note.txt".to_string(),
            "changed".to_string(),
            None,
            true,
        ));

        assert_eq!(kind, WorkspaceFileErrorKind::OutsideWorkspace);
        assert_eq!(fs::read_to_string(outside_file).unwrap(), "outside");
    }

    #[test]
    fn write_workspace_text_file_rejects_symlink_to_protected_path() {
        let workspace = tempfile::tempdir().expect("tempdir");
        let git_dir = workspace.path().join(".git");
        fs::create_dir(&git_dir).expect("create git dir");
        let protected_file = git_dir.join("config");
        fs::write(&protected_file, "protected").expect("write protected file");
        let link = workspace.path().join("config-link");
        if let Err(error) = create_file_symlink(&protected_file, &link) {
            eprintln!("skipping symlink test because symlink creation failed: {error}");
            return;
        }

        let kind = error_kind(write_workspace_text_file(
            workspace_path(&workspace),
            "config-link".to_string(),
            "changed".to_string(),
            None,
            true,
        ));

        assert_eq!(kind, WorkspaceFileErrorKind::ProtectedPath);
        assert_eq!(fs::read_to_string(protected_file).unwrap(), "protected");
    }

    #[test]
    fn write_workspace_text_file_allows_symlink_to_regular_workspace_file() {
        let workspace = tempfile::tempdir().expect("tempdir");
        let target_file = workspace.path().join("target.txt");
        fs::write(&target_file, "one").expect("write target file");
        let link = workspace.path().join("note.txt");
        if let Err(error) = create_file_symlink(&target_file, &link) {
            eprintln!("skipping symlink test because symlink creation failed: {error}");
            return;
        }

        let written = write_workspace_text_file(
            workspace_path(&workspace),
            "note.txt".to_string(),
            "two".to_string(),
            None,
            true,
        )
        .expect("write through workspace-local symlink");

        assert_eq!(written.content, "two");
        assert_eq!(fs::read_to_string(target_file).unwrap(), "two");
    }

    #[test]
    fn copy_workspace_entry_creates_a_unique_destination_name() {
        let workspace = tempfile::tempdir().expect("tempdir");
        fs::write(workspace.path().join("note.txt"), "one").expect("write source");
        fs::write(workspace.path().join("note copy.txt"), "existing").expect("write existing");

        let copied = copy_workspace_entry(
            workspace_path(&workspace),
            "note.txt".to_string(),
            String::new(),
        )
        .expect("copy file");

        assert_eq!(copied.relative_path, "note copy 2.txt");
        assert_eq!(
            fs::read_to_string(workspace.path().join("note copy 2.txt")).unwrap(),
            "one"
        );
    }

    #[test]
    fn import_workspace_entries_copies_external_files_with_unique_names() {
        let workspace = tempfile::tempdir().expect("workspace");
        let outside = tempfile::tempdir().expect("outside");
        let source = outside.path().join("note.txt");
        fs::write(&source, "external").expect("write external");
        fs::write(workspace.path().join("note.txt"), "existing").expect("write existing");

        let imported = import_workspace_entries(
            workspace_path(&workspace),
            vec![source.to_string_lossy().into_owned()],
            String::new(),
            false,
        )
        .expect("import copy");

        assert_eq!(imported.len(), 1);
        assert_eq!(imported[0].relative_path, "note copy.txt");
        assert_eq!(
            fs::read_to_string(workspace.path().join("note copy.txt")).unwrap(),
            "external"
        );
        assert!(source.exists());
    }

    #[test]
    fn import_workspace_entries_moves_external_directories() {
        let workspace = tempfile::tempdir().expect("workspace");
        let outside = tempfile::tempdir().expect("outside");
        let source = outside.path().join("folder");
        fs::create_dir(&source).expect("create source");
        fs::write(source.join("nested.txt"), "moved").expect("write source");

        let imported = import_workspace_entries(
            workspace_path(&workspace),
            vec![source.to_string_lossy().into_owned()],
            String::new(),
            true,
        )
        .expect("import move");

        assert_eq!(imported.len(), 1);
        assert_eq!(imported[0].relative_path, "folder");
        assert_eq!(
            fs::read_to_string(workspace.path().join("folder/nested.txt")).unwrap(),
            "moved"
        );
        assert!(!source.exists());
    }
}
