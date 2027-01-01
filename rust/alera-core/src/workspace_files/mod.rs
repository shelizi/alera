use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};

use cap_fs_ext::{DirExt, FollowSymlinks, OpenOptions, OpenOptionsFollowExt};
use cap_std::{ambient_authority, fs::Dir};
use same_file::Handle;
use sha2::{Digest, Sha256};
use uuid::Uuid;

pub mod desktop_listing;
mod mime;
mod image_preview;
pub use image_preview::{preview_workspace_image, WorkspaceImagePreview, MAX_PREVIEW_SOURCE_BYTES};
mod media_preview;
mod upload;
pub use upload::{WorkspaceUploadReview, MAX_WORKSPACE_UPLOAD_BYTES, review_workspace_upload, publish_workspace_upload};
pub use media_preview::{preview_workspace_media, WorkspaceMediaTools, WorkspaceMediaInfo, WorkspaceMediaFrame, MAX_MEDIA_SOURCE_BYTES};
mod move_file;
mod relocate_directory;
mod nested_git;
pub use nested_git::{WorkspaceNestedGitKind, WorkspaceNestedGitRoot, open_workspace_nested_git_root, open_workspace_nested_git_inspection_root};
pub use relocate_directory::{WorkspaceEntryDetails, WorkspaceFolderContents, MAX_FOLDER_DETAILS_ENTRIES, MAX_FOLDER_DETAILS_DEPTH, inspect_workspace_entry_details};
pub use relocate_directory::{WorkspaceZipCreateRoot, WorkspaceZipCreateReview, WorkspaceZipCreateReceipt, MAX_ZIP_CREATE_ROOTS, review_workspace_zip_create, create_workspace_zip};
pub use relocate_directory::{WorkspaceZipEntry, WorkspaceZipInventory, WorkspaceZipReview, MAX_ZIP_SOURCE_BYTES, MAX_ZIP_EXPANDED_BYTES, MAX_ZIP_ENTRIES, inspect_workspace_zip, review_workspace_zip, extract_workspace_zip};
mod rename_regular;
mod prompts;
mod quick_open;
mod filename_cursor;
pub use filename_cursor::{WorkspaceFilenameSearchCursor, WorkspaceFilenameSearchPage};
mod filename_snapshot_cache;
pub use filename_snapshot_cache::WorkspaceFilenameSnapshotCache;
pub mod top_matches;
mod trash;
mod single_link;
pub use single_link::{path_link_count, HeldFile, SingleLinkError};
mod worktree_boundaries;

use mime::{mime_type_for_path, path_has_binary_preview_mime};
pub use move_file::move_workspace_text_from_root;
pub use relocate_directory::{
    DirectoryRelocationReview, MAX_REMOTE_DIRECTORY_RELOCATE_ENTRIES,
    review_directory_relocation_source, review_directory_relocation, relocate_directory_from_root,
    DirectoryCopyReview, MAX_REMOTE_DIRECTORY_COPY_BYTES,
    review_directory_copy_source, review_directory_copy, copy_directory_from_root,
    NativeTrashEntry, NativeTrashReview, NativeTrashRoot, MAX_NATIVE_TRASH_RECORDS, MAX_NATIVE_TRASH_BYTES,
    open_workspace_native_trash, review_native_trash_source, move_workspace_native_to_trash,
    list_workspace_native_trash, restore_workspace_native_from_trash,
    move_workspace_native_to_trash_with_cross_volume, restore_workspace_native_from_trash_with_cross_volume,
};
pub use rename_regular::{
    MAX_REMOTE_REGULAR_RENAME_BYTES, RegularRenameReview, review_regular_file_rename,
    rename_regular_file_from_root, review_regular_file_source, review_regular_file_move,
    move_regular_file_from_root, review_regular_copy_source, review_regular_file_copy,
    copy_regular_file_from_root,
};

pub use prompts::{list_codex_saved_prompts, CodexSavedPrompt, CodexSavedPromptScope};
pub use quick_open::{
    quick_open_verified_regular_paths, refresh_workspace_quick_open_session,
    refresh_workspace_quick_open_session_without_symlinks,
    search_workspace_explorer_filter_session, search_workspace_quick_open_session,
    start_workspace_quick_open_session, start_workspace_quick_open_session_without_symlinks,
    stop_workspace_quick_open_session, QuickOpenWatchJournal, WorkspaceQuickOpenMatch,
    WorkspaceQuickOpenSession, DEFAULT_QUICK_OPEN_EXCLUDED_DIRECTORIES,
};
pub use trash::{
    list_workspace_text_trash, move_workspace_text_to_trash, move_workspace_text_to_trash_if,
    open_workspace_text_trash,
    restore_workspace_text_from_trash, WorkspaceTextTrashEntry, WorkspaceTextTrashRoot,
};
pub use worktree_boundaries::nested_git_worktree_paths;

pub const MAX_REMOTE_READ_BYTES: u64 = 256 * 1024;
pub const MAX_REMOTE_EDIT_BYTES: usize = 256 * 1024;
pub const MAX_REMOTE_DIRECTORY_PAGE_ENTRIES: usize = 200;
const MAX_REMOTE_DIRECTORY_SCAN_ENTRIES: usize = 10_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceDirectoryEntry {
    pub name: String,
    pub relative_path: String,
    pub is_directory: bool,
    pub size_bytes: u64,
    /// Optional filesystem modification time, milliseconds since Unix epoch.
    pub modified_at_ms: Option<u64>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkspaceDirectorySort {
    #[default]
    Name,
    Size,
    Extension,
    Modified,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkspaceDirectoryKind {
    #[default]
    All,
    Folders,
    Files,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkspaceDirectoryView {
    pub sort: WorkspaceDirectorySort,
    pub descending: bool,
    pub folders_first: bool,
    pub kind: WorkspaceDirectoryKind,
    pub name_contains: String,
    pub extension: String,
}

impl Default for WorkspaceDirectoryView {
    fn default() -> Self {
        Self {
            sort: WorkspaceDirectorySort::Name,
            descending: false,
            folders_first: true,
            kind: WorkspaceDirectoryKind::All,
            name_contains: String::new(),
            extension: String::new(),
        }
    }
}

impl WorkspaceDirectoryView {
    pub fn validate(&self) -> Result<(), WorkspaceFileError> {
        if self.name_contains.len() > 256 || self.extension.len() > 64
            || self.name_contains.chars().any(|c| c.is_control() || c == '/' || c == '\\')
            || self.extension.chars().any(|c| !(c.is_alphanumeric() || c == '_' || c == '-' || c == '.'))
            || self.extension.starts_with('.') || self.extension.ends_with('.')
            || self.extension.contains("..")
            || (!self.extension.is_empty() && self.kind == WorkspaceDirectoryKind::Folders)
        {
            return Err(WorkspaceFileError::new(
                WorkspaceFileErrorKind::InvalidPath,
                "Invalid directory sort or filter",
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceDirectoryPage {
    pub entries: Vec<WorkspaceDirectoryEntry>,
    pub has_more: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkspaceFileErrorKind {
    InvalidPath,
    OutsideWorkspace,
    NotFound,
    Unsupported,
    Conflict,
    Io,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceTextWriteResult {
    pub sha256: String,
    pub size_bytes: u64,
}

#[derive(Debug)]
pub struct WorkspaceFileError {
    pub kind: WorkspaceFileErrorKind,
    pub context: String,
}

impl std::fmt::Display for WorkspaceFileError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}", self.context)
    }
}

impl std::error::Error for WorkspaceFileError {}

impl WorkspaceFileError {
    pub(super) fn new(kind: WorkspaceFileErrorKind, context: impl Into<String>) -> Self {
        Self {
            kind,
            context: context.into(),
        }
    }

    pub(super) fn from_io(error: std::io::Error, context: impl Into<String>) -> Self {
        let kind = if error.kind() == std::io::ErrorKind::NotFound {
            WorkspaceFileErrorKind::NotFound
        } else {
            WorkspaceFileErrorKind::Io
        };
        Self::new(kind, format!("{}: {error}", context.into()))
    }
}

#[derive(Debug, Clone)]
pub struct WorkspaceFileRange {
    pub bytes: Vec<u8>,
    pub offset: u64,
    pub next_offset: u64,
    pub total_bytes: u64,
    pub mime_type: String,
    pub is_text: bool,
}

pub struct WorkspaceFileRoot {
    directory: Dir,
    canonical_path: PathBuf,
}

impl WorkspaceFileRoot {
    pub fn canonical_path(&self) -> &Path {
        &self.canonical_path
    }
}

pub fn open_workspace_file_root(
    workspace_path: &str,
) -> Result<WorkspaceFileRoot, WorkspaceFileError> {
    let directory = Dir::open_ambient_dir(workspace_path, ambient_authority())
        .map_err(|error| WorkspaceFileError::from_io(error, workspace_path))?;
    let canonical_path = dunce::canonicalize(workspace_path)
        .map_err(|error| WorkspaceFileError::from_io(error, workspace_path))?;
    // Authorization uses this path, so prove it still names the held directory.
    let opened_handle = Handle::from_file(
        directory
            .try_clone()
            .map_err(|error| WorkspaceFileError::from_io(error, workspace_path))?
            .into_std_file(),
    )
    .map_err(|error| WorkspaceFileError::from_io(error, workspace_path))?;
    let canonical_handle = Handle::from_path(&canonical_path)
        .map_err(|error| WorkspaceFileError::from_io(error, workspace_path))?;
    if opened_handle != canonical_handle {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::InvalidPath,
            format!("Workspace root changed while it was being opened: {workspace_path}"),
        ));
    }
    Ok(WorkspaceFileRoot {
        directory,
        canonical_path,
    })
}

pub fn read_workspace_file_range(
    workspace_path: &str,
    relative_path: &str,
    offset: u64,
    length: u64,
) -> Result<WorkspaceFileRange, WorkspaceFileError> {
    let root = open_workspace_file_root(workspace_path)?;
    read_workspace_file_range_from_root(&root, relative_path, offset, length)
}

pub fn read_workspace_file_range_from_root(
    root: &WorkspaceFileRoot,
    relative_path: &str,
    offset: u64,
    length: u64,
) -> Result<WorkspaceFileRange, WorkspaceFileError> {
    if length == 0 || length > MAX_REMOTE_READ_BYTES {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::InvalidPath,
            format!("Read length must be between 1 and {MAX_REMOTE_READ_BYTES} bytes"),
        ));
    }
    let (mut file, normalized_relative) =
        open_workspace_file_without_symlinks(root, relative_path)?;
    let metadata = file
        .metadata()
        .map_err(|error| WorkspaceFileError::from_io(error, relative_path))?;
    if !metadata.is_file() {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::Unsupported,
            format!("Workspace path is not a file: {relative_path}"),
        ));
    }
    if offset > metadata.len() {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::InvalidPath,
            format!("Read offset exceeds file length: {relative_path}"),
        ));
    }
    let count = length.min(metadata.len().saturating_sub(offset));
    let is_text = file_is_probably_utf8(
        &mut file,
        &normalized_relative,
        metadata.len(),
        relative_path,
    )?;
    file.seek(SeekFrom::Start(offset))
        .map_err(|error| WorkspaceFileError::from_io(error, relative_path))?;
    let mut bytes = vec![0_u8; usize::try_from(count).unwrap_or(0)];
    file.read_exact(&mut bytes)
        .map_err(|error| WorkspaceFileError::from_io(error, relative_path))?;
    let mime_type = mime_type_for_path(&normalized_relative, is_text).to_string();
    Ok(WorkspaceFileRange {
        next_offset: offset.saturating_add(count),
        bytes,
        offset,
        total_bytes: metadata.len(),
        mime_type,
        is_text,
    })
}

