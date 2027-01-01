//! Explicit, guarded filesystem mutations for the experimental GPUI Explorer.
//! The caller must provide an action and confirmation; merely browsing or
//! indexing must never reach this module. No symlinks or Git metadata writes.
use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, Read};
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;

const MAX_NAME_BYTES: usize = 255;
/// Upper bound for one Explorer gesture; the OS clipboard has the same bound.
pub const MAX_BATCH_ITEMS: usize = 1_000;
// Copies run off the UI thread, so these only stop a runaway operation. Tests
// use small values because NTFS reserves the whole length of a test file.
#[cfg(not(test))]
const MAX_RECURSIVE_ENTRIES: usize = 200_000;
#[cfg(not(test))]
const MAX_COPY_BYTES: u64 = 64 * 1024 * 1024 * 1024;
#[cfg(not(test))]
const MAX_SINGLE_FILE_BYTES: u64 = 32 * 1024 * 1024 * 1024;
#[cfg(test)]
const MAX_RECURSIVE_ENTRIES: usize = 4_096;
#[cfg(test)]
const MAX_COPY_BYTES: u64 = 64 * 1024 * 1024;
#[cfg(test)]
const MAX_SINGLE_FILE_BYTES: u64 = 32 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct ExplorerFiles {
    root: PathBuf,
}

impl ExplorerFiles {
    pub fn new(root: impl AsRef<Path>) -> io::Result<Self> {
        let root = dunce::canonicalize(root)?;
        if !root.is_dir() {
            return Err(invalid("Explorer workspace is not a directory"));
        }
        Ok(Self { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Reveals are read-only, but must honor the same workspace, symlink,
    /// and protected-path boundaries as Explorer file operations.
    pub fn reveal_target(&self, candidate: &Path) -> io::Result<PathBuf> {
        let path = self.existing(candidate)?;
        let kind = fs::symlink_metadata(&path)?.file_type();
        if !kind.is_file() && !kind.is_dir() {
            return Err(invalid("Only normal files and folders can be revealed"));
        }
        Ok(path)
    }

    /// A document tab must still refer to a normal workspace file, never
    /// a replacement directory or a link planted after the tab was opened.
    pub fn preview_file_action_target(&self, candidate: &Path) -> io::Result<PathBuf> {
        let path = self.reveal_target(candidate)?;
        if !path.is_file() {
            return Err(invalid("Preview target is no longer a workspace file"));
        }
        Ok(path)
    }

    /// Preview Git commands are scoped to the active workspace's own repository.
    /// A nested repository cannot silently select another HEAD or branch list.
    pub fn preview_git_action_relative(&self, candidate: &Path) -> Result<PathBuf, String> {
        let target = self.preview_file_action_target(candidate).map_err(|error| error.to_string())?;
        let parent = target.parent().ok_or("Preview file has no parent")?;
        let repo = git2::Repository::discover(parent).map_err(|error| error.to_string())?;
        let workdir = repo.workdir().ok_or("Preview file is not in a Git worktree")?;
        let canonical = dunce::canonicalize(workdir).map_err(|error| error.to_string())?;
        if canonical != self.root {
            return Err("Preview file is not in the active Git worktree".into());
        }
        target.strip_prefix(&self.root).map(Path::to_path_buf).map_err(|error| error.to_string())
    }

    /// Native clipboard and OS drag transfer an entire folder outside Alera's
    /// control. Audit all descendants up front so a selected folder cannot
    /// accidentally expose `.git`, `.worktrees`, junctions or symlinks.
    pub fn native_transfer_target(&self, candidate: &Path) -> io::Result<(PathBuf, bool)> {
        let path = self.reveal_target(candidate)?;
        let is_dir = path.is_dir();
        if is_dir {
            let mut remaining = MAX_RECURSIVE_ENTRIES;
            self.audit_tree(&path, &mut remaining)?;
        }
        Ok((path, is_dir))
    }

    /// Show an explicitly selected file or folder in the system file manager.
    /// The file is never opened/executed and no shell command is involved.
    pub fn reveal_in_file_manager(&self, candidate: &Path) -> io::Result<()> {
        let target = self.reveal_target(candidate)?;
        #[cfg(target_os = "windows")]
        let mut command = {
            let mut command = alera_core::child_process::windowless_command("explorer.exe");
            command.arg(format!("/select,{}", target.display()));
            // What the user opens from there inherits its environment.
            alera_core::executable_search::for_user_command(&mut command);
            command
        };
        #[cfg(target_os = "macos")]
        let mut command = {
            let mut command = alera_core::child_process::windowless_command("open");
            command.arg("-R").arg(&target);
            command
        };
        #[cfg(target_os = "linux")]
        let mut command = {
            let mut command = alera_core::child_process::windowless_command("xdg-open");
            // No portable select-file flag on Linux file managers.
            command.arg(target.parent().unwrap_or(&target));
            command
        };
        #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
        return Err(io::Error::new(
            ErrorKind::Unsupported,
            "Showing files in the OS file manager is unsupported",
        ));
        #[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
        {
            command
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()?;
            Ok(())
        }
    }

    fn existing(&self, candidate: &Path) -> io::Result<PathBuf> {
        let relative = candidate
            .strip_prefix(&self.root)
            .map_err(|_| forbidden("Path outside the active workspace"))?;
        if relative.as_os_str().is_empty() {
            return Err(forbidden("Cannot modify workspace root"));
        }
        let mut checked = self.root.clone();
        for component in relative.components() {
            let Component::Normal(part) = component else {
                return Err(forbidden("Invalid relative path"));
            };
            check_name(part.to_string_lossy().as_ref())?;
            checked.push(part);
            if fs::symlink_metadata(&checked)?.file_type().is_symlink() {
                return Err(forbidden("Symlink or junction refused"));
            }
        }
        let canonical = dunce::canonicalize(&checked)?;
        if !canonical.starts_with(&self.root) || canonical != checked {
            return Err(forbidden("Path is not a canonical workspace child"));
        }
        Ok(canonical)
    }

    fn folder(&self, candidate: &Path) -> io::Result<PathBuf> {
        if candidate == self.root {
            return Ok(self.root.clone());
        }
        let path = self.existing(candidate)?;
        if !path.is_dir() {
            return Err(invalid("Destination is not a folder"));
        }
        Ok(path)
    }

    /// Resolve a native OS drop from the actual row under the pointer.
    /// Blank space is root; a file row means its parent; a folder means
    /// itself. A stale, outside or protected path is an error, not a root
    /// fallback or the last unrelated Explorer selection.
    pub fn external_drop_folder(&self, hovered_row: Option<&Path>) -> io::Result<PathBuf> {
        let Some(row) = hovered_row else {
            return Ok(self.root.clone());
        };
        let canonical = self.existing(row)?;
        if canonical.is_dir() {
            return Ok(canonical);
        }
        if canonical.is_file() {
            return self.folder(
                canonical
                    .parent()
                    .ok_or_else(|| invalid("Dropped file has no parent directory"))?,
            );
        }
        Err(invalid("Explorer drop target must be a file or directory"))
    }

    fn destination(&self, parent: &Path, name: &str) -> io::Result<PathBuf> {
        check_name(name)?;
        let parent = self.folder(parent)?;
        let dest = parent.join(name);
        match fs::symlink_metadata(&dest) {
            Ok(_) => Err(io::Error::new(
                ErrorKind::AlreadyExists,
                "Target already exists",
            )),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(dest),
            Err(error) => Err(error),
        }
    }

    /// `name`, or Classic's "name copy", "name copy 2" when that is taken.
    fn free_destination(&self, parent: &Path, name: &str, is_file: bool) -> io::Result<PathBuf> {
        match self.destination(parent, name) {
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                self.copy_destination(parent, name, is_file)
            }
            other => other,
        }
    }

    fn copy_destination(&self, parent: &Path, name: &str, is_file: bool) -> io::Result<PathBuf> {
        // A directory's dots are part of its name, not an extension.
        let (stem, extension) = match name.rfind('.') {
            Some(dot) if is_file && dot > 0 => name.split_at(dot),
            _ => (name, ""),
        };
        for index in 1..=9_999 {
            let suffix = if index == 1 { " copy".to_owned() } else { format!(" copy {index}") };
            match self.destination(parent, &format!("{stem}{suffix}{extension}")) {
                Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
                other => return other,
            }
        }
        Err(io::Error::new(ErrorKind::AlreadyExists, "No available copy name"))
    }

    pub fn create_file(&self, folder: &Path, name: &str) -> io::Result<PathBuf> {
        let path = self.destination(folder, name)?;
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)?;
        Ok(path)
    }

    pub fn create_folder(&self, folder: &Path, name: &str) -> io::Result<PathBuf> {
        let path = self.destination(folder, name)?;
        fs::create_dir(&path)?;
        Ok(path)
    }

    pub fn rename(&self, original: &Path, new_name: &str) -> io::Result<PathBuf> {
        let source = self.existing(original)?;
        let parent = source.parent().ok_or_else(|| forbidden("Missing parent"))?;
        check_name(new_name)?;
        let candidate = parent.join(new_name);
        // Changing only the letter case names the same entry on Windows/macOS.
        let same_entry = candidate != source
            && dunce::canonicalize(&candidate).is_ok_and(|existing| existing == source);
        let dest = if same_entry { candidate } else { self.destination(parent, new_name)? };
        fs::rename(&source, &dest)?;
        Ok(dest)
    }

    pub fn move_into(&self, original: &Path, dest_folder: &Path) -> io::Result<PathBuf> {
        let source = self.existing(original)?;
        let folder = self.folder(dest_folder)?;
        if folder == source || folder.starts_with(&source) {
            return Err(forbidden("Cannot move a folder into itself"));
        }
        let name = source
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| invalid("Invalid source filename"))?;
        if source.parent() == Some(folder.as_path()) {
            return Ok(source);
        }
        let dest = self.free_destination(&folder, name, source.is_file())?;
        fs::rename(&source, &dest)?;
        Ok(dest)
    }

