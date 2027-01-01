//! One worktree as an external Agent may see it: no links, no second spelling
//! of a name, and nothing that Git ignores unless it is tracked.

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use alera_core::git::is_filesystem_link;
use alera_core::workspace_files::{
    open_workspace_file_root, open_workspace_text_snapshot_reader, path_link_count,
    WorkspaceFileError, WorkspaceFileErrorKind, WorkspaceFileRoot, MAX_REMOTE_READ_BYTES,
};
use git2::Repository;

use super::super::{ErrorCode, ExternalError};
use super::path_rules::{self, DenyList};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Found {
    Missing,
    /// A parent of the path is a file.
    Blocked,
    File {
        size: u64,
        readonly: bool,
    },
    Directory,
}

pub(super) struct Listed {
    pub(super) path: String,
    pub(super) is_directory: bool,
    pub(super) size: u64,
}

pub(super) struct WorktreeView {
    pub(super) root: WorkspaceFileRoot,
    pub(super) repo: Repository,
    tracked_files: HashSet<String>,
    tracked_folders: HashSet<String>,
    denied: DenyList,
}

impl WorktreeView {
    pub(super) fn open(worktree: &Path, denied: DenyList) -> Result<Self, ExternalError> {
        let text = worktree.to_str().ok_or(ErrorCode::Internal)?;
        let root = open_workspace_file_root(text).map_err(file_error)?;
        let repo = Repository::open(root.canonical_path()).map_err(git_error)?;
        let mut tracked_files = HashSet::new();
        let mut tracked_folders = HashSet::new();
        for entry in repo.index().map_err(git_error)?.iter() {
            let Ok(path) = String::from_utf8(entry.path) else {
                continue;
            };
            for (end, _) in path.match_indices('/') {
                tracked_folders.insert(path[..end].to_owned());
            }
            tracked_files.insert(path);
        }
        Ok(Self {
            root,
            repo,
            tracked_files,
            tracked_folders,
            denied,
        })
    }

    pub(super) fn denies(&self, path: &str, is_directory: bool) -> bool {
        self.denied.hides(path, is_directory)
    }

    pub(super) fn path(&self) -> &Path {
        self.root.canonical_path()
    }