/// A bounded regular text candidate opened through the pinned no-follow root.
/// The same handle can be stamped before and after reading for cache validation.
pub struct WorkspaceTextSnapshotReader {
    file: fs::File,
    before: fs::Metadata,
    relative_path: String,
    max_bytes: u64,
}

impl WorkspaceTextSnapshotReader {
    pub fn file(&self) -> &fs::File {
        &self.file
    }

    pub fn size_bytes(&self) -> u64 {
        self.before.len()
    }

    /// How many names the file of this handle has.
    pub fn link_count(&self) -> std::io::Result<u64> {
        single_link::open_file_link_count(&self.file)
    }

    /// Read this candidate once. Binary/non-UTF-8 content returns None.
    pub fn read_text(&mut self) -> Result<Option<String>, WorkspaceFileError> {
        self.file.seek(SeekFrom::Start(0))
            .map_err(|error| WorkspaceFileError::from_io(error, &self.relative_path))?;
        let mut bytes = Vec::with_capacity(self.before.len() as usize);
        (&mut self.file).take(self.max_bytes + 1).read_to_end(&mut bytes)
            .map_err(|error| WorkspaceFileError::from_io(error, &self.relative_path))?;
        let after = self.file.metadata()
            .map_err(|error| WorkspaceFileError::from_io(error, &self.relative_path))?;
        if bytes.len() as u64 != self.before.len()
            || after.len() != self.before.len()
            || after.modified().ok() != self.before.modified().ok()
        {
            return Err(WorkspaceFileError::new(
                WorkspaceFileErrorKind::Conflict,
                "Workspace file changed during text snapshot",
            ));
        }
        if bytes.contains(&0) {
            return Ok(None);
        }
        Ok(String::from_utf8(bytes).ok())
    }
}

/// Open a complete bounded UTF-8 candidate without following path symlinks.
/// None means the known preview MIME is binary.
pub fn open_workspace_text_snapshot_reader(
    root: &WorkspaceFileRoot,
    relative_path: &str,
    max_bytes: u64,
) -> Result<Option<WorkspaceTextSnapshotReader>, WorkspaceFileError> {
    if max_bytes == 0 || max_bytes > 512 * 1024 {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::InvalidPath,
            "Invalid workspace text snapshot limit",
        ));
    }
    let (file, relative) = open_workspace_file_without_symlinks(root, relative_path)?;
    let before = file.metadata()
        .map_err(|error| WorkspaceFileError::from_io(error, relative_path))?;
    if !before.is_file() || before.len() > max_bytes {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::Unsupported,
            "Workspace text snapshot is not a bounded regular file",
        ));
    }
    if path_has_binary_preview_mime(&relative) {
        return Ok(None);
    }
    Ok(Some(WorkspaceTextSnapshotReader {
        file, before, relative_path: relative_path.to_owned(), max_bytes,
    }))
}

/// Read a complete bounded UTF-8 snapshot through one no-follow file handle.
pub fn read_workspace_text_snapshot_from_root(
    root: &WorkspaceFileRoot,
    relative_path: &str,
    max_bytes: u64,
) -> Result<Option<String>, WorkspaceFileError> {
    match open_workspace_text_snapshot_reader(root, relative_path, max_bytes)? {
        Some(mut reader) => reader.read_text(),
        None => Ok(None),
    }
}

/// List one bounded page from a workspace directory without following any
/// symlink on the way to the target. Protected VCS metadata is never exposed.
pub fn list_workspace_directory_from_root(
    root: &WorkspaceFileRoot,
    relative_directory: &str,
    offset: usize,
    limit: usize,
    include_hidden: bool,
) -> Result<WorkspaceDirectoryPage, WorkspaceFileError> {
    list_workspace_directory_view_from_root(
        root, relative_directory, offset, limit, include_hidden, &WorkspaceDirectoryView::default(),
    )
}

/// Sort and filter the complete bounded directory before taking a page.
/// Keep the legacy entry ordering unchanged for the default view.
pub fn list_workspace_directory_view_from_root(
    root: &WorkspaceFileRoot,
    relative_directory: &str,
    offset: usize,
    limit: usize,
    include_hidden: bool,
    view: &WorkspaceDirectoryView,
) -> Result<WorkspaceDirectoryPage, WorkspaceFileError> {
    view.validate()?;
    if limit == 0 || limit > MAX_REMOTE_DIRECTORY_PAGE_ENTRIES {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::InvalidPath,
            "Invalid directory page size",
        ));
    }
    let entries = collect_workspace_directory_entries(root, relative_directory, include_hidden, view)?;
    if offset > entries.len() {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::InvalidPath,
            "Directory page offset exceeds entry count",
        ));
    }
    let has_more = entries.len().saturating_sub(offset) > limit;
    Ok(WorkspaceDirectoryPage {
        entries: entries.into_iter().skip(offset).take(limit).collect(),
        has_more,
    })
}