    /// Copy a normal file or directory into an existing workspace folder.
    /// Every destination is new: no overwrite, no symlink following, and
    /// copying into one's own subtree is prohibited.
    pub fn copy_into(&self, original: &Path, dest_folder: &Path) -> io::Result<PathBuf> {
        let source = self.existing(original)?;
        let folder = self.folder(dest_folder)?;
        if folder == source || folder.starts_with(&source) {
            return Err(forbidden("Cannot copy a folder into itself"));
        }
        let name = source
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| invalid("Invalid source filename"))?;
        let destination = self.free_destination(&folder, name, source.is_file())?;
        self.copy_to_exact(&source, &destination)?;
        Ok(destination)
    }

    /// Explicit OS file-manager drop/import. Unlike ordinary Copy/Cut this
    /// accepts an outside source, but never follows a symlink, overwrites a
    /// destination, or imports Git metadata. Limits apply to directories too.
    pub fn import_external(&self, source: &Path, dest_folder: &Path) -> io::Result<PathBuf> {
        let folder = self.folder(dest_folder)?;
        let file_type = fs::symlink_metadata(source)?.file_type();
        if !file_type.is_file() && !file_type.is_dir() {
            return Err(forbidden(
                "External import refuses symlinks and special files",
            ));
        }
        let source = dunce::canonicalize(source)?;
        // An external folder may contain the active workspace itself.
        // Reject this before creating a destination inside the source tree.
        if folder == source || folder.starts_with(&source) {
            return Err(forbidden("Cannot import a folder into itself"));
        }
        if source.starts_with(&self.root) {
            return self.copy_into(&source, &folder);
        }
        let name = source
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| invalid("External file has no valid name"))?;
        let destination = self.free_destination(&folder, name, file_type.is_file())?;
        let mut pending = vec![(source.clone(), destination.clone())];
        let mut entries_left = MAX_RECURSIVE_ENTRIES;
        let mut bytes_left = MAX_COPY_BYTES;
        let mut created_root = false;
        let result = (|| -> io::Result<()> {
            while let Some((from, to)) = pending.pop() {
                if entries_left == 0 {
                    return Err(forbidden("External import exceeds entry limit"));
                }
                entries_left -= 1;
                let file_type = fs::symlink_metadata(&from)?.file_type();
                if !file_type.is_dir() && !file_type.is_file() {
                    return Err(forbidden("External import refuses symlink/special files"));
                }
                let canonical = dunce::canonicalize(&from)?;
                if canonical != from || !canonical.starts_with(&source) {
                    return Err(forbidden("External source escaped its selected root"));
                }
                if file_type.is_dir() {
                    fs::create_dir(&to)?;
                    if to == destination {
                        created_root = true;
                    }
                    queue_copy_children(&canonical, &to, &mut pending, entries_left)?;
                } else {
                    let size = fs::metadata(&canonical)?.len();
                    if size > MAX_SINGLE_FILE_BYTES || size > bytes_left {
                        return Err(forbidden("External import exceeded size budget"));
                    }
                    let reader = fs::File::open(&canonical)?;
                    let mut writer = OpenOptions::new().write(true).create_new(true).open(&to)?;
                    if to == destination {
                        created_root = true;
                    }
                    let transferred = io::copy(&mut reader.take(size + 1), &mut writer)?;
                    if transferred != size || transferred > bytes_left {
                        return Err(forbidden("External source changed while copying"));
                    }
                    bytes_left -= transferred;
                }
            }
            Ok(())
        })();
        if result.is_err() && created_root {
            // Only undo our newly created destination, never external source.
            if let Ok(meta) = fs::symlink_metadata(&destination) {
                if meta.file_type().is_dir() {
                    let _ = fs::remove_dir_all(&destination);
                } else if meta.file_type().is_file() {
                    let _ = fs::remove_file(&destination);
                }
            }
        }
        result.map(|()| destination)
    }

    /// Make a sibling copy with a collision-free name, preserving source.
    pub fn duplicate(&self, original: &Path) -> io::Result<PathBuf> {
        let source = self.existing(original)?;
        let parent = source.parent().ok_or_else(|| forbidden("Missing parent"))?;
        let name = source
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| invalid("Invalid filename"))?;
        let destination = self.copy_destination(parent, name, source.is_file())?;
        self.copy_to_exact(&source, &destination)?;
        Ok(destination)
    }

    fn copy_to_exact(&self, source: &Path, destination: &Path) -> io::Result<()> {
        let mut pending = vec![(source.to_path_buf(), destination.to_path_buf())];
        let mut remaining_entries = MAX_RECURSIVE_ENTRIES;
        let mut remaining_bytes = MAX_COPY_BYTES;
        let mut created_destination = false;
        let result = (|| -> io::Result<()> {
            while let Some((from, to)) = pending.pop() {
                if remaining_entries == 0 {
                    return Err(forbidden("Copy exceeds the entry limit"));
                }
                remaining_entries -= 1;
                let from = self.existing(&from)?;
                let kind = fs::symlink_metadata(&from)?.file_type();
                if kind.is_dir() {
                    fs::create_dir(&to)?;
                    if to == destination {
                        created_destination = true;
                    }
                    queue_copy_children(&from, &to, &mut pending, remaining_entries)?;
                } else if kind.is_file() {
                    let size = fs::metadata(&from)?.len();
                    if size > MAX_SINGLE_FILE_BYTES || size > remaining_bytes {
                        return Err(forbidden("Copy exceeds the size limit"));
                    }
                    let reader = fs::File::open(&from)?;
                    let mut writer = OpenOptions::new().write(true).create_new(true).open(&to)?;
                    if to == destination {
                        created_destination = true;
                    }
                    let copied = io::copy(&mut reader.take(size.saturating_add(1)), &mut writer)?;
                    if copied != size || copied > remaining_bytes {
                        return Err(forbidden("Source changed or copy exceeded byte limit"));
                    }
                    remaining_bytes -= copied;
                } else {
                    return Err(forbidden("Cannot copy special filesystem entries"));
                }
            }
            Ok(())
        })();
        if result.is_err() && created_destination {
            // Clean only the newly created destination, never source.
            if let Ok(meta) = fs::symlink_metadata(destination) {
                if meta.file_type().is_dir() {
                    let _ = fs::remove_dir_all(destination);
                } else if meta.file_type().is_file() {
                    let _ = fs::remove_file(destination);
                }
            }
        }
        result
    }

    /// The trash moves one entry as a whole and never follows what is inside,
    /// so only the entry itself has to be an ordinary workspace item.
    fn trash_target(&self, original: &Path) -> io::Result<PathBuf> {
        let path = self.existing(original)?;
        let file_type = fs::symlink_metadata(&path)?.file_type();
        if !file_type.is_dir() && !file_type.is_file() {
            return Err(forbidden("Unsupported filesystem entry"));
        }
        Ok(path)
    }

    /// Bounded, iterative audit run before a folder is copied, moved or exported. Every entry is
    /// revalidated through `existing`, so symlinks, junctions, path escapes,
    /// and protected `.git`/`.worktrees` components refuse the whole operation.
    /// An explicit stack keeps arbitrarily deep trees from overflowing the
    /// call stack; `remaining` still caps the total entry count.
    fn audit_tree(&self, folder: &Path, remaining: &mut usize) -> io::Result<()> {
        let mut pending = vec![folder.to_path_buf()];
        while let Some(dir) = pending.pop() {
            for child in fs::read_dir(&dir)? {
                let child = child?;
                if *remaining == 0 {
                    return Err(forbidden("Folder has too many entries"));
                }
                *remaining -= 1;
                let path = self.existing(&child.path())?;
                let file_type = fs::symlink_metadata(&path)?.file_type();
                if file_type.is_dir() {
                    pending.push(path);
                } else if !file_type.is_file() {
                    return Err(forbidden("Special filesystem entry refused"));
                }
            }
        }
        Ok(())
    }
}