    /// What the disk holds at a path whose spelling is allowed, ignored or not.
    pub(super) fn locate(&self, segments: &[&str]) -> Result<Found, ExternalError> {
        let mut current = self.path().to_path_buf();
        for (position, segment) in segments.iter().enumerate() {
            let candidate = current.join(segment);
            let metadata = match fs::symlink_metadata(&candidate) {
                Ok(metadata) => metadata,
                Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Found::Missing),
                Err(_) => return Err(ErrorCode::Internal.into()),
            };
            // The exact name refuses 8.3 short names and other letter case.
            if is_filesystem_link(&candidate, &metadata).map_err(|_| ErrorCode::Internal)?
                || !holds_name(&current, segment)?
            {
                return Err(ErrorCode::PathDenied.into());
            }
            if position + 1 == segments.len() {
                contained(self.path(), &candidate)?;
                return if metadata.is_dir() {
                    Ok(Found::Directory)
                } else if metadata.is_file() {
                    Ok(Found::File {
                        size: metadata.len(),
                        readonly: metadata.permissions().readonly(),
                    })
                } else {
                    Err(ErrorCode::PathDenied.into())
                };
            }
            if !metadata.is_dir() {
                return Ok(Found::Blocked);
            }
            current = candidate;
        }
        Ok(Found::Directory)
    }

    /// Ignored by Git and not tracked.
    pub(super) fn is_hidden(&self, path: &str, is_directory: bool) -> Result<bool, ExternalError> {
        let tracked = if is_directory {
            &self.tracked_folders
        } else {
            &self.tracked_files
        };
        if tracked.contains(path) {
            return Ok(false);
        }
        let asked = if is_directory {
            format!("{path}/")
        } else {
            path.to_owned()
        };
        self.repo.is_path_ignored(asked).map_err(git_error)
    }

    /// A path the Agent named, checked by every rule.
    pub(super) fn named(&self, path: &str) -> Result<Found, ExternalError> {
        let segments = path_rules::segments(path)?;
        let found = self.locate(&segments)?;
        let is_directory = found == Found::Directory;
        if self.denies(path, is_directory) || self.is_hidden(path, is_directory)? {
            return Err(ErrorCode::PathDenied.into());
        }
        if matches!(found, Found::File { .. }) {
            single_name(path_link_count(&self.path().join(path)))?;
        }
        Ok(found)
    }

    /// The visible entries of one folder, which the caller already checked.
    pub(super) fn entries(&self, folder: &str) -> Result<Vec<Listed>, ExternalError> {
        let directory = if folder.is_empty() {
            self.path().to_path_buf()
        } else {
            self.path().join(folder)
        };
        let mut entries = Vec::new();
        for entry in fs::read_dir(directory).map_err(|_| ErrorCode::Internal)? {
            let entry = entry.map_err(|_| ErrorCode::Internal)?;
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            if path_rules::denies_segment(&name) {
                continue;
            }
            let Ok(metadata) = fs::symlink_metadata(entry.path()) else {
                continue;
            };
            if is_filesystem_link(&entry.path(), &metadata).unwrap_or(true)
                || !(metadata.is_dir() || metadata.is_file())
            {
                continue;
            }
            let path = if folder.is_empty() {
                name
            } else {
                format!("{folder}/{name}")
            };
            if path.len() > 1024
                || self.denies(&path, metadata.is_dir())
                || self.is_hidden(&path, metadata.is_dir())?
            {
                continue;
            }
            entries.push(Listed {
                path,
                is_directory: metadata.is_dir(),
                size: if metadata.is_dir() { 0 } else { metadata.len() },
            });
        }
        entries.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(entries)
    }

    /// The whole text of a file that `named` found.
    pub(super) fn text(&self, path: &str, found: Found) -> Result<String, ExternalError> {
        let Found::File { size, .. } = found else {
            return Err(ErrorCode::NotFound.into());
        };
        if size > MAX_REMOTE_READ_BYTES {
            return Err(ErrorCode::TooLarge.into());
        }
        let reader = open_workspace_text_snapshot_reader(&self.root, path, MAX_REMOTE_READ_BYTES)
            .map_err(file_error)?;
        let Some(mut reader) = reader else {
            return Err(ErrorCode::NotText.into());
        };
        // Asked of the handle that is read, so the file cannot be swapped.
        single_name(reader.link_count())?;
        reader
            .read_text()
            .map_err(file_error)?
            .ok_or_else(|| ErrorCode::NotText.into())
    }
}

/// A count that cannot be read is refused as well.
fn single_name(links: io::Result<u64>) -> Result<(), ExternalError> {
    if links.is_ok_and(|links| links == 1) {
        Ok(())
    } else {
        Err(ErrorCode::LinkedFile.into())
    }
}

fn holds_name(directory: &Path, name: &str) -> Result<bool, ExternalError> {
    let entries = fs::read_dir(directory).map_err(|_| ErrorCode::Internal)?;
    Ok(entries
        .filter_map(Result::ok)
        .any(|entry| entry.file_name() == name))
}

fn contained(root: &Path, candidate: &Path) -> Result<(), ExternalError> {
    let resolved: PathBuf = dunce::canonicalize(candidate).map_err(|_| ErrorCode::Internal)?;
    if resolved.starts_with(root) {
        Ok(())
    } else {
        Err(ErrorCode::PathDenied.into())
    }
}

/// Nothing of the local error leaves, only its kind.
pub(super) fn file_error(error: WorkspaceFileError) -> ExternalError {
    match error.kind {
        WorkspaceFileErrorKind::NotFound => ErrorCode::NotFound,
        WorkspaceFileErrorKind::InvalidPath | WorkspaceFileErrorKind::OutsideWorkspace => {
            ErrorCode::PathDenied
        }
        WorkspaceFileErrorKind::Conflict => ErrorCode::StaleFile,
        WorkspaceFileErrorKind::Unsupported | WorkspaceFileErrorKind::Io => ErrorCode::Internal,
    }
    .into()
}

pub(super) fn git_error(_: git2::Error) -> ExternalError {
    ErrorCode::Internal.into()
}