/// Shared bounded directory snapshot; both entry points use the same
/// no-follow, protection, visibility and sorting rules.
fn collect_workspace_directory_entries(
    root: &WorkspaceFileRoot,
    relative_directory: &str,
    include_hidden: bool,
    view: &WorkspaceDirectoryView,
) -> Result<Vec<WorkspaceDirectoryEntry>, WorkspaceFileError> {
    let directory = open_workspace_directory_from_root(root, relative_directory)?;
    collect_workspace_directory_entries_from_dir(&directory, relative_directory, include_hidden, view)
}

fn open_workspace_directory_from_root(
    root: &WorkspaceFileRoot,
    relative_directory: &str,
) -> Result<Dir, WorkspaceFileError> {
    let relative = Path::new(relative_directory);
    if relative.is_absolute()
        || relative
            .components()
            .any(|c| !matches!(c, Component::Normal(_)))
        || is_protected_workspace_path(relative)
    {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::InvalidPath,
            "Invalid workspace directory path",
        ));
    }
    let mut directory = root
        .directory
        .try_clone()
        .map_err(|err| WorkspaceFileError::from_io(err, relative_directory))?;
    for component in relative.components() {
        if let Component::Normal(part) = component {
            reject_workspace_symlink(&directory, part, relative_directory)?;
            directory = directory
                .open_dir_nofollow(part)
                .map_err(|err| WorkspaceFileError::from_io(err, relative_directory))?;
        }
    }
    Ok(directory)
}

fn collect_workspace_directory_entries_from_dir(
    directory: &Dir,
    relative_directory: &str,
    include_hidden: bool,
    view: &WorkspaceDirectoryView,
) -> Result<Vec<WorkspaceDirectoryEntry>, WorkspaceFileError> {
    let relative = Path::new(relative_directory);
    let mut entries = Vec::new();
    let mut scanned = 0usize;
    let name_filter = view.name_contains.to_lowercase();
    let extension_filter = if view.extension.is_empty() {
        String::new()
    } else {
        format!(".{}", view.extension.to_lowercase())
    };
    for result in directory
        .read_dir(".")
        .map_err(|err| WorkspaceFileError::from_io(err, relative_directory))?
    {
        let entry = result.map_err(|err| WorkspaceFileError::from_io(err, relative_directory))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name == "." || name == ".." || (!include_hidden && name.starts_with('.')) {
            continue;
        }
        let child = relative.join(&name);
        if is_protected_workspace_path(&child) {
            continue;
        }
        let file_type = entry
            .file_type()
            .map_err(|err| WorkspaceFileError::from_io(err, &name))?;
        if file_type.is_symlink() || (!file_type.is_dir() && !file_type.is_file()) {
            continue;
        }
        // Keep the original scan bound even when a filter matches few rows.
        scanned += 1;
        if scanned > MAX_REMOTE_DIRECTORY_SCAN_ENTRIES {
            return Err(WorkspaceFileError::new(
                WorkspaceFileErrorKind::Unsupported,
                "Directory has too many entries to browse on mobile",
            ));
        }
        let is_directory = file_type.is_dir();
        let folded = name.to_lowercase();
        if (view.kind == WorkspaceDirectoryKind::Folders && !is_directory)
            || (view.kind == WorkspaceDirectoryKind::Files && is_directory)
            || (!name_filter.is_empty() && !folded.contains(&name_filter))
            || (!extension_filter.is_empty()
                && (is_directory || !folded.ends_with(&extension_filter)
                    || folded.len() == extension_filter.len()))
        {
            continue;
        }
        let metadata = entry.metadata()
            .map_err(|err| WorkspaceFileError::from_io(err, &name))?;
        let size_bytes = if is_directory { 0 } else { metadata.len() };
        let modified_at_ms = metadata.modified().ok()
            .and_then(|value| value.into_std().duration_since(std::time::UNIX_EPOCH).ok())
            .and_then(|value| u64::try_from(value.as_millis()).ok());
        entries.push(WorkspaceDirectoryEntry {
            name,
            relative_path: child.to_string_lossy().replace('\\', "/"),
            is_directory,
            size_bytes,
            modified_at_ms,
        });
    }
    // Compute sort keys only once per entry. Name remains a deterministic
    // secondary key (with exact spelling as the final tie-break).
    let mut keyed: Vec<_> = entries.into_iter().map(|entry| {
        let name = entry.name.to_lowercase();
        let extension = if entry.is_directory {
            String::new()
        } else {
            Path::new(&entry.name).extension().and_then(|ext| ext.to_str())
                .unwrap_or_default().to_lowercase()
        };
        (entry, name, extension)
    }).collect();
    keyed.sort_by(|(a, an, ae), (b, bn, be)| {
        use std::cmp::Ordering;
        if view.folders_first {
            let group = b.is_directory.cmp(&a.is_directory);
            if group != Ordering::Equal { return group; }
        }
        // Unknown modification times are always last within the group.
        if view.sort == WorkspaceDirectorySort::Modified {
            let known = b.modified_at_ms.is_some().cmp(&a.modified_at_ms.is_some());
            if known != Ordering::Equal { return known; }
        }
        let primary = match view.sort {
            WorkspaceDirectorySort::Name => an.cmp(bn),
            WorkspaceDirectorySort::Size => a.size_bytes.cmp(&b.size_bytes),
            WorkspaceDirectorySort::Extension => ae.cmp(be),
            WorkspaceDirectorySort::Modified => a.modified_at_ms.cmp(&b.modified_at_ms),
        };
        let order = primary.then_with(|| an.cmp(bn)).then_with(|| a.name.cmp(&b.name));
        if view.descending { order.reverse() } else { order }
    });
    Ok(keyed.into_iter().map(|(entry, _, _)| entry).collect())
}

/// Replace an existing small UTF-8 file only when its content still matches
/// the exact bytes fetched by the phone. Write a sibling temporary file then
/// rename it through the already opened, no-follow parent directory handle.
/// This never creates an arbitrary new target path or follows a symlink.
pub fn write_workspace_text_from_root(
    root: &WorkspaceFileRoot,
    relative_path: &str,
    expected_sha256: &str,
    new_text: &str,
) -> Result<WorkspaceTextWriteResult, WorkspaceFileError> {
    write_workspace_text_if(root, relative_path, expected_sha256, new_text, &|| true)
}

/// The same, asking `publish` just before the new content takes the name.
pub fn write_workspace_text_if(
    root: &WorkspaceFileRoot,
    relative_path: &str,
    expected_sha256: &str,
    new_text: &str,
    publish: &dyn Fn() -> bool,
) -> Result<WorkspaceTextWriteResult, WorkspaceFileError> {
    if new_text.len() > MAX_REMOTE_EDIT_BYTES {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::Unsupported,
            "Mobile edits are limited to 256 KiB",
        ));
    }
    if expected_sha256.len() != 64 || !expected_sha256.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::InvalidPath,
            "Expected file checksum must be a SHA-256 hex digest",
        ));
    }
    let path = Path::new(relative_path);
    if path.as_os_str().is_empty()
        || path
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
        || is_protected_workspace_path(path)
    {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::InvalidPath,
            "Invalid workspace edit path",
        ));
    }
    let (mut source, normalized) = open_workspace_file_without_symlinks(root, relative_path)?;
    let metadata = source
        .metadata()
        .map_err(|error| WorkspaceFileError::from_io(error, relative_path))?;
    if !metadata.is_file() || metadata.len() > MAX_REMOTE_EDIT_BYTES as u64 {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::Unsupported,
            "Only existing UTF-8 text files up to 256 KiB can be edited",
        ));
    }
    if metadata.permissions().readonly() {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::Unsupported,
            "Workspace file is read-only",
        ));
    }
    if !file_is_probably_utf8(&mut source, &normalized, metadata.len(), relative_path)? {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::Unsupported,
            "Binary files cannot be edited on mobile",
        ));
    }
    source
        .seek(SeekFrom::Start(0))
        .map_err(|error| WorkspaceFileError::from_io(error, relative_path))?;
    let mut old_bytes = Vec::new();
    source
        .read_to_end(&mut old_bytes)
        .map_err(|error| WorkspaceFileError::from_io(error, relative_path))?;
    if old_bytes.contains(&0) || std::str::from_utf8(&old_bytes).is_err() {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::Unsupported,
            "Binary or invalid UTF-8 content cannot be edited",
        ));
    }
    let old_hash = hex::encode(Sha256::digest(&old_bytes));
    if !old_hash.eq_ignore_ascii_case(expected_sha256) {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::Conflict,
            "Workspace file changed since it was opened; reload before saving",
        ));
    }
    drop(source);

    let mut parent = root.directory.try_clone().map_err(|error| {
        WorkspaceFileError::from_io(error, root.canonical_path.display().to_string())
    })?;
    let components = path.components().collect::<Vec<_>>();
    for component in &components[..components.len() - 1] {
        if let Component::Normal(name) = component {
            reject_workspace_symlink(&parent, name, relative_path)?;
            parent = parent
                .open_dir_nofollow(name)
                .map_err(|error| WorkspaceFileError::from_io(error, relative_path))?;
        }
    }
    let Component::Normal(file_name) = components[components.len() - 1] else {
        unreachable!("workspace edit path validated above")
    };
    let temp_name = format!(".alera-mobile-edit-{}.tmp", Uuid::new_v4());
    let result = (|| {
        let mut options = OpenOptions::new();
        options
            .write(true)
            .create_new(true)
            .follow(FollowSymlinks::No);
        let mut temporary = parent
            .open_with(&temp_name, &options)
            .map_err(|error| WorkspaceFileError::from_io(error, relative_path))?
            .into_std();
        temporary
            .set_permissions(metadata.permissions())
            .map_err(|error| WorkspaceFileError::from_io(error, relative_path))?;
        temporary
            .write_all(new_text.as_bytes())
            .and_then(|_| temporary.sync_all())
            .map_err(|error| WorkspaceFileError::from_io(error, relative_path))?;
        drop(temporary);
        // Detect a second editor or agent modifying the file while we were
        // preparing the replacement. Never merge blindly or overwrite it.
        let (mut latest, _) = open_workspace_file_without_symlinks(root, relative_path)?;
        let mut latest_bytes = Vec::new();
        latest
            .read_to_end(&mut latest_bytes)
            .map_err(|error| WorkspaceFileError::from_io(error, relative_path))?;
        if hex::encode(Sha256::digest(&latest_bytes)) != old_hash {
            return Err(WorkspaceFileError::new(
                WorkspaceFileErrorKind::Conflict,
                "Workspace file changed during save; reload before retrying",
            ));
        }
        drop(latest);
        if !publish() {
            return Err(withdrawn());
        }
        parent
            .rename(&temp_name, &parent, file_name)
            .map_err(|error| WorkspaceFileError::from_io(error, relative_path))?;
        Ok(WorkspaceTextWriteResult {
            sha256: hex::encode(Sha256::digest(new_text.as_bytes())),
            size_bytes: new_text.len() as u64,
        })
    })();
    let _ = parent.remove_file(&temp_name);
    result
}