/// The remaining entry budget covers *all* outstanding paths, including
/// siblings already on the stack. Reject oversized directories while
/// enumerating them, rather than allocating an unbounded pending vector.
fn queue_copy_children(
    source: &Path,
    destination: &Path,
    pending: &mut Vec<(PathBuf, PathBuf)>,
    remaining_entries: usize,
) -> io::Result<()> {
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        if pending.len() >= remaining_entries {
            return Err(forbidden("Copy exceeds the entry limit"));
        }
        let name = entry.file_name();
        check_name(
            name.to_str()
                .ok_or_else(|| invalid("Invalid child filename"))?,
        )?;
        pending.push((entry.path(), destination.join(name)));
    }
    Ok(())
}

fn check_name(name: &str) -> io::Result<()> {
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.trim() != name
        || name.ends_with('.')
        || name.len() > MAX_NAME_BYTES
        || name.chars().any(|c| matches!(c, '/' | '\\' | ':' | '\0'))
        || name.chars().any(char::is_control)
        || matches!(name.to_ascii_lowercase().as_str(), ".git" | ".worktrees")
    {
        return Err(forbidden("Invalid or protected filename"));
    }
    #[cfg(windows)]
    {
        if name
            .chars()
            .any(|c| matches!(c, '<' | '>' | '"' | '|' | '?' | '*'))
        {
            return Err(forbidden("Invalid Windows filename"));
        }
        let base = name.split('.').next().unwrap_or("").to_ascii_uppercase();
        if matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL")
            || ["COM", "LPT"].iter().any(|prefix| {
                base.strip_prefix(prefix).is_some_and(|suffix| {
                    suffix.len() == 1 && matches!(suffix.as_bytes()[0], b'1'..=b'9')
                })
            })
        {
            return Err(forbidden("Reserved Windows filename"));
        }
    }
    Ok(())
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(ErrorKind::InvalidInput, message)
}
/// Local Explorer clipboard; never trusts OS clipboard text as a path to
/// overwrite and never moves a file across different Git worktrees.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExplorerClipboardMode {
    Copy,
    Cut,
}

#[derive(Debug, Clone)]
pub struct ExplorerClipboard {
    workspace_root: PathBuf,
    selected: PathBuf,
    mode: ExplorerClipboardMode,
}

