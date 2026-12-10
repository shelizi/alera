//! Read-only entry properties, with an explicitly requested bounded metadata walk.
use super::*;
use std::time::{Duration, Instant};

pub const MAX_FOLDER_DETAILS_ENTRIES: usize = 10_000;
pub const MAX_FOLDER_DETAILS_DEPTH: usize = 32;
const MAX_SAFE_BYTES: u64 = 9_007_199_254_740_991;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceFolderContents {
    pub files: usize,
    pub folders: usize,
    pub total_bytes: u64,
    pub excluded_entries: usize,
    pub scanned_entries: usize,
    /// Null means the eligible walk finished; otherwise the totals are partial.
    pub limit: Option<&'static str>,
}
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceEntryDetails {
    pub relative_path: String,
    pub absolute_path: String,
    pub path_style: &'static str,
    pub is_directory: bool,
    pub include_hidden: bool,
    pub file_size_bytes: Option<u64>,
    pub modified_at_ms: Option<u64>,
    pub contents: Option<WorkspaceFolderContents>,
}
fn io(error: std::io::Error, path: &str) -> WorkspaceFileError {
    WorkspaceFileError::from_io(error, path)
}
fn eligible(name: &str, include_hidden: bool) -> bool {
    safe_component(name) && !name.contains('\u{fffd}') && (include_hidden || !name.starts_with('.'))
}
fn nested_git(dir: &Dir, context: &str) -> Result<bool, WorkspaceFileError> {
    match dir.symlink_metadata(".git") {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(io(e, context)),
    }
}
struct Walk {
    result: WorkspaceFolderContents,
    max_entries: usize,
    max_depth: usize,
    deadline: Instant,
    include_hidden: bool,
}
impl Walk {
    fn new(include_hidden: bool, max_entries: usize, max_depth: usize, duration: Duration) -> Self {
        Self {
            result: WorkspaceFolderContents {
                files: 0,
                folders: 0,
                total_bytes: 0,
                excluded_entries: 0,
                scanned_entries: 0,
                limit: None,
            },
            max_entries,
            max_depth,
            deadline: Instant::now() + duration,
            include_hidden,
        }
    }
    fn stop(&mut self, reason: &'static str) {
        if self.result.limit.is_none() {
            self.result.limit = Some(reason);
        }
    }
    fn check_time(&mut self) -> bool {
        if Instant::now() >= self.deadline {
            self.stop("timeLimit");
        }
        self.result.limit.is_some()
    }
    fn scan(&mut self, dir: &Dir, depth: usize, context: &str) -> Result<(), WorkspaceFileError> {
        if self.check_time() {
            return Ok(());
        }
        for item in dir.entries().map_err(|e| io(e, context))? {
            if self.check_time() {
                break;
            }
            if self.result.scanned_entries >= self.max_entries {
                self.stop("entryLimit");
                break;
            }
            self.result.scanned_entries += 1;
            let item = item.map_err(|e| io(e, context))?;
            let Ok(name) = item.file_name().into_string() else {
                self.result.excluded_entries += 1;
                continue;
            };
            if !eligible(&name, self.include_hidden) {
                self.result.excluded_entries += 1;
                continue;
            }
            let metadata = dir.symlink_metadata(&name).map_err(|e| io(e, context))?;
            if metadata.file_type().is_symlink() {
                self.result.excluded_entries += 1;
            } else if metadata.is_dir() {
                if depth >= self.max_depth {
                    self.stop("depthLimit");
                    break;
                }
                let child = dir.open_dir_nofollow(&name).map_err(|e| io(e, context))?;
                if nested_git(&child, context)? {
                    self.result.excluded_entries += 1;
                    continue;
                }
                self.result.folders += 1;
                self.scan(&child, depth + 1, context)?;
                if self.result.limit.is_some() {
                    break;
                }
            } else if metadata.is_file() {
                if metadata.len() > MAX_SAFE_BYTES.saturating_sub(self.result.total_bytes) {
                    self.stop("sizeLimit");
                    break;
                }
                self.result.total_bytes += metadata.len();
                self.result.files += 1;
            } else {
                self.result.excluded_entries += 1;
            }
        }
        Ok(())
    }
}