fn withdrawn() -> WorkspaceFileError {
    WorkspaceFileError::new(
        WorkspaceFileErrorKind::Conflict,
        "The change was withdrawn before it was written",
    )
}

/// Create exactly one directory beneath an existing, verified workspace parent.
/// Handle-relative mkdir refuses existing destinations atomically and does
/// not create implicit ancestors or follow symlinks.
pub fn create_workspace_directory_from_root(
    root: &WorkspaceFileRoot,
    relative_directory: &str,
    name: &str,
) -> Result<String, WorkspaceFileError> {
    let relative = Path::new(relative_directory);
    let leaf = std::ffi::OsStr::new(name);
    if relative.is_absolute()
        || relative.components().any(|c| !matches!(c, Component::Normal(_)))
        || is_protected_workspace_path(relative)
        || name == "."
        || name == ".."
        || !mobile_workspace_leaf_name_is_safe(leaf)
        || is_protected_workspace_path(Path::new(name))
        || name.len() > 255
    {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::InvalidPath,
            "Invalid workspace directory creation path or name",
        ));
    }
    let mut parent = root.directory.try_clone()
        .map_err(|error| WorkspaceFileError::from_io(error, relative_directory))?;
    for component in relative.components() {
        if let Component::Normal(part) = component {
            reject_workspace_symlink(&parent, part, relative_directory)?;
            parent = parent.open_dir_nofollow(part)
                .map_err(|error| WorkspaceFileError::from_io(error, relative_directory))?;
        }
    }
    let destination = relative.join(name);
    let result = relative_string(Path::new(""), &destination)?;
    parent.create_dir(leaf).map_err(|error| {
        if error.kind() == std::io::ErrorKind::AlreadyExists {
            WorkspaceFileError::new(
                WorkspaceFileErrorKind::Conflict,
                "A file or folder with this name already exists",
            )
        } else {
            WorkspaceFileError::from_io(error, &result)
        }
    })?;
    Ok(result)
}

/// Create a new UTF-8 file inside an already-existing, no-follow workspace
/// directory. `create_new` atomically refuses an existing file or symlink;
/// mobile clients never get a replace/overwrite variant of this operation.
pub fn create_workspace_text_from_root(
    root: &WorkspaceFileRoot,
    relative_path: &str,
    text: &str,
) -> Result<WorkspaceTextWriteResult, WorkspaceFileError> {
    if text.len() > MAX_REMOTE_EDIT_BYTES || text.contains('\0') {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::Unsupported,
            "Mobile file creation requires UTF-8 text up to 256 KiB, without NUL bytes",
        ));
    }
    let path = Path::new(relative_path);
    if path.as_os_str().is_empty()
        || path
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
        || is_protected_workspace_path(path)
    {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::InvalidPath,
            "Invalid workspace file creation path",
        ));
    }
    let components = path.components().collect::<Vec<_>>();
    let mut parent = root.directory.try_clone().map_err(|error| {
        WorkspaceFileError::from_io(error, root.canonical_path.display().to_string())
    })?;
    for component in &components[..components.len() - 1] {
        if let Component::Normal(name) = component {
            reject_workspace_symlink(&parent, name, relative_path)?;
            parent = parent
                .open_dir_nofollow(name)
                .map_err(|error| WorkspaceFileError::from_io(error, relative_path))?;
        }
    }
    let Component::Normal(name) = components[components.len() - 1] else {
        unreachable!("workspace creation path validated above")
    };
    if !mobile_workspace_leaf_name_is_safe(name) {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::InvalidPath,
            "Filename contains a reserved or unsafe filesystem name",
        ));
    }
    let mut options = OpenOptions::new();
    options
        .write(true)
        .create_new(true)
        .follow(FollowSymlinks::No);
    let mut file = parent.open_with(name, &options).map_err(|error| {
        if error.kind() == std::io::ErrorKind::AlreadyExists {
            WorkspaceFileError::new(
                WorkspaceFileErrorKind::Conflict,
                "A file with this name already exists; choose another name",
            )
        } else {
            WorkspaceFileError::from_io(error, relative_path)
        }
    })?;
    let result = file
        .write_all(text.as_bytes())
        .and_then(|_| file.sync_all())
        .map_err(|error| WorkspaceFileError::from_io(error, relative_path));
    let created_handle = Handle::from_file(file.into_std()).ok();
    if let Err(error) = result {
        // Another process might replace this name after the write failed.
        // Only unlink it if it still refers to the precise file we created.
        let mut options = OpenOptions::new();
        options.read(true).follow(FollowSymlinks::No);
        let current_handle = parent
            .open_with(name, &options)
            .ok()
            .and_then(|current| Handle::from_file(current.into_std()).ok());
        if created_handle.is_some() && created_handle == current_handle {
            let _ = parent.remove_file(name);
        }
        return Err(error);
    }
    Ok(WorkspaceTextWriteResult {
        sha256: hex::encode(Sha256::digest(text.as_bytes())),
        size_bytes: text.len() as u64,
    })
}