impl ExplorerClipboard {
    pub fn capture(
        files: &ExplorerFiles,
        selected: &Path,
        mode: ExplorerClipboardMode,
    ) -> io::Result<Self> {
        let selected = files.existing(selected)?;
        if selected
            .components()
            .any(|part| matches!(part, Component::Normal(name) if name == ".git" || name == ".worktrees"))
        {
            return Err(forbidden("Git metadata may not enter the Explorer clipboard"));
        }
        Ok(Self {
            workspace_root: files.root().to_path_buf(),
            selected,
            mode,
        })
    }

    pub fn source(&self) -> &Path {
        &self.selected
    }

    pub fn mode(&self) -> ExplorerClipboardMode {
        self.mode
    }

    /// Successful Cut clears clipboard; failure keeps source and clipboard.
    pub fn paste_into(
        &mut self,
        files: &ExplorerFiles,
        destination_folder: &Path,
    ) -> io::Result<PathBuf> {
        if files.root() != self.workspace_root {
            return Err(forbidden(
                "Paste across workspaces requires explicit import",
            ));
        }
        let result = match self.mode {
            ExplorerClipboardMode::Copy => files.copy_into(&self.selected, destination_folder),
            ExplorerClipboardMode::Cut => files.move_into(&self.selected, destination_folder),
        }?;
        if self.mode == ExplorerClipboardMode::Cut {
            self.selected.clear();
        }
        Ok(result)
    }

    pub fn consumed(&self) -> bool {
        self.selected.as_os_str().is_empty()
    }
}

/// Clipboard for several selected items. All source paths are validated
/// before capture, and a paste preflights every destination before writing
/// the first byte. A directory selection subsumes nested selected children.
/// This remains workspace-local; it never reads arbitrary OS clipboard paths.
#[derive(Debug, Clone)]
pub struct ExplorerClipboardBatch {
    workspace_root: PathBuf,
    entries: Vec<ExplorerClipboard>,
    moved: Vec<(PathBuf, PathBuf)>,
}

impl ExplorerClipboardBatch {
    pub fn capture(
        files: &ExplorerFiles,
        paths: &[PathBuf],
        mode: ExplorerClipboardMode,
    ) -> io::Result<Self> {
        if paths.is_empty() || paths.len() > MAX_BATCH_ITEMS {
            return Err(invalid("Select between 1 and 1,000 Explorer items"));
        }
        let mut canonical = paths
            .iter()
            .map(|path| files.existing(path))
            .collect::<io::Result<Vec<_>>>()?;
        canonical.sort();
        canonical.dedup();
        let top_level: Vec<_> = canonical
            .iter()
            .filter(|path| {
                !canonical.iter().any(|parent| {
                    parent.as_path() != path.as_path() && path.starts_with(parent.as_path())
                })
            })
            .collect();
        let entries = top_level
            .into_iter()
            .map(|path| ExplorerClipboard::capture(files, path, mode))
            .collect::<io::Result<Vec<_>>>()?;
        Ok(Self {
            workspace_root: files.root().to_path_buf(),
            entries,
            moved: Vec::new(),
        })
    }