pub fn inspect_workspace_entry_details(
    root: &WorkspaceFileRoot,
    relative_path: &str,
    expected_directory: bool,
    include_hidden: bool,
    calculate_contents: bool,
) -> Result<WorkspaceEntryDetails, WorkspaceFileError> {
    if relative_path.is_empty()
        || !safe_directory(relative_path)
        || relative_path.contains('\u{fffd}')
        || (calculate_contents && !expected_directory)
    {
        return Err(invalid("Invalid entry details path or calculation"));
    }
    let (directory, name) = source_parts(relative_path)?;
    if !include_hidden && name.starts_with('.') {
        return Err(invalid("Hidden entry is outside the selected view"));
    }
    let parents = parent_chain(root, directory)?;
    let parent = parents.last().unwrap();
    reject_workspace_symlink(parent, std::ffi::OsStr::new(name), relative_path)?;
    let meta = parent
        .symlink_metadata(name)
        .map_err(|e| io(e, relative_path))?;
    if (expected_directory && !meta.is_dir()) || (!expected_directory && !meta.is_file()) {
        return Err(conflict("Selected entry type changed"));
    }
    let mut contents = None;
    let mut directory_handle = None;
    if expected_directory {
        let child = parent
            .open_dir_nofollow(name)
            .map_err(|e| io(e, relative_path))?;
        if nested_git(&child, relative_path)? {
            return Err(invalid(
                "Nested Git repository or worktree is outside this operation",
            ));
        }
        if calculate_contents {
            let mut walk = Walk::new(
                include_hidden,
                MAX_FOLDER_DETAILS_ENTRIES,
                MAX_FOLDER_DETAILS_DEPTH,
                Duration::from_secs(5),
            );
            walk.scan(&child, 0, relative_path)?;
            contents = Some(walk.result);
        }
        directory_handle = Some(child);
    }
    // Recheck the pinned chain and the selected entry after the metadata walk.
    let fresh = parent_chain(root, directory)?;
    for (old, new) in parents.iter().zip(&fresh) {
        if directory_identity(old, relative_path)? != directory_identity(new, relative_path)? {
            return Err(conflict("Entry parent changed; refresh"));
        }
    }
    let fresh_parent = fresh.last().unwrap();
    reject_workspace_symlink(fresh_parent, std::ffi::OsStr::new(name), relative_path)?;
    let current = fresh_parent
        .symlink_metadata(name)
        .map_err(|e| io(e, relative_path))?;
    if let Some(child) = directory_handle.as_ref() {
        let reopened = fresh_parent
            .open_dir_nofollow(name)
            .map_err(|e| io(e, relative_path))?;
        if directory_identity(child, relative_path)?
            != directory_identity(&reopened, relative_path)?
            || nested_git(&reopened, relative_path)?
        {
            return Err(conflict("Folder changed; refresh"));
        }
    } else if !current.is_file() {
        return Err(conflict("File changed; refresh"));
    }
    if directory_identity(&root.directory, relative_path)?
        != Handle::from_path(root.canonical_path()).map_err(|e| io(e, relative_path))?
    {
        return Err(conflict("Workspace root changed; refresh"));
    }
    let mut absolute = root.canonical_path().to_path_buf();
    for component in relative_path.split('/') {
        absolute.push(component);
    }
    let absolute = absolute
        .to_str()
        .filter(|s| s.len() <= 32768 && !s.chars().any(char::is_control) && !s.contains('\u{fffd}'))
        .ok_or_else(|| invalid("Host path cannot be represented safely"))?
        .to_owned();
    let modified_at_ms = current
        .modified()
        .ok()
        .and_then(|value| value.into_std().duration_since(std::time::UNIX_EPOCH).ok())
        .and_then(|value| u64::try_from(value.as_millis()).ok())
        .filter(|value| *value <= 8_640_000_000_000_000);
    let file_size_bytes = if expected_directory {
        None
    } else {
        if current.len() > MAX_SAFE_BYTES {
            return Err(invalid("File size exceeds supported integer range"));
        }
        Some(current.len())
    };
    Ok(WorkspaceEntryDetails {
        relative_path: relative_path.into(),
        absolute_path: absolute,
        path_style: if cfg!(windows) { "windows" } else { "posix" },
        is_directory: expected_directory,
        include_hidden,
        file_size_bytes,
        modified_at_ms,
        contents,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn metadata_walk_counts_regular_files_empty_folders_and_hidden_policy() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("data");
        fs::create_dir_all(folder.join("nested/empty")).unwrap();
        fs::create_dir_all(folder.join("external/.git")).unwrap();
        fs::write(folder.join("external/secret"), [1; 20]).unwrap();
        fs::write(folder.join("nested/資料.bin"), [0, 128, 255]).unwrap();
        fs::write(folder.join("empty.txt"), []).unwrap();
        fs::write(folder.join(".hidden"), [1; 5]).unwrap();
        fs::create_dir(folder.join(".svn")).unwrap();
        let root = open_workspace_file_root(&temp.path().to_string_lossy()).unwrap();
        let lazy = inspect_workspace_entry_details(&root, "data", true, false, false).unwrap();
        assert!(lazy.contents.is_none());
        assert_eq!(
            Path::new(&lazy.absolute_path),
            root.canonical_path().join("data")
        );
        let actual = inspect_workspace_entry_details(&root, "data", true, false, true)
            .unwrap()
            .contents
            .unwrap();
        assert_eq!(
            (
                actual.files,
                actual.folders,
                actual.total_bytes,
                actual.excluded_entries,
                actual.scanned_entries
            ),
            (2, 2, 3, 3, 7)
        );
        assert_eq!(actual.limit, None);
        let hidden = inspect_workspace_entry_details(&root, "data", true, true, true)
            .unwrap()
            .contents
            .unwrap();
        assert_eq!(
            (hidden.files, hidden.total_bytes, hidden.excluded_entries),
            (3, 8, 2)
        );
        let binary =
            inspect_workspace_entry_details(&root, "data/nested/資料.bin", false, false, false)
                .unwrap();
        assert_eq!(binary.file_size_bytes, Some(3));
        assert!(binary.contents.is_none());
        assert!(binary.modified_at_ms.is_some());
        assert_eq!(
            Path::new(&binary.absolute_path),
            root.canonical_path()
                .join("data")
                .join("nested")
                .join("資料.bin")
        );
    }
    #[test]
    fn invalid_protected_stale_type_and_nested_git_paths_are_refused() {
        let temp = tempfile::tempdir().unwrap();
        fs::create_dir_all(temp.path().join("nested/.git")).unwrap();
        fs::write(temp.path().join("file"), b"abc").unwrap();
        let root = open_workspace_file_root(&temp.path().to_string_lossy()).unwrap();
        for path in [
            "",
            "../file",
            "./file",
            "file/../file",
            "C:/file",
            "file:stream",
            ".git/file",
            "nested/.git",
            "nested",
        ] {
            assert!(
                inspect_workspace_entry_details(&root, path, true, true, false).is_err(),
                "{path}"
            );
        }
        assert!(inspect_workspace_entry_details(&root, "file", true, true, false).is_err());
        assert!(inspect_workspace_entry_details(&root, "file", false, true, true).is_err());
        assert!(inspect_workspace_entry_details(&root, "missing", false, true, false).is_err());
    }
    #[test]
    fn incomplete_metadata_walk_never_claims_a_complete_total() {
        let temp = tempfile::tempdir().unwrap();
        fs::create_dir_all(temp.path().join("data/nested")).unwrap();
        fs::write(temp.path().join("data/nested/b"), b"xyz").unwrap();
        fs::write(temp.path().join("data/a"), b"abc").unwrap();
        let root = open_workspace_file_root(&temp.path().to_string_lossy()).unwrap();
        let data = root.directory.open_dir_nofollow("data").unwrap();
        let mut entries = Walk::new(true, 1, 32, Duration::from_secs(5));
        entries.scan(&data, 0, "data").unwrap();
        assert_eq!(entries.result.scanned_entries, 1);
        assert_eq!(entries.result.limit, Some("entryLimit"));
        let mut depth = Walk::new(true, 10, 0, Duration::from_secs(5));
        depth.scan(&data, 0, "data").unwrap();
        assert_eq!(depth.result.limit, Some("depthLimit"));
        let mut expired = Walk::new(true, 10, 32, Duration::ZERO);
        expired.scan(&data, 0, "data").unwrap();
        assert_eq!(expired.result.limit, Some("timeLimit"));
        assert_eq!(expired.result.scanned_entries, 0);
    }
    #[cfg(unix)]
    #[test]
    fn symlinks_are_excluded_and_never_used_as_targets() {
        let temp = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        fs::write(other.path().join("secret"), [1; 50]).unwrap();
        fs::create_dir(temp.path().join("data")).unwrap();
        std::os::unix::fs::symlink(other.path(), temp.path().join("data/link")).unwrap();
        let root = open_workspace_file_root(&temp.path().to_string_lossy()).unwrap();
        let summary = inspect_workspace_entry_details(&root, "data", true, true, true)
            .unwrap()
            .contents
            .unwrap();
        assert_eq!(summary.total_bytes, 0);
        assert_eq!(summary.excluded_entries, 1);
        assert!(inspect_workspace_entry_details(&root, "data/link", true, true, false).is_err());
        assert!(
            inspect_workspace_entry_details(&root, "data/link/secret", false, true, false).is_err()
        );
    }
}