/// Rename an existing small UTF-8 text file within its current directory.
/// A hard link first reserves the new name *without replacing any target*;
/// only after verifying both links still point to the originally opened file
/// is the old name removed. This intentionally never moves directories.
pub fn rename_workspace_text_from_root(
    root: &WorkspaceFileRoot,
    relative_path: &str,
    new_name: &str,
    expected_sha256: &str,
) -> Result<String, WorkspaceFileError> {
    let old_path = Path::new(relative_path);
    let new_file_name = Path::new(new_name);
    if old_path.as_os_str().is_empty()
        || old_path
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
        || is_protected_workspace_path(old_path)
        || new_file_name
            .components()
            .collect::<Vec<_>>()
            .as_slice()
            .len()
            != 1
        || !matches!(
            new_file_name.components().next(),
            Some(Component::Normal(_))
        )
        || is_protected_workspace_path(new_file_name)
        || expected_sha256.len() != 64
        || !expected_sha256.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::InvalidPath,
            "Invalid mobile file rename path or checksum",
        ));
    }
    let old_name = old_path.file_name().expect("validated nonempty file path");
    let new_name_os = new_file_name.file_name().expect("validated new name");
    if !mobile_workspace_leaf_name_is_safe(new_name_os) {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::InvalidPath,
            "New filename contains a reserved or unsafe filesystem name",
        ));
    }
    if old_name == new_name_os {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::Conflict,
            "New filename must differ from the original",
        ));
    }
    let mut target_relative = old_path.parent().unwrap_or(Path::new("")).to_path_buf();
    target_relative.push(new_name_os);
    if is_protected_workspace_path(&target_relative) {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::InvalidPath,
            "Rename target is protected",
        ));
    }
    let target_str = target_relative.to_string_lossy().to_string();
    let (mut source, source_path) = open_workspace_file_without_symlinks(root, relative_path)?;
    let metadata = source
        .metadata()
        .map_err(|error| WorkspaceFileError::from_io(error, relative_path))?;
    if !metadata.is_file()
        || metadata.len() > MAX_REMOTE_EDIT_BYTES as u64
        || metadata.permissions().readonly()
        || !file_is_probably_utf8(&mut source, &source_path, metadata.len(), relative_path)?
    {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::Unsupported,
            "Only writable UTF-8 text files up to 256 KiB can be renamed",
        ));
    }
    source
        .seek(SeekFrom::Start(0))
        .map_err(|error| WorkspaceFileError::from_io(error, relative_path))?;
    let mut bytes = Vec::new();
    source
        .read_to_end(&mut bytes)
        .map_err(|error| WorkspaceFileError::from_io(error, relative_path))?;
    if bytes.contains(&0)
        || std::str::from_utf8(&bytes).is_err()
        || !hex::encode(Sha256::digest(&bytes)).eq_ignore_ascii_case(expected_sha256)
    {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::Conflict,
            "File changed on host or is not valid UTF-8; reopen before renaming",
        ));
    }
    let source_identity = Handle::from_file(
        source
            .try_clone()
            .map_err(|error| WorkspaceFileError::from_io(error, relative_path))?,
    )
    .map_err(|error| WorkspaceFileError::from_io(error, relative_path))?;
    let mut parent = root
        .directory
        .try_clone()
        .map_err(|error| WorkspaceFileError::from_io(error, relative_path))?;
    for component in old_path
        .components()
        .take(old_path.components().count() - 1)
    {
        if let Component::Normal(name) = component {
            reject_workspace_symlink(&parent, name, relative_path)?;
            parent = parent
                .open_dir_nofollow(name)
                .map_err(|error| WorkspaceFileError::from_io(error, relative_path))?;
        }
    }
    parent
        .hard_link(old_name, &parent, new_name_os)
        .map_err(|error| {
            if error.kind() == std::io::ErrorKind::AlreadyExists {
                WorkspaceFileError::new(
                    WorkspaceFileErrorKind::Conflict,
                    "Rename destination already exists; no file was replaced",
                )
            } else {
                WorkspaceFileError::from_io(error, relative_path)
            }
        })?;
    let validation = (|| {
        let (mut newest, _) = open_workspace_file_without_symlinks(root, relative_path)?;
        let (mut linked, _) = open_workspace_file_without_symlinks(root, &target_str)?;
        for handle in [&newest, &linked] {
            let identity = Handle::from_file(
                handle
                    .try_clone()
                    .map_err(|error| WorkspaceFileError::from_io(error, relative_path))?,
            )
            .map_err(|error| WorkspaceFileError::from_io(error, relative_path))?;
            if identity != source_identity {
                return Err(WorkspaceFileError::new(
                    WorkspaceFileErrorKind::Conflict,
                    "Workspace file was replaced during rename",
                ));
            }
        }
        let mut current_bytes = Vec::new();
        linked
            .read_to_end(&mut current_bytes)
            .map_err(|error| WorkspaceFileError::from_io(error, relative_path))?;
        if !hex::encode(Sha256::digest(&current_bytes)).eq_ignore_ascii_case(expected_sha256) {
            return Err(WorkspaceFileError::new(
                WorkspaceFileErrorKind::Conflict,
                "Workspace file changed during rename; reopen before retrying",
            ));
        }
        newest
            .seek(SeekFrom::Start(0))
            .map_err(|error| WorkspaceFileError::from_io(error, relative_path))?;
        current_bytes.clear();
        newest
            .read_to_end(&mut current_bytes)
            .map_err(|error| WorkspaceFileError::from_io(error, relative_path))?;
        if !hex::encode(Sha256::digest(&current_bytes)).eq_ignore_ascii_case(expected_sha256) {
            return Err(WorkspaceFileError::new(
                WorkspaceFileErrorKind::Conflict,
                "Workspace file changed during rename",
            ));
        }
        drop(linked);
        drop(newest);
        drop(source);
        parent
            .remove_file(old_name)
            .map_err(|error| WorkspaceFileError::from_io(error, relative_path))?;
        Ok(target_str.clone())
    })();
    if validation.is_err() {
        // Never remove an unexpected destination or the only remaining copy.
        let old_identity = open_workspace_file_without_symlinks(root, relative_path)
            .ok()
            .and_then(|(old, _)| Handle::from_file(old).ok());
        let new_identity = open_workspace_file_without_symlinks(root, &target_str)
            .ok()
            .and_then(|(new_file, _)| Handle::from_file(new_file).ok());
        if old_identity.as_ref() == Some(&source_identity)
            && new_identity.as_ref() == Some(&source_identity)
        {
            let _ = parent.remove_file(new_name_os);
        }
    }
    validation
}

/// Apply portable filename restrictions even on Unix so paired Windows hosts
/// cannot later interpret a name as an NT device or alternate data stream.
pub(crate) fn mobile_workspace_leaf_name_is_safe(name: &std::ffi::OsStr) -> bool {
    let Some(name) = name.to_str() else {
        return false;
    };
    if name.is_empty()
        || name.trim() != name
        || name.ends_with('.')
        || name.to_ascii_lowercase().starts_with(".alera-mobile-")
        || name.chars().any(|ch| {
            ch.is_control() || matches!(ch, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
        })
    {
        return false;
    }
    !crate::sensitive_names::is_windows_reserved_name(name)
}

fn open_workspace_file_without_symlinks(
    root: &WorkspaceFileRoot,
    relative_path: &str,
) -> Result<(fs::File, PathBuf), WorkspaceFileError> {
    let relative = Path::new(relative_path);
    if relative.as_os_str().is_empty()
        || relative.is_absolute()
        || relative
            .components()
            .any(|component| !matches!(component, Component::Normal(_) | Component::CurDir))
        || is_protected_workspace_path(relative)
    {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::InvalidPath,
            relative_path,
        ));
    }
    let components = relative
        .components()
        .filter_map(|component| match component {
            Component::Normal(value) => Some(value.to_os_string()),
            Component::CurDir => None,
            _ => None,
        })
        .collect::<Vec<_>>();
    let Some((file_name, directory_components)) = components.split_last() else {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::InvalidPath,
            relative_path,
        ));
    };
    let mut normalized_relative = PathBuf::new();
    for component in &components {
        normalized_relative.push(component);
    }
    let mut directory = root.directory.try_clone().map_err(|error| {
        WorkspaceFileError::from_io(error, root.canonical_path.display().to_string())
    })?;
    for component in directory_components {
        reject_workspace_symlink(&directory, component, relative_path)?;
        directory = directory
            .open_dir_nofollow(component)
            .map_err(|error| WorkspaceFileError::from_io(error, relative_path))?;
    }
    reject_workspace_symlink(&directory, file_name, relative_path)?;
    let mut options = OpenOptions::new();
    options.read(true).follow(FollowSymlinks::No);
    let file = directory
        .open_with(file_name, &options)
        .map_err(|error| WorkspaceFileError::from_io(error, relative_path))?
        .into_std();
    Ok((file, normalized_relative))
}

fn reject_workspace_symlink(
    directory: &Dir,
    component: &std::ffi::OsStr,
    context: &str,
) -> Result<(), WorkspaceFileError> {
    let metadata = directory
        .symlink_metadata(component)
        .map_err(|error| WorkspaceFileError::from_io(error, context))?;
    if metadata.file_type().is_symlink() {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::InvalidPath,
            context,
        ));
    }
    Ok(())
}