    /// Every item the last paste really moved, as (old, new), including the
    /// ones finished before an error, so open tabs can follow their files.
    pub fn take_moved(&mut self) -> Vec<(PathBuf, PathBuf)> {
        std::mem::take(&mut self.moved)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Match OS file clipboard content with this guarded in-app batch.
    pub fn source_paths(&self) -> Vec<PathBuf> {
        let mut paths = self
            .entries
            .iter()
            .map(|entry| entry.source().to_path_buf())
            .collect::<Vec<_>>();
        paths.sort();
        paths
    }

    pub fn consumed(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn paste_into(
        &mut self,
        files: &ExplorerFiles,
        destination_folder: &Path,
    ) -> io::Result<Vec<PathBuf>> {
        if files.root() != self.workspace_root {
            return Err(forbidden("Cannot paste a batch across workspaces"));
        }
        let destination_folder = files.folder(destination_folder)?;
        // Do not begin mutating until all predictable errors are rejected.
        for clipboard in &self.entries {
            let source = files.existing(clipboard.source())?;
            if source.is_dir() {
                // Re-audit before any copy or move. Directory contents may
                // have changed since the clipboard was captured.
                let mut remaining = MAX_RECURSIVE_ENTRIES;
                files.audit_tree(&source, &mut remaining)?;
            }
            if destination_folder == source || destination_folder.starts_with(&source) {
                return Err(forbidden("Cannot paste a folder into itself"));
            }
        }
        let mut completed = Vec::new();
        let total = self.entries.len();
        for index in 0..total {
            let source = self.entries[index].source().to_path_buf();
            match self.entries[index].paste_into(files, &destination_folder) {
                Ok(path) => {
                    if self.entries[index].consumed() && path != source {
                        self.moved.push((source, path.clone()));
                    }
                    completed.push(path);
                }
                Err(error) => {
                    self.entries.retain(|clip| !clip.consumed());
                    return Err(io::Error::new(
                        error.kind(),
                        format!(
                            "Batch paste stopped after {} of {} item(s): {error}",
                            completed.len(),
                            total
                        ),
                    ));
                }
            }
        }
        self.entries.retain(|clip| !clip.consumed());
        Ok(completed)
    }
}

/// The items a Delete dialog shows and, once confirmed, moves to the OS trash.
#[derive(Debug, Clone)]
pub struct ExplorerDeleteBatch {
    workspace_root: PathBuf,
    generation: u64,
    targets: Vec<PathBuf>,
}

impl ExplorerDeleteBatch {
    pub fn capture(files: &ExplorerFiles, paths: &[PathBuf], generation: u64) -> io::Result<Self> {
        if paths.is_empty() || paths.len() > MAX_BATCH_ITEMS {
            return Err(invalid("Select between 1 and 1,000 Explorer items"));
        }
        let mut canonical = paths
            .iter()
            .map(|path| files.trash_target(path))
            .collect::<io::Result<Vec<_>>>()?;
        canonical.sort();
        canonical.dedup();
        let targets: Vec<PathBuf> = canonical
            .iter()
            .filter(|path| {
                !canonical
                    .iter()
                    .any(|parent| path != &parent && path.starts_with(parent.as_path()))
            })
            .cloned()
            .collect();
        Ok(Self {
            workspace_root: files.root().to_path_buf(),
            generation,
            targets,
        })
    }

    pub fn len(&self) -> usize {
        self.targets.len()
    }

    pub fn paths(&self) -> &[PathBuf] {
        &self.targets
    }

    /// Nothing is ever deleted permanently: when the trash refuses an item the
    /// batch stops there and that item stays where it was.
    pub fn move_to_trash(
        &self,
        current_generation: u64,
        trash: impl Fn(&Path) -> Result<(), String>,
    ) -> io::Result<usize> {
        if self.generation != current_generation {
            return Err(forbidden("The workspace changed; nothing was deleted"));
        }
        let files = ExplorerFiles::new(&self.workspace_root)?;
        for path in &self.targets {
            files.trash_target(path)?;
        }
        for (removed, path) in self.targets.iter().enumerate() {
            trash(path).map_err(|error| {
                io::Error::other(format!(
                    "{removed} of {} item(s) moved to the trash: {error}",
                    self.targets.len()
                ))
            })?;
        }
        Ok(self.targets.len())
    }
}

fn forbidden(message: &str) -> io::Error {
    io::Error::new(ErrorKind::PermissionDenied, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_manager_reveal_rejects_stale_outside_and_protected_targets() {
        let temp = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(temp.path()).unwrap();
        let files = ExplorerFiles::new(&root).unwrap();
        let folder = files.create_folder(&root, "folder").unwrap();
        let selected = files.create_file(&folder, "a file.txt").unwrap();
        assert_eq!(files.reveal_target(&selected).unwrap(), selected);
        assert_eq!(files.reveal_target(&folder).unwrap(), folder);
        assert!(files.reveal_target(&root).is_err());
        assert!(files.reveal_target(&root.join("missing.txt")).is_err());
        assert!(files.reveal_target(&root.join("../outside.txt")).is_err());
        fs::create_dir(root.join(".git")).unwrap();
        assert!(files.reveal_target(&root.join(".git")).is_err());
        assert!(selected.is_file(), "validation must not mutate the file");
    }

    #[test]
    fn preview_file_actions_reject_a_missing_or_replaced_document() {
        let temp = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let files = ExplorerFiles::new(temp.path()).unwrap();
        let document = files.root().join("report.pdf");
        fs::write(&document, "synthetic document").unwrap();
        let outside_file = outside.path().join("elsewhere.pdf");
        fs::write(&outside_file, "synthetic outside document").unwrap();
        assert_eq!(files.preview_file_action_target(&document).unwrap(), document);
        assert!(files.preview_file_action_target(&outside_file).is_err());

        fs::remove_file(&document).unwrap();
        assert!(files.preview_file_action_target(&document).is_err());
        fs::create_dir(&document).unwrap();
        assert!(files.preview_file_action_target(&document).is_err());
        assert!(document.is_dir());
    }

    #[test]
    fn preview_git_actions_use_only_the_clicked_file_in_the_active_worktree() {
        let temp = tempfile::tempdir().unwrap();
        let files = ExplorerFiles::new(temp.path()).unwrap();
        let docs = files.create_folder(files.root(), "docs").unwrap();
        let markdown = files.create_file(&docs, "notes.md").unwrap();
        let pdf = files.create_file(&docs, "report.pdf").unwrap();
        assert!(files.preview_git_action_relative(&markdown).is_err());
        let repo = git2::Repository::init(files.root()).unwrap();
        fs::write(&markdown, "markdown draft").unwrap();
        fs::write(&pdf, "synthetic PDF").unwrap();
        assert_eq!(files.preview_git_action_relative(&markdown).unwrap(), Path::new("docs").join("notes.md"));
        assert_eq!(files.preview_git_action_relative(&pdf).unwrap(), Path::new("docs").join("report.pdf"));

        let nested = files.create_folder(files.root(), "nested").unwrap();
        let _nested_repo = git2::Repository::init(&nested).unwrap();
        let nested_file = files.create_file(&nested, "another.pdf").unwrap();
        assert!(files.preview_git_action_relative(&nested_file).is_err());
        assert!(files.preview_git_action_relative(&docs).is_err());
        assert!(files.preview_git_action_relative(Path::new("../outside.pdf")).is_err());
        fs::remove_file(&pdf).unwrap();
        assert!(files.preview_git_action_relative(&pdf).is_err());
        assert!(repo.head().is_err());
        assert!(repo.index().unwrap().is_empty());
        assert_eq!(fs::read_to_string(markdown).unwrap(), "markdown draft");
    }

    #[test]
    fn delete_moves_only_top_level_items_of_the_same_workspace_to_the_trash() {
        let temp = tempfile::tempdir().unwrap();
        let bin = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(temp.path()).unwrap();
        let files = ExplorerFiles::new(&root).unwrap();
        let parent = files.create_folder(&root, "parent").unwrap();
        let child = files.create_file(&parent, "child.txt").unwrap();
        fs::create_dir(parent.join(".git")).unwrap();
        let other = files.create_file(&root, "other.txt").unwrap();
        let selection = vec![child.clone(), other.clone(), parent.clone()];
        let batch = ExplorerDeleteBatch::capture(&files, &selection, 17).unwrap();
        assert_eq!(batch.len(), 2, "the parent must subsume its child");
        let trash = |path: &Path| {
            fs::rename(path, bin.path().join(path.file_name().unwrap())).map_err(|e| e.to_string())
        };
        assert!(batch.move_to_trash(18, trash).is_err());
        assert!(child.exists() && other.exists());
        assert_eq!(batch.move_to_trash(17, trash).unwrap(), 2);
        assert!(!parent.exists() && !other.exists());
        assert!(bin.path().join("parent/child.txt").exists());
    }

    #[test]
    fn delete_stops_and_keeps_the_item_when_the_trash_refuses() {
        let temp = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(temp.path()).unwrap();
        let files = ExplorerFiles::new(&root).unwrap();
        let file = files.create_file(&root, "keep.txt").unwrap();
        let batch = ExplorerDeleteBatch::capture(&files, &[file.clone()], 1).unwrap();
        assert!(batch.move_to_trash(1, |_| Err("no trash here".into())).is_err());
        assert!(file.exists(), "there is no permanent fallback");
        fs::create_dir(root.join(".git")).unwrap();
        for refused in [root.clone(), root.join(".git"), root.join("missing")] {
            assert!(ExplorerDeleteBatch::capture(&files, &[refused], 1).is_err());
        }
        assert!(ExplorerDeleteBatch::capture(&files, &[], 1).is_err());
    }

    #[test]
    fn os_drop_routes_by_hovered_row_without_using_stale_selection() {
        let temp = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(temp.path()).unwrap();
        let files = ExplorerFiles::new(&root).unwrap();
        let folder_a = files.create_folder(&root, "a").unwrap();
        let folder_b = files.create_folder(&root, "b").unwrap();
        let file_a = files.create_file(&folder_a, "note.txt").unwrap();
        assert_eq!(files.external_drop_folder(None).unwrap(), root);
        assert_eq!(
            files.external_drop_folder(Some(&folder_b)).unwrap(),
            folder_b
        );
        assert_eq!(files.external_drop_folder(Some(&file_a)).unwrap(), folder_a);
        assert!(files
            .external_drop_folder(Some(&root.join("missing.txt")))
            .is_err());
        assert!(files
            .external_drop_folder(Some(&root.join("../outside")))
            .is_err());
        fs::create_dir(root.join(".git")).unwrap();
        assert!(files
            .external_drop_folder(Some(&root.join(".git")))
            .is_err());
    }

    #[test]
    fn colliding_names_get_a_copy_suffix_and_report_every_move() {
        let temp = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(temp.path()).unwrap();
        let (a, b, target) = (root.join("a"), root.join("b"), root.join("target"));
        for folder in [&a, &b, &target] {
            fs::create_dir(folder).unwrap();
        }
        fs::write(a.join("same.txt"), "A").unwrap();
        fs::write(b.join("same.txt"), "B").unwrap();
        let files = ExplorerFiles::new(&root).unwrap();
        let sources = [a.join("same.txt"), b.join("same.txt")];
        let mut batch =
            ExplorerClipboardBatch::capture(&files, &sources, ExplorerClipboardMode::Cut).unwrap();
        batch.paste_into(&files, &target).unwrap();
        assert_eq!(fs::read_to_string(target.join("same.txt")).unwrap(), "A");
        assert_eq!(fs::read_to_string(target.join("same copy.txt")).unwrap(), "B");
        assert_eq!(
            batch.take_moved(),
            vec![
                (a.join("same.txt"), target.join("same.txt")),
                (b.join("same.txt"), target.join("same copy.txt")),
            ]
        );
        // Moving an item into the folder it is already in changes nothing.
        let here = target.join("same.txt");
        let mut stay =
            ExplorerClipboardBatch::capture(&files, &[here.clone()], ExplorerClipboardMode::Cut)
                .unwrap();
        assert_eq!(stay.paste_into(&files, &target).unwrap(), vec![here.clone()]);
        assert!(here.exists() && stay.take_moved().is_empty());
        // Copy and Paste in place duplicates it.
        let mut copy =
            ExplorerClipboardBatch::capture(&files, &[here], ExplorerClipboardMode::Copy).unwrap();
        assert_eq!(
            copy.paste_into(&files, &target).unwrap(),
            vec![target.join("same copy 2.txt")]
        );
    }

    #[test]
    fn batch_copy_then_cut_remains_scoped_and_does_not_duplicate_nested_parent() {
        let temp = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(temp.path()).unwrap();
        let files = ExplorerFiles::new(&root).unwrap();
        fs::create_dir(root.join("from")).unwrap();
        fs::create_dir(root.join("into")).unwrap();
        fs::write(root.join("from/a.txt"), "A").unwrap();
        fs::write(root.join("from/b.txt"), "B").unwrap();
        let mut copy = ExplorerClipboardBatch::capture(
            &files,
            &[root.join("from/a.txt"), root.join("from/b.txt")],
            ExplorerClipboardMode::Copy,
        )
        .unwrap();
        assert_eq!(
            copy.paste_into(&files, &root.join("into")).unwrap().len(),
            2
        );
        assert!(!copy.consumed());
        assert_eq!(fs::read_to_string(root.join("into/a.txt")).unwrap(), "A");
        let mut cut = ExplorerClipboardBatch::capture(
            &files,
            &[root.join("from"), root.join("from/a.txt")],
            ExplorerClipboardMode::Cut,
        )
        .unwrap();
        assert_eq!(cut.len(), 1);
        assert_eq!(cut.paste_into(&files, &root.join("into")).unwrap().len(), 1);
        assert!(cut.consumed());
        assert!(!root.join("from").exists());
        assert_eq!(
            fs::read_to_string(root.join("into/from/a.txt")).unwrap(),
            "A"
        );
        let other = tempfile::tempdir().unwrap();
        let other_files = ExplorerFiles::new(other.path()).unwrap();
        assert!(copy.paste_into(&other_files, other.path()).is_err());
    }

    #[test]
    fn external_drop_imports_bounded_file_and_directory_without_overwrite() {
        let workspace = tempfile::tempdir().unwrap();
        let external = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(workspace.path()).unwrap();
        let files = ExplorerFiles::new(&root).unwrap();
        let source = external.path().join("outside.txt");
        fs::write(&source, "external payload").unwrap();
        let imported = files.import_external(&source, &root).unwrap();
        assert_eq!(fs::read_to_string(&imported).unwrap(), "external payload");
        assert_eq!(
            files.import_external(&source, &root).unwrap(),
            root.join("outside copy.txt"),
            "no overwrite"
        );
        let tree = external.path().join("folder");
        fs::create_dir(&tree).unwrap();
        fs::write(tree.join("nested.txt"), "nested").unwrap();
        let imported_tree = files.import_external(&tree, &root).unwrap();
        assert_eq!(
            fs::read_to_string(imported_tree.join("nested.txt")).unwrap(),
            "nested"
        );
        assert_eq!(
            fs::read_to_string(tree.join("nested.txt")).unwrap(),
            "nested"
        );
    }

    #[test]
    fn external_drop_rejects_git_metadata_and_excessive_content() {
        let workspace = tempfile::tempdir().unwrap();
        let external = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(workspace.path()).unwrap();
        let files = ExplorerFiles::new(&root).unwrap();
        let git_dir = external.path().join(".git");
        fs::create_dir(&git_dir).unwrap();
        assert!(files.import_external(&git_dir, &root).is_err());
        let large = external.path().join("huge.bin");
        let writer = fs::File::create(&large).unwrap();
        writer.set_len(32 * 1024 * 1024 + 1).unwrap();
        assert!(files.import_external(&large, &root).is_err());
        assert!(!root.join("huge.bin").exists());
    }

    #[test]
    fn clipboard_copy_then_cut_paste_works_without_overwriting_other_files() {
        let temp = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(temp.path()).unwrap();
        let files = ExplorerFiles::new(&root).unwrap();
        let one = files.create_folder(&root, "one").unwrap();
        let two = files.create_folder(&root, "two").unwrap();
        let source = files.create_file(&one, "item.txt").unwrap();
        fs::write(&source, "original").unwrap();
        let mut copy =
            ExplorerClipboard::capture(&files, &source, ExplorerClipboardMode::Copy).unwrap();
        assert_eq!(copy.paste_into(&files, &two).unwrap(), two.join("item.txt"));
        assert_eq!(fs::read_to_string(&source).unwrap(), "original");
        fs::write(two.join("item.txt"), "existing").unwrap();
        assert_eq!(copy.paste_into(&files, &two).unwrap(), two.join("item copy.txt"));
        assert_eq!(fs::read_to_string(two.join("item.txt")).unwrap(), "existing");
        let mut cut =
            ExplorerClipboard::capture(&files, &source, ExplorerClipboardMode::Cut).unwrap();
        assert_eq!(cut.paste_into(&files, &two).unwrap(), two.join("item copy 2.txt"));
        assert!(!source.exists());
        assert!(cut.consumed());
    }

    #[test]
    fn clipboard_refuses_cross_workspace_and_git_metadata() {
        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        let first_root = dunce::canonicalize(first.path()).unwrap();
        let second_root = dunce::canonicalize(second.path()).unwrap();
        let files = ExplorerFiles::new(&first_root).unwrap();
        let different = ExplorerFiles::new(&second_root).unwrap();
        let source = files.create_file(&first_root, "safe.txt").unwrap();
        fs::write(&source, "keep").unwrap();
        let mut copy =
            ExplorerClipboard::capture(&files, &source, ExplorerClipboardMode::Copy).unwrap();
        assert_eq!(
            copy.paste_into(&different, &second_root)
                .unwrap_err()
                .kind(),
            ErrorKind::PermissionDenied
        );
        assert_eq!(fs::read_to_string(&source).unwrap(), "keep");
        assert!(
            ExplorerClipboard::capture(&files, &first_root, ExplorerClipboardMode::Copy).is_err()
        );
    }

    #[test]
    fn create_rename_move_delete_without_touching_unrelated_files() {
        let temp = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(temp.path()).unwrap();
        let ops = ExplorerFiles::new(&root).unwrap();
        let dest = ops.create_folder(&root, "destination").unwrap();
        let created = ops.create_file(&root, "note.txt").unwrap();
        fs::write(&created, "important").unwrap();
        assert!(ops.create_file(&root, "note.txt").is_err());
        let renamed = ops.rename(&created, "renamed.txt").unwrap();
        assert_eq!(fs::read_to_string(&renamed).unwrap(), "important");
        let moved = ops.move_into(&renamed, &dest).unwrap();
        assert_eq!(fs::read_to_string(&moved).unwrap(), "important");
        let recased = ops.rename(&moved, "Renamed.txt").unwrap();
        assert_eq!(recased.file_name().unwrap(), "Renamed.txt");
        assert_eq!(fs::read_to_string(&recased).unwrap(), "important");
    }

    #[test]
    fn refuses_git_control_paths_escape_overwrite_and_root_delete() {
        let temp = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(temp.path()).unwrap();
        let ops = ExplorerFiles::new(&root).unwrap();
        for name in [".git", ".worktrees", "..", "../outside", "x/y", "x\\y", ""] {
            assert!(ops.create_file(&root, name).is_err());
        }
        let file = ops.create_file(&root, "item").unwrap();
        assert!(ops.rename(&file, "item").is_err());
        let external = tempfile::tempdir().unwrap();
        assert!(ops.create_file(external.path(), "outside").is_err());
        assert!(ops.move_into(&file, external.path()).is_err());
    }

    #[test]
    fn rejects_folder_cycle_and_duplicate_destination() {
        let temp = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(temp.path()).unwrap();
        let ops = ExplorerFiles::new(&root).unwrap();
        let a = ops.create_folder(&root, "a").unwrap();
        let nested = ops.create_folder(&a, "nested").unwrap();
        assert!(ops.move_into(&a, &nested).is_err());
        ops.create_folder(&root, "existing").unwrap();
        assert!(ops.rename(&a, "existing").is_err());
    }

    #[test]
    fn rejects_trailing_dots_whitespace_protected_and_escape_names() {
        let temp = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(temp.path()).unwrap();
        let ops = ExplorerFiles::new(&root).unwrap();
        for name in [
            ".",
            "..",
            "...",
            "foo.",
            "foo..",
            "name ",
            " name",
            ".git",
            ".Git",
            ".worktrees",
            ".WORKTREES",
        ] {
            assert!(ops.create_file(&root, name).is_err(), "file {name:?}");
            assert!(ops.create_folder(&root, name).is_err(), "folder {name:?}");
        }
        #[cfg(windows)]
        for name in [
            "CON",
            "con.txt",
            "aux.",
            "lpt3.dat",
            "COM1",
            "com9.ini",
            "file?.txt",
            "a|b",
        ] {
            assert!(ops.create_file(&root, name).is_err(), "file {name:?}");
            assert!(ops.create_folder(&root, name).is_err(), "folder {name:?}");
        }
        // Parent paths must not escape through `..` or reach protected dirs.
        assert!(ops
            .create_file(&root.join("a").join("..").join("b"), "x")
            .is_err());
        assert!(ops.create_file(&root.join(".git"), "config").is_err());
        let parent = ops.create_folder(&root, "parent").unwrap();
        assert!(ops.create_file(&parent, ".git").is_err());
        assert!(ops.create_folder(&parent, ".worktrees").is_err());
    }

    #[test]
    fn folder_audit_is_iterative_and_refuses_nested_protected_dirs() {
        let temp = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(temp.path()).unwrap();
        let ops = ExplorerFiles::new(&root).unwrap();
        // A deep chain must not overflow the call stack during the audit.
        let mut dir = root.clone();
        for _ in 0..80 {
            dir = dir.join("d");
            fs::create_dir(&dir).unwrap();
        }
        let leaf = ops.create_file(&dir, "leaf").unwrap();
        assert!(leaf.starts_with(&root));
        ops.native_transfer_target(&root.join("d")).unwrap();
        // A `.git` dir nested arbitrarily deep still blocks the transfer.
        let tree = ops.create_folder(&root, "tree").unwrap();
        let deep = tree.join("a").join("b").join("c");
        fs::create_dir_all(&deep).unwrap();
        fs::create_dir(deep.join(".git")).unwrap();
        assert!(ops.native_transfer_target(&tree).is_err());
        assert!(deep.join(".git").exists());
        // The same protection applies to `.worktrees`.
        fs::remove_dir_all(deep.join(".git")).unwrap();
        fs::create_dir(deep.join(".worktrees")).unwrap();
        assert!(ops.native_transfer_target(&tree).is_err());
        assert!(deep.join(".worktrees").exists());
    }

    #[test]
    fn refuses_symlinked_entries_when_supported() {
        let temp = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(temp.path()).unwrap();
        let ops = ExplorerFiles::new(&root).unwrap();
        let outside = tempfile::tempdir().unwrap();
        let folder = ops.create_folder(&root, "folder").unwrap();
        let inner = folder.join("inner");
        #[cfg(unix)]
        let made = std::os::unix::fs::symlink(outside.path(), &inner).is_ok();
        #[cfg(windows)]
        let made = std::os::windows::fs::symlink_dir(outside.path(), &inner).is_ok();
        #[cfg(not(any(unix, windows)))]
        let made = false;
        if !made {
            return;
        }
        // Paths through the link and destinations that are links are refused.
        assert!(ops.create_file(&inner, "escaped.txt").is_err());
        assert!(ops.move_into(&folder, &inner).is_err());
        assert!(ops.trash_target(&inner).is_err());
        // A transfer audits every child, so the link blocks the tree.
        assert!(ops.native_transfer_target(&folder).is_err());
        assert!(fs::symlink_metadata(&inner).is_ok());
        assert!(folder.is_dir());
    }

    #[test]
    fn copy_and_duplicate_preserve_original_without_overwrite() {
        let temp = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(temp.path()).unwrap();
        let ops = ExplorerFiles::new(&root).unwrap();
        let original = ops.create_file(&root, "note.txt").unwrap();
        fs::write(&original, "original").unwrap();
        let target_dir = ops.create_folder(&root, "target").unwrap();
        let copied = ops.copy_into(&original, &target_dir).unwrap();
        assert_eq!(fs::read_to_string(&copied).unwrap(), "original");
        assert_eq!(
            ops.copy_into(&original, &target_dir).unwrap(),
            target_dir.join("note copy.txt")
        );
        let duplicated = ops.duplicate(&original).unwrap();
        assert_eq!(duplicated.file_name().unwrap(), "note copy.txt");
        let second = ops.duplicate(&original).unwrap();
        assert_eq!(second.file_name().unwrap(), "note copy 2.txt");
        assert_eq!(fs::read_to_string(&original).unwrap(), "original");
        assert_eq!(fs::read_to_string(&second).unwrap(), "original");
    }

    #[test]
    fn duplicate_preserves_dotted_directory_name_and_collision_number() {
        let temp = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(temp.path()).unwrap();
        let ops = ExplorerFiles::new(&root).unwrap();
        let source = ops.create_folder(&root, "project.v2").unwrap();
        fs::write(source.join("note.txt"), "original").unwrap();
        let first = ops.duplicate(&source).unwrap();
        let second = ops.duplicate(&source).unwrap();
        assert_eq!(first.file_name().unwrap(), "project.v2 copy");
        assert_eq!(second.file_name().unwrap(), "project.v2 copy 2");
        assert_eq!(
            fs::read_to_string(second.join("note.txt")).unwrap(),
            "original"
        );
        assert_eq!(
            fs::read_to_string(source.join("note.txt")).unwrap(),
            "original"
        );
    }

    #[test]
    fn copy_child_queue_counts_existing_pending_paths_and_exact_limit() {
        let temp = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(temp.path()).unwrap();
        let source = root.join("source");
        let destination = root.join("destination");
        fs::create_dir(&source).unwrap();
        for name in ["one", "two", "three"] {
            fs::write(source.join(name), name).unwrap();
        }
        let sibling = (root.join("sibling"), root.join("other"));
        let mut pending = vec![sibling.clone()];
        // Three children plus a pending sibling fit exactly.
        queue_copy_children(&source, &destination, &mut pending, 4).unwrap();
        assert_eq!(pending.len(), 4);
        assert_eq!(pending[0], sibling);
        // The existing sibling consumes one of the three remaining slots.
        let mut pending = vec![sibling.clone()];
        assert!(queue_copy_children(&source, &destination, &mut pending, 3).is_err());
        assert_eq!(pending.len(), 3);
        assert_eq!(pending[0], sibling);
        assert!(!destination.exists());
        assert_eq!(fs::read_dir(&source).unwrap().count(), 3);
        let mut pending = Vec::new();
        assert!(queue_copy_children(&source, &destination, &mut pending, 0).is_err());
        assert!(pending.is_empty());
    }

    #[test]
    fn importing_external_ancestor_refuses_before_creating_destination() {
        let temp = tempfile::tempdir().unwrap();
        let source = dunce::canonicalize(temp.path()).unwrap();
        let root = source.join("workspace");
        fs::create_dir(&root).unwrap();
        fs::write(source.join("outside.txt"), "preserve").unwrap();
        let ops = ExplorerFiles::new(&root).unwrap();
        let error = ops.import_external(&source, &root).unwrap_err();
        assert!(error.to_string().contains("into itself"));
        assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
        assert_eq!(
            fs::read_to_string(source.join("outside.txt")).unwrap(),
            "preserve"
        );
        assert!(ops.import_external(&root, &root).is_err());
    }

    #[test]
    fn copy_folder_refuses_descendant_and_protected_git_paths() {
        let temp = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(temp.path()).unwrap();
        let ops = ExplorerFiles::new(&root).unwrap();
        let source = ops.create_folder(&root, "source").unwrap();
        let nested = ops.create_folder(&source, "nested").unwrap();
        fs::write(nested.join("note"), "contents").unwrap();
        let target_dir = ops.create_folder(&root, "target").unwrap();
        assert!(ops.copy_into(&source, &nested).is_err());
        let copy = ops.copy_into(&source, &target_dir).unwrap();
        assert_eq!(
            fs::read_to_string(copy.join("nested").join("note")).unwrap(),
            "contents"
        );
        fs::create_dir(source.join(".git")).unwrap();
        let duplicated = root.join("source (copy)");
        assert!(ops.duplicate(&source).is_err());
        assert!(!duplicated.exists(), "failed copy cleans new destination");
        assert!(source.join(".git").is_dir(), "source remains untouched");
    }

    #[test]
    fn oversized_copy_is_refused_before_writing_target() {
        let temp = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(temp.path()).unwrap();
        let ops = ExplorerFiles::new(&root).unwrap();
        let source = ops.create_file(&root, "big.bin").unwrap();
        let file = OpenOptions::new().write(true).open(&source).unwrap();
        file.set_len(MAX_SINGLE_FILE_BYTES + 1).unwrap();
        let target_dir = ops.create_folder(&root, "dest").unwrap();
        assert!(ops.copy_into(&source, &target_dir).is_err());
        assert!(!target_dir.join("big.bin").exists());
        assert_eq!(
            fs::metadata(&source).unwrap().len(),
            MAX_SINGLE_FILE_BYTES + 1
        );
    }

    #[test]
    fn failed_destination_create_does_not_remove_existing_file_or_folder() {
        let temp = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(temp.path()).unwrap();
        let ops = ExplorerFiles::new(&root).unwrap();
        let source = ops.create_file(&root, "source.txt").unwrap();
        fs::write(&source, "copy me").unwrap();
        let existing = ops.create_file(&root, "existing.txt").unwrap();
        fs::write(&existing, "keep me").unwrap();
        assert!(ops.copy_to_exact(&source, &existing).is_err());
        assert_eq!(fs::read_to_string(&existing).unwrap(), "keep me");
        assert_eq!(fs::read_to_string(&source).unwrap(), "copy me");

        let source_folder = ops.create_folder(&root, "source-folder").unwrap();
        fs::write(source_folder.join("child.txt"), "source").unwrap();
        let destination_folder = ops.create_folder(&root, "existing-folder").unwrap();
        fs::write(destination_folder.join("preserve.txt"), "keep this").unwrap();
        assert!(ops
            .copy_to_exact(&source_folder, &destination_folder)
            .is_err());
        assert_eq!(
            fs::read_to_string(destination_folder.join("preserve.txt")).unwrap(),
            "keep this"
        );
    }
}