fn file_is_probably_utf8(
    file: &mut fs::File,
    path: &Path,
    total_bytes: u64,
    context: &str,
) -> Result<bool, WorkspaceFileError> {
    if path_has_binary_preview_mime(path) {
        return Ok(false);
    }
    let sample_bytes = total_bytes.min(MAX_REMOTE_READ_BYTES);
    let mut sample = vec![0_u8; usize::try_from(sample_bytes).unwrap_or(0)];
    file.read_exact(&mut sample)
        .map_err(|error| WorkspaceFileError::from_io(error, context))?;
    Ok(range_is_probably_utf8(&sample, sample_bytes < total_bytes))
}

fn range_is_probably_utf8(bytes: &[u8], allow_incomplete_suffix: bool) -> bool {
    if bytes.contains(&0) {
        return false;
    }
    match std::str::from_utf8(bytes) {
        Ok(_) => true,
        Err(error) => allow_incomplete_suffix && error.error_len().is_none(),
    }
}

pub(super) fn workspace_root(value: &str) -> Result<PathBuf, WorkspaceFileError> {
    let path = PathBuf::from(value);
    let root =
        dunce::canonicalize(&path).map_err(|error| WorkspaceFileError::from_io(error, value))?;
    if !root.is_dir() {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::InvalidPath,
            format!("Workspace root is not a directory: {value}"),
        ));
    }
    Ok(root)
}

pub(super) fn relative_string(root: &Path, path: &Path) -> Result<String, WorkspaceFileError> {
    let relative = path.strip_prefix(root).map_err(|_| {
        WorkspaceFileError::new(
            WorkspaceFileErrorKind::OutsideWorkspace,
            path.display().to_string(),
        )
    })?;
    let mut components = Vec::new();
    for component in relative.components() {
        match component {
            Component::Normal(value) => components.push(value.to_string_lossy().into_owned()),
            Component::CurDir => {}
            _ => {
                return Err(WorkspaceFileError::new(
                    WorkspaceFileErrorKind::OutsideWorkspace,
                    path.display().to_string(),
                ));
            }
        }
    }
    Ok(components.join("/"))
}

pub fn is_protected_workspace_path(path: &Path) -> bool {
    path.components().any(|component| {
        matches!(component, Component::Normal(value) if value.to_str().is_some_and(|value| {
            matches!(value.to_ascii_lowercase().as_str(), ".git" | ".hg" | ".svn")
                || [".alera-mobile-dir-copy-", ".alera-mobile-recovery-", ".alera-mobile-upload-", ".alera-mobile-zip-"].iter().any(|prefix| {
                    let lower = value.to_ascii_lowercase();
                    lower.strip_prefix(*prefix).and_then(|value| value.strip_suffix(".tmp"))
                        .is_some_and(|id| Uuid::parse_str(id).is_ok())
                })
        }))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mobile_file_names_reject_windows_devices_and_alternate_streams() {
        for bad in [
            "CON",
            "con.txt",
            "PRN.md",
            "AUX",
            "NUL",
            "COM1.log",
            "LPT9",
            "notes:stream",
            "bad?.txt",
            "trailing.",
            "bad\\name",
            "end ",
            ".alera-mobile-edit-fake.tmp",
            "newline\n.txt",
        ] {
            assert!(
                !mobile_workspace_leaf_name_is_safe(std::ffi::OsStr::new(bad)),
                "{bad}"
            );
        }
        for valid in ["notes.md", "config.toml", ".env", "台灣.md", "a-b_c.txt"] {
            assert!(
                mobile_workspace_leaf_name_is_safe(std::ffi::OsStr::new(valid)),
                "{valid}"
            );
        }
    }

    #[test]
    fn mobile_text_rename_keeps_data_and_refuses_existing_destinations() {
        let temp = tempfile::tempdir().unwrap();
        fs::create_dir(temp.path().join("src")).unwrap();
        fs::create_dir(temp.path().join(".git")).unwrap();
        fs::write(temp.path().join("src/one.md"), "alpha\n").unwrap();
        fs::write(temp.path().join("src/keep.md"), "keep\n").unwrap();
        let root = open_workspace_file_root(&temp.path().to_string_lossy()).unwrap();
        let checksum = hex::encode(Sha256::digest(b"alpha\n"));
        let conflict =
            rename_workspace_text_from_root(&root, "src/one.md", "keep.md", &checksum).unwrap_err();
        assert_eq!(conflict.kind, WorkspaceFileErrorKind::Conflict);
        assert_eq!(
            fs::read_to_string(temp.path().join("src/keep.md")).unwrap(),
            "keep\n"
        );
        assert!(temp.path().join("src/one.md").exists());
        assert!(rename_workspace_text_from_root(
            &root,
            "src/one.md",
            "bad.md",
            &hex::encode(Sha256::digest(b"stale"))
        )
        .is_err());
        assert!(!temp.path().join("src/bad.md").exists());
        let path =
            rename_workspace_text_from_root(&root, "src/one.md", "new.md", &checksum).unwrap();
        assert_eq!(path.replace('\\', "/"), "src/new.md");
        assert!(!temp.path().join("src/one.md").exists());
        assert_eq!(
            fs::read_to_string(temp.path().join("src/new.md")).unwrap(),
            "alpha\n"
        );
        assert_eq!(
            fs::read_to_string(temp.path().join("src/keep.md")).unwrap(),
            "keep\n"
        );
        for new_name in ["", "..", "../escape.md", "new/escape.md", ".git", ".svn"] {
            assert!(
                rename_workspace_text_from_root(&root, "src/new.md", new_name, &checksum).is_err(),
                "bad: {new_name}"
            );
        }
        assert!(
            rename_workspace_text_from_root(&root, ".git/config", "safe.md", &checksum).is_err()
        );
        fs::write(temp.path().join("src/binary.png"), [0, 1, 2]).unwrap();
        let binary_hash = hex::encode(Sha256::digest([0, 1, 2]));
        assert!(rename_workspace_text_from_root(
            &root,
            "src/binary.png",
            "image.png",
            &binary_hash
        )
        .is_err());
        assert!(temp.path().join("src/binary.png").exists());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(
                temp.path().join("src/new.md"),
                temp.path().join("src/link.md"),
            )
            .unwrap();
            assert!(
                rename_workspace_text_from_root(&root, "src/link.md", "unlink.md", &checksum)
                    .is_err()
            );
        }
    }

    #[test]
    fn mobile_create_folder_is_no_clobber_and_no_follow() {
        let temp = tempfile::tempdir().unwrap();
        fs::create_dir(temp.path().join("src")).unwrap();
        fs::create_dir(temp.path().join(".git")).unwrap();
        fs::write(temp.path().join("src/existing.txt"), "keep").unwrap();
        let root = open_workspace_file_root(&temp.path().to_string_lossy()).unwrap();
        assert_eq!(create_workspace_directory_from_root(&root, "", "docs").unwrap(), "docs");
        assert_eq!(create_workspace_directory_from_root(&root, "src", "台灣").unwrap(), "src/台灣");
        assert!(temp.path().join("src/台灣").is_dir());
        for name in ["台灣", "existing.txt"] {
            assert_eq!(
                create_workspace_directory_from_root(&root, "src", name).unwrap_err().kind,
                WorkspaceFileErrorKind::Conflict
            );
        }
        assert_eq!(fs::read_to_string(temp.path().join("src/existing.txt")).unwrap(), "keep");
        for name in ["", ".", "..", ".git", ".HG", "NUL", "COM1.txt", "a/b", "a\\b", "a:stream", ".alera-mobile-tmp", "trailing."] {
            assert!(create_workspace_directory_from_root(&root, "src", name).is_err(), "{name}");
        }
        for parent in ["../", "src/../", ".git", "missing", "/"] {
            assert!(create_workspace_directory_from_root(&root, parent, "escape").is_err(), "{parent}");
        }
        let outside = tempfile::tempdir().unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(outside.path(), temp.path().join("link")).unwrap();
        #[cfg(windows)]
        let _ = std::os::windows::fs::symlink_dir(outside.path(), temp.path().join("link"));
        if temp.path().join("link").exists() {
            assert!(create_workspace_directory_from_root(&root, "link", "escape").is_err());
            assert!(!outside.path().join("escape").exists());
        }
    }

    #[test]
    fn mobile_create_new_text_file_never_overwrites_or_leaves_workspace() {
        let temp = tempfile::tempdir().unwrap();
        fs::create_dir(temp.path().join("src")).unwrap();
        fs::create_dir(temp.path().join(".git")).unwrap();
        fs::write(temp.path().join("src/old.txt"), "leave alone").unwrap();
        let root = open_workspace_file_root(&temp.path().to_string_lossy()).unwrap();
        let created = create_workspace_text_from_root(&root, "src/new.txt", "hello\n").unwrap();
        assert_eq!(created.sha256, hex::encode(Sha256::digest(b"hello\n")));
        assert_eq!(created.size_bytes, 6);
        assert_eq!(
            fs::read_to_string(temp.path().join("src/new.txt")).unwrap(),
            "hello\n"
        );
        let conflict =
            create_workspace_text_from_root(&root, "src/new.txt", "overwrite").unwrap_err();
        assert_eq!(conflict.kind, WorkspaceFileErrorKind::Conflict);
        assert_eq!(
            fs::read_to_string(temp.path().join("src/new.txt")).unwrap(),
            "hello\n"
        );
        assert_eq!(
            fs::read_to_string(temp.path().join("src/old.txt")).unwrap(),
            "leave alone"
        );
        for bad in [
            "",
            "../escape.txt",
            "src/../escape.txt",
            ".git/config",
            "src/missing/file.txt",
        ] {
            assert!(
                create_workspace_text_from_root(&root, bad, "x").is_err(),
                "{bad}"
            );
        }
        assert!(create_workspace_text_from_root(&root, "src/nul.txt", "bad\0text").is_err());
        assert!(create_workspace_text_from_root(
            &root,
            "src/large.txt",
            &"x".repeat(MAX_REMOTE_EDIT_BYTES + 1)
        )
        .is_err());
        assert!(!temp.path().join("src/large.txt").exists());
        assert!(!temp.path().join("src/nul.txt").exists());
        #[cfg(unix)]
        {
            let outside = tempfile::tempdir().unwrap();
            std::os::unix::fs::symlink(outside.path(), temp.path().join("link")).unwrap();
            assert!(create_workspace_text_from_root(&root, "link/outside.txt", "x").is_err());
            std::os::unix::fs::symlink(
                temp.path().join("src/old.txt"),
                temp.path().join("src/alias.txt"),
            )
            .unwrap();
            assert!(create_workspace_text_from_root(&root, "src/alias.txt", "x").is_err());
        }
    }

    #[test]
    fn mobile_edit_requires_unchanged_existing_utf8_file() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("example.txt");
        fs::write(&file, "original\n").unwrap();
        fs::create_dir(temp.path().join(".git")).unwrap();
        fs::write(temp.path().join(".git/config"), "secret").unwrap();
        let root = open_workspace_file_root(&temp.path().to_string_lossy()).unwrap();
        let expected = hex::encode(Sha256::digest(b"original\n"));
        let result =
            write_workspace_text_from_root(&root, "example.txt", &expected, "edited\n").unwrap();
        assert_eq!(result.sha256, hex::encode(Sha256::digest(b"edited\n")));
        assert_eq!(fs::read_to_string(&file).unwrap(), "edited\n");
        let conflict =
            write_workspace_text_from_root(&root, "example.txt", &expected, "lost\n").unwrap_err();
        assert_eq!(conflict.kind, WorkspaceFileErrorKind::Conflict);
        assert_eq!(fs::read_to_string(&file).unwrap(), "edited\n");
        assert!(write_workspace_text_from_root(&root, "../escape.txt", &expected, "x").is_err());
        assert!(write_workspace_text_from_root(&root, ".git/config", &expected, "x").is_err());
        assert!(write_workspace_text_from_root(&root, "missing.txt", &expected, "x").is_err());
        let large = "x".repeat(MAX_REMOTE_EDIT_BYTES + 1);
        assert!(
            write_workspace_text_from_root(&root, "example.txt", &result.sha256, &large).is_err()
        );
        fs::write(temp.path().join("binary.png"), [0, 1, 2, 3]).unwrap();
        let binary_hash = hex::encode(Sha256::digest([0, 1, 2, 3]));
        assert!(write_workspace_text_from_root(&root, "binary.png", &binary_hash, "text").is_err());
    }

    #[test]
    fn workspace_directory_pages_are_sorted_bounded_and_hide_metadata() {
        let temp = tempfile::tempdir().unwrap();
        fs::create_dir(temp.path().join("src")).unwrap();
        fs::create_dir(temp.path().join(".git")).unwrap();
        fs::write(temp.path().join("z.txt"), "z").unwrap();
        fs::write(temp.path().join("a.txt"), "a").unwrap();
        fs::write(temp.path().join(".secret"), "hidden").unwrap();
        fs::write(temp.path().join(".git/config"), "protected").unwrap();
        let root = open_workspace_file_root(&temp.path().to_string_lossy()).unwrap();

        let first = list_workspace_directory_from_root(&root, "", 0, 2, false).unwrap();
        assert_eq!(first.entries.len(), 2);
        assert_eq!(first.entries[0].relative_path, "src");
        assert_eq!(first.entries[1].relative_path, "a.txt");
        assert!(first.has_more);
        let second = list_workspace_directory_from_root(&root, "", 2, 2, false).unwrap();
        assert_eq!(second.entries[0].relative_path, "z.txt");
        assert!(!second.has_more);

        let with_hidden = list_workspace_directory_from_root(&root, "", 0, 100, true).unwrap();
        assert!(with_hidden
            .entries
            .iter()
            .any(|entry| entry.name == ".secret"));
        assert!(!with_hidden.entries.iter().any(|entry| entry.name == ".git"));
        assert!(list_workspace_directory_from_root(&root, "../", 0, 2, true).is_err());
        assert!(list_workspace_directory_from_root(&root, ".git", 0, 2, true).is_err());
        assert!(list_workspace_directory_from_root(&root, "", 0, 201, false).is_err());
    }

    #[test]
    fn directory_view_sorts_all_entries_before_paging_and_filters_hidden_and_protected_paths() {
        let temp = tempfile::tempdir().unwrap();
        fs::create_dir(temp.path().join("docs")).unwrap();
        fs::create_dir(temp.path().join(".git")).unwrap();
        for (name, size, time) in [
            ("a.txt", 2, 1000), ("b.PNG", 8, 2000), ("z.txt", 12, 1500),
            ("archive.tar.gz", 5, 3000), (".hidden.txt", 99, 4000),
        ] {
            fs::write(temp.path().join(name), vec![0; size]).unwrap();
            fs::OpenOptions::new().write(true).open(temp.path().join(name)).unwrap()
                .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(time)).unwrap();
        }
        let root = open_workspace_file_root(&temp.path().to_string_lossy()).unwrap();
        let view = WorkspaceDirectoryView {
            sort: WorkspaceDirectorySort::Size, descending: true, ..Default::default()
        };
        let names = |view: &WorkspaceDirectoryView, offset, limit, hidden| {
            let page = list_workspace_directory_view_from_root(&root, "", offset, limit, hidden, view).unwrap();
            (page.entries.iter().map(|entry| entry.name.clone()).collect::<Vec<_>>(), page.has_more)
        };
        assert_eq!(names(&view, 0, 2, false), (vec!["docs".into(), "z.txt".into()], true));
        assert_eq!(names(&view, 2, 2, false), (vec!["b.PNG".into(), "archive.tar.gz".into()], true));
        assert_eq!(names(&view, 4, 2, false), (vec!["a.txt".into()], false));
        let view = WorkspaceDirectoryView {
            kind: WorkspaceDirectoryKind::Files, sort: WorkspaceDirectorySort::Modified,
            descending: true, folders_first: false, ..Default::default()
        };
        assert_eq!(names(&view, 0, 10, false).0, ["archive.tar.gz", "b.PNG", "z.txt", "a.txt"]);
        let view = WorkspaceDirectoryView {
            sort: WorkspaceDirectorySort::Extension, folders_first: false,
            kind: WorkspaceDirectoryKind::Files, ..Default::default()
        };
        assert_eq!(names(&view, 0, 10, false).0, ["archive.tar.gz", "b.PNG", "a.txt", "z.txt"]);
        let view = WorkspaceDirectoryView {
            name_contains: "TXT".into(), extension: "TXT".into(), ..Default::default()
        };
        assert_eq!(names(&view, 0, 1, false), (vec!["a.txt".into()], true));
        assert_eq!(names(&view, 1, 1, false), (vec!["z.txt".into()], false));
        assert_eq!(names(&view, 0, 10, true).0, [".hidden.txt", "a.txt", "z.txt"]);
        let view = WorkspaceDirectoryView {
            extension: "tar.gz".into(), ..Default::default()
        };
        assert_eq!(names(&view, 0, 10, true).0, ["archive.tar.gz"]);
        let view = WorkspaceDirectoryView {
            kind: WorkspaceDirectoryKind::Folders, ..Default::default()
        };
        assert_eq!(names(&view, 0, 10, true).0, ["docs"]);
    }

    #[test]
    fn directory_view_rejects_invalid_options_and_preserves_legacy_defaults() {
        let temp = tempfile::tempdir().unwrap();
        fs::write(temp.path().join("a.txt"), b"a").unwrap();
        let root = open_workspace_file_root(&temp.path().to_string_lossy()).unwrap();
        for view in [
            WorkspaceDirectoryView { name_contains: "../".into(), ..Default::default() },
            WorkspaceDirectoryView { name_contains: "x".repeat(257), ..Default::default() },
            WorkspaceDirectoryView { extension: ".txt".into(), ..Default::default() },
            WorkspaceDirectoryView { extension: "x..y".into(), ..Default::default() },
            WorkspaceDirectoryView { kind: WorkspaceDirectoryKind::Folders, extension: "txt".into(), ..Default::default() },
        ] {
            assert!(list_workspace_directory_view_from_root(&root, "", 0, 10, true, &view).is_err());
        }
        let default = WorkspaceDirectoryView::default();
        let encoded = serde_json::to_value(&default).unwrap();
        assert_eq!(encoded["sort"], "name");
        assert_eq!(encoded["foldersFirst"], true);
        assert_eq!(serde_json::from_value::<WorkspaceDirectoryView>(encoded.clone()).unwrap(), default);
        let mut unexpected = encoded;
        unexpected["bad"] = serde_json::json!(true);
        assert!(serde_json::from_value::<WorkspaceDirectoryView>(unexpected).is_err());
        assert_eq!(list_workspace_directory_from_root(&root, "", 0, 10, false).unwrap(),
            list_workspace_directory_view_from_root(&root, "", 0, 10, false, &default).unwrap());
    }

    #[test]
    fn bounded_read_rejects_traversal_and_symlink_escape() {
        let workspace = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        fs::write(workspace.path().join("inside.txt"), "hello").unwrap();
        fs::create_dir(workspace.path().join(".git")).unwrap();
        fs::write(workspace.path().join(".git/config"), "secret").unwrap();
        fs::write(outside.path().join("secret.txt"), "secret").unwrap();
        let root = workspace.path().to_string_lossy();
        assert!(read_workspace_file_range(&root, "../secret.txt", 0, 10).is_err());
        assert_eq!(
            read_workspace_file_range(&root, ".git/config", 0, 10)
                .unwrap_err()
                .kind,
            WorkspaceFileErrorKind::InvalidPath
        );
        assert!(is_protected_workspace_path(Path::new(".GIT/config")));
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(
                workspace.path().join(".git/config"),
                workspace.path().join("config-link"),
            )
            .unwrap();
            assert_eq!(
                read_workspace_file_range(&root, "config-link", 0, 10)
                    .unwrap_err()
                    .kind,
                WorkspaceFileErrorKind::InvalidPath
            );
            std::os::unix::fs::symlink(
                workspace.path().join(".git"),
                workspace.path().join("metadata-link"),
            )
            .unwrap();
            assert_eq!(
                read_workspace_file_range(&root, "metadata-link/config", 0, 10)
                    .unwrap_err()
                    .kind,
                WorkspaceFileErrorKind::InvalidPath
            );
            std::os::unix::fs::symlink(
                outside.path().join("secret.txt"),
                workspace.path().join("link.txt"),
            )
            .unwrap();
            assert!(read_workspace_file_range(&root, "link.txt", 0, 10).is_err());
        }
        let result = read_workspace_file_range(&root, "inside.txt", 1, 3).unwrap();
        assert_eq!(result.bytes, b"ell");
        assert_eq!(result.next_offset, 4);
    }

    #[cfg(unix)]
    #[test]
    fn opened_root_stays_pinned_when_workspace_path_is_replaced() {
        let parent = tempfile::tempdir().unwrap();
        let workspace = parent.path().join("workspace");
        let moved_workspace = parent.path().join("workspace-moved");
        let replacement = parent.path().join("replacement");
        fs::create_dir(&workspace).unwrap();
        fs::create_dir(&replacement).unwrap();
        fs::write(workspace.join("inside.txt"), "inside").unwrap();
        fs::write(replacement.join("config"), "secret").unwrap();
        let root = open_workspace_file_root(&workspace.to_string_lossy()).unwrap();

        fs::rename(&workspace, &moved_workspace).unwrap();
        std::os::unix::fs::symlink(&replacement, &workspace).unwrap();

        let inside = read_workspace_file_range_from_root(&root, "inside.txt", 0, 10).unwrap();
        assert_eq!(inside.bytes, b"inside");
        assert!(read_workspace_file_range_from_root(&root, "config", 0, 10).is_err());
    }

    #[test]
    fn ranged_text_detection_allows_split_utf8_code_points() {
        let workspace = tempfile::tempdir().unwrap();
        let path = workspace.path().join("utf8.txt");
        fs::write(&path, "aéz").unwrap();
        let root = workspace.path().to_string_lossy();

        let leading_half = read_workspace_file_range(&root, "utf8.txt", 0, 2).unwrap();
        let trailing_half = read_workspace_file_range(&root, "utf8.txt", 2, 2).unwrap();

        assert!(leading_half.is_text);
        assert!(trailing_half.is_text);
    }

    #[test]
    fn ranged_text_detection_rejects_invalid_interior_utf8() {
        assert!(!range_is_probably_utf8(&[b'a', 0xff, b'z'], false));
        assert!(!range_is_probably_utf8(&[b'a', 0, b'z'], false));
        assert!(!range_is_probably_utf8(&[b'a', 0xc3], false));
        assert!(!range_is_probably_utf8(&[0x80, b'a'], false));
        assert!(range_is_probably_utf8(&[b'a', 0xc3], true));
    }

    #[test]
    fn ranged_text_detection_rejects_incomplete_utf8_at_eof() {
        let workspace = tempfile::tempdir().unwrap();
        fs::write(workspace.path().join("broken.bin"), [b'a', 0xc3]).unwrap();
        fs::write(workspace.path().join("invalid-prefix.bin"), [0x80, b'a']).unwrap();
        let root = workspace.path().to_string_lossy();

        let result = read_workspace_file_range(&root, "broken.bin", 0, 2).unwrap();
        assert!(!result.is_text);
        assert_eq!(result.mime_type, "application/octet-stream");

        let result = read_workspace_file_range(&root, "invalid-prefix.bin", 0, 2).unwrap();
        assert!(!result.is_text);
        assert_eq!(result.mime_type, "application/octet-stream");
    }

    #[cfg(unix)]
    #[test]
    fn relative_paths_preserve_literal_backslashes_in_file_names() {
        let workspace = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(workspace.path()).unwrap();
        let literal = root.join("foo\\bar.txt");
        fs::write(&literal, b"literal").unwrap();
        let canonical = dunce::canonicalize(&literal).unwrap();

        assert_eq!(relative_string(&root, &canonical).unwrap(), "foo\\bar.txt");
        let range =
            read_workspace_file_range(&root.to_string_lossy(), "foo\\bar.txt", 0, 7).unwrap();
        assert_eq!(range.bytes, b"literal");
    }

    #[test]
    fn ranged_reads_keep_mixed_file_classification_stable() {
        let workspace = tempfile::tempdir().unwrap();
        fs::write(workspace.path().join("mixed.bin"), b"hello\0world").unwrap();
        let root = workspace.path().to_string_lossy();

        let ascii_range = read_workspace_file_range(&root, "mixed.bin", 0, 5).unwrap();
        let binary_range = read_workspace_file_range(&root, "mixed.bin", 5, 6).unwrap();

        assert!(!ascii_range.is_text);
        assert!(!binary_range.is_text);
        assert_eq!(ascii_range.mime_type, "application/octet-stream");
        assert_eq!(binary_range.mime_type, "application/octet-stream");
    }

    #[test]
    fn binary_preview_mime_is_not_exposed_as_text() {
        let workspace = tempfile::tempdir().unwrap();
        fs::write(workspace.path().join("document.pdf"), b"plain ascii").unwrap();
        let root = workspace.path().to_string_lossy();

        let result = read_workspace_file_range(&root, "document.pdf", 0, 5).unwrap();

        assert!(!result.is_text);
        assert_eq!(result.mime_type, "application/pdf");
    }
}
