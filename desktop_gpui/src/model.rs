//! Read-only file explorer model. No GPUI types or UI concerns in this module.
use crate::workbench_toast::{status_tone, ToastTone};
use crate::workbench_panes::PaneSlot;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const MAX_ENTRIES: usize = 400;
const MAX_FILE_BYTES: u64 = 256 * 1024;
const MAX_PREVIEW_LINES: usize = 600;
const MAX_TABS: usize = 24;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExplorerEntry {
    pub name: String,
    pub path: PathBuf,
    pub is_directory: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewTab {
    ticket: u64,
    pub path: PathBuf,
    pub title: String,
    pub content: String,
    /// Native document previews never become editable text buffers.
    pub native_document: bool,
    /// A single Explorer click opens a replaceable read-only preview.
    pub transient: bool,
}

/// Opaque selection for a read-only native viewport. A path or strip index
/// cannot authorize a callback after a tab is closed and reopened.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativePreviewRoute {
    workspace_generation: u64,
    pane: PaneSlot,
    ticket: u64,
}

#[derive(Debug)]
pub struct WorkbenchModel {
    root: PathBuf,
    directory: PathBuf,
    branch: String,
    entries: Vec<ExplorerEntry>,
    listing_revision: u64,
    tabs: Vec<PreviewTab>,
    active_tab: Option<usize>,
    preview_revision: u64,
    status: String,
    /// Statuses waiting to be shown as toasts, oldest first.
    notices: Vec<(ToastTone, String)>,
}

pub struct ExplorerListingRequest {
    root: PathBuf,
    directory: PathBuf,
    revision: u64,
}

pub struct ExplorerListingRefresh {
    request: ExplorerListingRequest,
    directory: PathBuf,
    entries: Vec<ExplorerEntry>,
}

impl ExplorerListingRequest {
    pub fn load(self) -> io::Result<ExplorerListingRefresh> {
        // If the currently displayed folder disappears or becomes an
        // out-of-root link, return to the workspace root without touching tabs.
        let directory = match dunce::canonicalize(&self.directory) {
            Ok(path) if path == self.directory && path.starts_with(&self.root) && path.is_dir() => path,
            _ => self.root.clone(),
        };
        let entries = WorkbenchModel::read_entries(&directory)?;
        Ok(ExplorerListingRefresh { request: self, directory, entries })
    }
}

impl WorkbenchModel {
    pub fn new(root: impl AsRef<Path>) -> io::Result<Self> {
        let root = dunce::canonicalize(root)?;
        if !root.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Workspace is not a directory",
            ));
        }
        let branch = alera_core::git::current_branch(&root.to_string_lossy())
            .unwrap_or_else(|_| "No Git repository".to_string());
        let mut model = Self {
            directory: root.clone(),
            root,
            branch,
            entries: Vec::new(),
            listing_revision: 0,
            tabs: Vec::new(),
            active_tab: None,
            preview_revision: 0,
            status: "Ready · open a file or Terminal tab".into(),
            notices: Vec::new(),
        };
        model.refresh()?;
        Ok(model)
    }

    /// A second model used only to read a saved preview off the UI thread.
    /// It does not query Git; the live model already owns the branch name.
    pub fn session_restore_model(root: impl AsRef<Path>) -> io::Result<Self> {
        let root = dunce::canonicalize(root)?;
        if !root.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Workspace is not a directory",
            ));
        }
        Ok(Self {
            directory: root.clone(),
            root,
            branch: String::new(),
            entries: Vec::new(),
            listing_revision: 0,
            tabs: Vec::new(),
            active_tab: None,
            preview_revision: 0,
            status: "Ready · open a file or Terminal tab".into(),
            notices: Vec::new(),
        })
    }

    /// Take a preview that was restored off the UI thread.
    /// An untouched model adopts its directory, listing, tabs and status.
    /// Tabs the user already opened stay in front, and missing restored tabs
    /// are appended. A different workspace is refused.
    pub fn adopt_deferred_preview(&mut self, restored: Self) -> bool {
        if self.root != restored.root {
            return false;
        }
        let untouched = self.tabs.is_empty() && self.directory == self.root;
        if untouched {
            if restored.directory != restored.root || !restored.entries.is_empty() {
                self.directory = restored.directory;
                self.entries = restored.entries;
                self.listing_revision = self.listing_revision.wrapping_add(1);
            }
            for mut tab in restored.tabs {
                tab.ticket = self.next_preview_ticket();
                self.tabs.push(tab);
            }
            self.active_tab = restored.active_tab;
            if !self.tabs.is_empty() || self.directory != self.root {
                self.status = restored.status;
            }
            return true;
        }
        for mut tab in restored.tabs {
            if self.tabs.iter().any(|existing| existing.path == tab.path) {
                continue;
            }
            if self.tabs.len() >= MAX_TABS {
                break;
            }
            tab.ticket = self.next_preview_ticket();
            self.tabs.push(tab);
        }
        true
    }

    pub fn root(&self) -> &Path {
        &self.root
    }
    pub fn directory(&self) -> &Path {
        &self.directory
    }
    pub fn branch(&self) -> &str {
        &self.branch
    }
    pub fn entries(&self) -> &[ExplorerEntry] {
        &self.entries
    }
    pub fn tabs(&self) -> &[PreviewTab] {
        &self.tabs
    }
    pub fn active_tab(&self) -> Option<usize> {
        self.active_tab
    }
    pub fn active_document(&self) -> Option<&PreviewTab> {
        self.active_tab.and_then(|index| self.tabs.get(index))
    }
    pub fn selected_path(&self) -> Option<&Path> {
        self.active_document().map(|tab| tab.path.as_path())
    }
    /// Only offer an external application for a valid workspace file that
    /// exceeds the text preview limit or is not valid supported text.
    pub fn external_open_reason(&self, candidate: &Path) -> Option<String> {
        let path = dunce::canonicalize(candidate).ok()?;
        if !path.starts_with(&self.root) || !path.is_file() {
            return None;
        }
        system_application_reason(&path)
    }

    pub fn content(&self) -> &str {
        self.active_document()
            .map(|tab| tab.content.as_str())
            .unwrap_or("")
    }
    pub fn status(&self) -> &str {
        &self.status
    }
    /// Record an English status. Its toast tone, or silence, follows from the text.
    pub fn set_status(&mut self, status: impl Into<String>) {
        let status = status.into();
        if let Some(tone) = status_tone(&status) {
            self.notices.push((tone, status.clone()));
        }
        self.status = status;
    }
    /// Already translated statuses state their tone, since the text cannot be inspected.
    pub fn set_success_status(&mut self, status: impl Into<String>) {
        self.set_toned_status(ToastTone::Success, status.into());
    }
    pub fn set_info_status(&mut self, status: impl Into<String>) {
        self.set_toned_status(ToastTone::Info, status.into());
    }
    pub fn set_error_status(&mut self, status: impl Into<String>) {
        self.set_toned_status(ToastTone::Error, status.into());
    }
    /// Record a status nobody asked for, such as a background refresh, without a toast.
    pub fn set_quiet_status(&mut self, status: impl Into<String>) {
        self.status = status.into();
    }
    fn set_toned_status(&mut self, tone: ToastTone, status: String) {
        self.notices.push((tone, status.clone()));
        self.status = status;
    }
    pub fn take_notices(&mut self) -> Vec<(ToastTone, String)> {
        std::mem::take(&mut self.notices)
    }
    pub fn can_go_up(&self) -> bool {
        self.directory.as_path() != self.root()
    }

    pub fn refresh(&mut self) -> io::Result<()> {
        self.listing_revision = self.listing_revision.wrapping_add(1);
        self.entries = Self::read_entries(&self.directory)?;
        Ok(())
    }

    pub fn prepare_listing_refresh(&self) -> ExplorerListingRequest {
        ExplorerListingRequest {
            root: self.root.clone(),
            directory: self.directory.clone(),
            revision: self.listing_revision,
        }
    }

    pub fn apply_listing_refresh(&mut self, fresh: ExplorerListingRefresh) -> bool {
        if self.root != fresh.request.root || self.directory != fresh.request.directory
            || self.listing_revision != fresh.request.revision {
            return false;
        }
        self.directory = fresh.directory;
        self.entries = fresh.entries;
        self.listing_revision = self.listing_revision.wrapping_add(1);
        true
    }

    fn read_entries(directory: &Path) -> io::Result<Vec<ExplorerEntry>> {
        let mut entries = Vec::new();
        for item in fs::read_dir(directory)? {
            let item = item?;
            let name = item.file_name().to_string_lossy().to_string();
            if matches!(
                name.as_str(),
                ".git" | ".worktrees" | "target" | "node_modules" | "build" | "dist"
            ) {
                continue;
            }
            let file_type = item.file_type()?;
            if file_type.is_symlink() {
                continue;
            }
            entries.push(ExplorerEntry {
                name,
                path: item.path(),
                is_directory: file_type.is_dir(),
            });
            if entries.len() >= MAX_ENTRIES {
                break;
            }
        }
        entries.sort_by(|a, b| {
            b.is_directory
                .cmp(&a.is_directory)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        Ok(entries)
    }

    pub fn refresh_directory(&mut self) {
        let status = match self.refresh() {
            Ok(()) => "Explorer refreshed".into(),
            Err(error) => format!("Cannot refresh Explorer: {error}"),
        };
        self.set_status(status);
    }

    pub fn open_entry(&mut self, index: usize) {
        let Some(entry) = self.entries.get(index).cloned() else {
            return;
        };
        self.open_path(&entry.path);
    }

    /// Open a replaceable read-only preview for an Explorer single click.
    /// Pinned previews stay intact, and failed reads do not discard the last
    /// good transient tab. This enforces the same workspace boundary as open.
    pub fn preview_path(&mut self, candidate: impl AsRef<Path>) -> bool {
        let path = match dunce::canonicalize(candidate) {
            Ok(path) if path.starts_with(&self.root) && path.is_file() => path,
            Ok(_) => {
                self.set_status("Preview must be a workspace file");
                return false;
            }
            Err(error) => {
                self.set_status(format!("Cannot preview: {error}"));
                return false;
            }
        };
        if let Some(index) = self.tabs.iter().position(|tab| tab.path == path) {
            self.activate_tab(index);
            return true;
        }
        let title = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Untitled".into());
        let content = match read_preview(&path) {
            Ok(content) => content,
            Err(error) => {
                self.set_status(format!("Cannot preview {title}: {error}"));
                return false;
            }
        };
        let tab = PreviewTab {
            ticket: self.next_preview_ticket(),
            path,
            title: title.clone(),
            content,
            native_document: false,
            transient: true,
        };
        if let Some(index) = self.tabs.iter().position(|tab| tab.transient) {
            self.tabs[index] = tab;
            self.active_tab = Some(index);
        } else if self.tabs.len() < MAX_TABS {
            self.tabs.push(tab);
            self.active_tab = Some(self.tabs.len() - 1);
        } else {
            self.set_status(format!("Preview limit reached ({MAX_TABS}). Close a tab first"));
            return false;
        }
        self.set_status(format!("Previewing {title} (read-only; double-click to edit)"));
        true
    }

    fn next_preview_ticket(&mut self) -> u64 {
        self.preview_revision = self.preview_revision.wrapping_add(1);
        self.preview_revision
    }

    pub fn preview_tab_ticket(&self, index: usize) -> Option<u64> {
        self.tabs.get(index).map(|tab| tab.ticket)
    }

    pub fn preview_tab_for_ticket(&self, ticket: u64) -> Option<&PreviewTab> {
        self.tabs.iter().find(|tab| tab.ticket == ticket)
    }

    pub fn transient_preview_ticket(&self, index: usize) -> Option<u64> {
        self.tabs
            .get(index)
            .filter(|tab| tab.transient)
            .map(|tab| tab.ticket)
    }

    /// Keep the menu's original preview without re-reading disk, changing
    /// focus, pinning its position, or creating an editable document.
    pub fn keep_preview_open(&mut self, ticket: u64) -> bool {
        let Some(tab) = self
            .tabs
            .iter_mut()
            .find(|tab| tab.ticket == ticket && tab.transient)
        else {
            return false;
        };
        tab.transient = false;
        true
    }

    /// Open only files and directories contained by the current workspace.
    /// The same validation is used for clicks and persisted session restores.
    pub fn open_path(&mut self, candidate: impl AsRef<Path>) -> bool {
        // All children are revalidated at click-time, not merely at scan time.
        let path = match dunce::canonicalize(candidate) {
            Ok(path) if path.starts_with(&self.root) => path,
            Ok(_) => {
                self.set_status("Blocked path outside workspace");
                return false;
            }
            Err(error) => {
                self.set_status(format!("Unable to open: {error}"));
                return false;
            }
        };
        if path.is_dir() {
            self.directory = path;
            match self.refresh() {
                Ok(()) => self.set_status("Folder opened"),
                Err(error) => self.set_status(format!("Cannot browse folder: {error}")),
            }
            true
        } else if path.is_file() {
            let title = path
                .file_name()
                .map(|name| name.to_string_lossy().to_string())
                .unwrap_or_else(|| "Untitled".into());
            let target = path.clone();
            self.open_file(path, title);
            self.tabs.iter().any(|tab| tab.path == target && !tab.native_document)
        } else {
            self.set_status("Only regular files and folders can be opened");
            false
        }
    }

    fn open_file(&mut self, path: PathBuf, title: String) {
        if let Some(index) = self.tabs.iter().position(|tab| tab.path == path) {
            if self.tabs[index].native_document { return; }
            self.tabs[index].transient = false;
            self.activate_tab(index);
            return;
        }
        if self.tabs.len() >= MAX_TABS {
            self.set_status(format!("Preview limit reached ({MAX_TABS}). Close a tab first"));
            return;
        }
        match read_preview(&path) {
            Ok(content) => {
                let ticket = self.next_preview_ticket();
                self.tabs.push(PreviewTab {
                    ticket,
                    path,
                    title: title.clone(),
                    content,
                    native_document: false,
                    transient: false,
                });
                self.active_tab = Some(self.tabs.len() - 1);
                self.set_status(format!("Opened {title} (read-only)"));
            }
            Err(error) => self.set_status(format!("Cannot preview {title}: {error}")),
        }
    }

    /// The platform must confirm preview support before adding this tab.
    /// Never expose an editable text buffer for an unsupported binary.
    /// A path outside the project is only passed for a file the user dropped.
    pub fn open_native_document(&mut self, candidate: &Path) -> bool {
        let Ok(path) = dunce::canonicalize(candidate) else { return false; };
        if !path.is_file() || system_application_reason(&path).is_none() { return false; }
        if let Some(index) = self.tabs.iter().position(|tab| tab.path == path) {
            if !self.tabs[index].native_document { return false; }
            self.activate_tab(index);
            return true;
        }
        if self.tabs.len() >= MAX_TABS { return false; }
        let title = path.file_name().map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Untitled".into());
        let ticket = self.next_preview_ticket();
        self.tabs.push(PreviewTab {
            ticket,
            path,
            title: title.clone(),
            content: String::new(),
            native_document: true,
            transient: false,
        });
        self.active_tab = Some(self.tabs.len() - 1);
        self.set_status(format!("Previewing {title} (read-only)"));
        true
    }

    pub fn active_native_document(&self) -> Option<&Path> {
        self.active_document().filter(|tab| tab.native_document).map(|tab| tab.path.as_path())
    }


    /// Capture the exact selected native tab for this viewport. The legacy
    /// owner implements only Primary; never redirect Secondary to Primary.
    pub fn native_preview_route(
        &self,
        workspace_generation: u64,
        pane: PaneSlot,
    ) -> Option<NativePreviewRoute> {
        if pane != PaneSlot::Primary {
            return None;
        }
        let tab = self.active_document().filter(|tab| tab.native_document)?;
        Some(NativePreviewRoute {
            workspace_generation,
            pane,
            ticket: tab.ticket,
        })
    }

    pub fn native_preview_for_route(
        &self,
        workspace_generation: u64,
        route: NativePreviewRoute,
    ) -> Option<&PreviewTab> {
        if self.native_preview_route(workspace_generation, route.pane) != Some(route) {
            return None;
        }
        self.active_document()
    }

    pub fn close_native_preview_route(
        &mut self,
        workspace_generation: u64,
        route: NativePreviewRoute,
    ) -> bool {
        if self.native_preview_for_route(workspace_generation, route).is_none() {
            return false;
        }
        if let Some(index) = self.active_tab {
            self.close_tab(index);
            return true;
        }
        false
    }

    pub fn activate_tab(&mut self, index: usize) {
        if let Some(tab) = self.tabs.get(index) {
            self.active_tab = Some(index);
            self.set_status(format!("Viewing {} (read-only)", tab.title));
        }
    }

    pub fn close_tab(&mut self, index: usize) {
        if index >= self.tabs.len() {
            return;
        }
        let closed = self.tabs.remove(index);
        self.active_tab = match self.active_tab {
            None => None,
            Some(_) if self.tabs.is_empty() => None,
            Some(active) if active == index => Some(index.min(self.tabs.len() - 1)),
            Some(active) if active > index => Some(active - 1),
            Some(active) => Some(active),
        };
        self.set_status(format!("Closed {}", closed.title));
    }

    /// Drop the preview tab for `path` once the editable workbench owns the
    /// file. Preview tabs are read-only snapshots, so releasing one never
    /// discards editor state; keeping it would render a second same-path
    /// chip beside the canonical editor tab. Comparison canonicalizes the
    /// candidate so aliased spellings of the same file still match.
    pub fn release_path(&mut self, candidate: &Path) -> bool {
        let path = dunce::canonicalize(candidate).unwrap_or_else(|_| candidate.to_path_buf());
        let active_path = self.active_document().map(|tab| tab.path.clone());
        let prior_active = self.active_tab;
        let before = self.tabs.len();
        self.tabs.retain(|tab| tab.path != path);
        if self.tabs.len() == before {
            return false;
        }
        self.active_tab = active_path
            .and_then(|active| self.tabs.iter().position(|tab| tab.path == active))
            .or_else(|| {
                prior_active.and_then(|index| {
                    (!self.tabs.is_empty()).then(|| index.min(self.tabs.len() - 1))
                })
            });
        true
    }

    /// Drop previews of a renamed, moved or deleted path (and descendants),
    /// retaining unrelated open previews. A real editor must first be checked
    /// for dirty changes by the UI before any filesystem mutation.
    pub fn forget_path_and_children(&mut self, path: &Path) {
        let active_path = self.active_document().map(|tab| tab.path.clone());
        let prior_active_index = self.active_tab;
        self.tabs.retain(|tab| !tab.path.starts_with(path));
        self.active_tab = active_path
            .and_then(|active| self.tabs.iter().position(|tab| tab.path == active))
            .or_else(|| {
                prior_active_index.and_then(|index| {
                    (!self.tabs.is_empty()).then(|| index.min(self.tabs.len() - 1))
                })
            });
        if self.directory.starts_with(path) {
            self.directory = self.root.clone();
        }
        self.refresh_directory();
    }

    pub fn reload_active(&mut self) {
        let Some(index) = self.active_tab else {
            self.set_status("No preview to reload");
            return;
        };
        if self.tabs[index].native_document {
            self.set_status("Native document preview is reloaded by its viewer");
            return;
        }
        let path = self.tabs[index].path.clone();
        // Revalidate containment after file moves or replacements.
        match dunce::canonicalize(&path) {
            Ok(canonical) if canonical.starts_with(&self.root) && canonical == path => {
                match read_preview(&canonical) {
                    Ok(content) => {
                        self.tabs[index].content = content;
                        self.set_status(format!("Reloaded {}", self.tabs[index].title));
                    }
                    Err(error) => self.set_status(format!("Cannot reload preview: {error}")),
                }
            }
            Ok(_) => self.set_status("Preview no longer belongs to this workspace"),
            Err(error) => self.set_status(format!("Cannot reload preview: {error}")),
        }
    }

    /// Read-only text previews to compare with their files after a change.
    pub fn text_previews(&self) -> Vec<(u64, PathBuf)> {
        self.tabs
            .iter()
            .filter(|tab| !tab.native_document)
            .map(|tab| (tab.ticket, tab.path.clone()))
            .collect()
    }

    /// Show newer file text in the same preview. Returns whether it changed.
    pub fn update_preview_text(&mut self, ticket: u64, path: &Path, content: String) -> bool {
        match self.tabs.iter_mut().find(|tab| {
            tab.ticket == ticket && tab.path == path && !tab.native_document && tab.content != content
        }) {
            Some(tab) => {
                tab.content = content;
                true
            }
            None => false,
        }
    }

    pub fn go_up(&mut self) {
        if !self.can_go_up() {
            return;
        }
        let Some(parent) = self.directory.parent() else {
            return;
        };
        // Never allow directory traversal outside the selected workspace root.
        if !parent.starts_with(&self.root) {
            return;
        }
        self.directory = parent.to_path_buf();
        if let Err(error) = self.refresh() {
            self.set_status(format!("Cannot browse folder: {error}"));
        }
    }
}

/// Office, packaged documents, media and archives have no native text editor.
pub fn external_document_format(path: &Path) -> bool {
    let extension = path.extension().and_then(|value| value.to_str())
        .unwrap_or_default().to_ascii_lowercase();
    matches!(extension.as_str(),
        "doc" | "docx" | "docm" | "xls" | "xlsx" | "xlsm" | "ppt" | "pptx" | "pptm"
        | "pdf" | "odt" | "ods" | "odp" | "rtf" | "epub"
        | "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico" | "tif" | "tiff"
        | "mp3" | "mp4" | "wav" | "mov" | "avi" | "mkv"
        | "zip" | "7z" | "rar" | "gz" | "tar" | "exe" | "dll")
}

/// Why no text tab can show this file, for example a binary or too large one.
pub fn system_application_reason(path: &Path) -> Option<String> {
    let error = read_preview(path).err()?;
    (error.kind() == io::ErrorKind::InvalidData).then(|| error.to_string())
}

pub fn read_preview(path: &Path) -> io::Result<String> {
    if external_document_format(path) {
        return Err(io::Error::new(io::ErrorKind::InvalidData,
            "This file format requires a system application"));
    }
    let metadata = fs::metadata(path)?;
    if !metadata.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Not a regular file",
        ));
    }
    if metadata.len() > MAX_FILE_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "File too large for preview (256 KiB limit)",
        ));
    }
    let content = crate::text_encoding::TextEncoding::decode(&fs::read(path)?, None)?.text;
    let mut preview = content
        .lines()
        .take(MAX_PREVIEW_LINES)
        .collect::<Vec<_>>()
        .join("\n");
    if content.lines().count() > MAX_PREVIEW_LINES {
        preview.push_str("\n… preview limited to 600 lines");
    }
    Ok(preview)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn unsupported_documents_offer_external_open_without_preview_tab() {
        let temp = tempfile::tempdir().unwrap();
        let mut model = WorkbenchModel::new(temp.path()).unwrap();
        for name in ["report.DOCX", "sheet.xlsx", "slide.pptx", "paper.pdf"] {
            let file = model.root().join(name);
            fs::write(&file, "even a text payload cannot make this an editable Office document").unwrap();
            assert!(!model.open_path(&file));
            assert!(!model.preview_path(&file));
            assert!(model.external_open_reason(&file).is_some());
        }
        let binary = model.root().join("unknown.bin");
        fs::write(&binary, [0, 255, 0]).unwrap();
        assert!(model.external_open_reason(&binary).is_some());
        let text = model.root().join("source.rs");
        fs::write(&text, "fn main() {}").unwrap();
        assert!(model.external_open_reason(&text).is_none());
        assert!(model.external_open_reason(&model.root().join("absent.docx")).is_none());
        assert!(model.tabs().is_empty());
    }

    #[test]
    fn native_document_tab_stays_read_only_and_deduplicates() {
        let temp = tempfile::tempdir().unwrap();
        let mut model = WorkbenchModel::new(temp.path()).unwrap();
        let office = model.root().join("report.docx");
        let text = model.root().join("source.rs");
        let missing = model.root().join("missing.xlsx");
        fs::write(&office, "synthetic unsupported document").unwrap();
        fs::write(&text, "fn main() {}").unwrap();
        assert!(model.open_path(&text));
        assert!(!model.open_native_document(&text));
        assert!(!model.open_native_document(&missing));
        assert!(model.open_native_document(&office));
        assert_eq!(model.active_native_document(), Some(office.as_path()));
        assert_eq!(model.tabs().len(), 2);
        assert!(!model.open_path(&office), "must never reach the text editor");
        assert!(model.open_native_document(&office));
        assert_eq!(model.tabs().len(), 2, "same-path preview is reused");
        model.close_tab(1);
        assert_eq!(model.selected_path(), Some(text.as_path()));
        assert!(model.active_native_document().is_none());
    }

    #[test]
    fn native_preview_route_rejects_other_panes_and_stale_reopened_tabs() {
        let temp = tempfile::tempdir().unwrap();
        let mut model = WorkbenchModel::new(temp.path()).unwrap();
        let original = model.root().join("report.pdf");
        let other = model.root().join("draft.docx");
        let text = model.root().join("notes.md");
        for path in [&original, &other, &text] {
            fs::write(path, "synthetic contents").unwrap();
        }
        assert!(model.preview_path(&text));
        assert!(model.native_preview_route(9, PaneSlot::Primary).is_none());
        assert!(model.open_native_document(&original));
        let route = model.native_preview_route(9, PaneSlot::Primary).unwrap();
        assert_eq!(model.native_preview_for_route(9, route).unwrap().path, original);
        assert!(model.native_preview_route(9, PaneSlot::Secondary).is_none());
        assert!(!model.close_native_preview_route(10, route));

        assert!(model.open_native_document(&other));
        assert!(!model.close_native_preview_route(9, route));
        assert_eq!(model.selected_path(), Some(other.as_path()));
        assert!(model.open_native_document(&original));
        assert!(model.close_native_preview_route(9, route));
        assert!(model.open_native_document(&original));
        let reopened = model.native_preview_route(9, PaneSlot::Primary).unwrap();
        assert_ne!(route, reopened);
        assert!(!model.close_native_preview_route(9, route));
        assert_eq!(model.selected_path(), Some(original.as_path()));
        assert!(model.close_native_preview_route(9, reopened));
        assert_eq!(model.tabs().len(), 2);
        assert_eq!(model.tabs()[0].path, text);
        assert_eq!(model.tabs()[1].path, other);
    }

    #[test]
    fn preview_tab_action_tickets_follow_exact_tabs_not_focus_or_index() {
        let temp = tempfile::tempdir().unwrap();
        let mut model = WorkbenchModel::new(temp.path()).unwrap();
        let markdown = model.root().join("notes.md");
        let pdf = model.root().join("paper.pdf");
        let replacement = model.root().join("replacement.txt");
        for path in [&markdown, &pdf, &replacement] {
            fs::write(path, "synthetic contents").unwrap();
        }

        assert!(model.preview_path(&markdown));
        let markdown_ticket = model.preview_tab_ticket(0).unwrap();
        assert!(model.open_native_document(&pdf));
        let old_pdf_ticket = model.preview_tab_ticket(1).unwrap();
        assert_eq!(model.preview_tab_for_ticket(markdown_ticket).unwrap().path, markdown);
        assert_eq!(model.selected_path(), Some(pdf.as_path()));

        assert!(model.preview_path(&replacement));
        assert!(model.preview_tab_for_ticket(markdown_ticket).is_none());
        model.close_tab(0);
        assert_eq!(model.preview_tab_ticket(0), Some(old_pdf_ticket));
        assert_eq!(model.preview_tab_for_ticket(old_pdf_ticket).unwrap().path, pdf);

        model.close_tab(0);
        assert!(model.open_native_document(&pdf));
        assert_ne!(model.preview_tab_ticket(0), Some(old_pdf_ticket));
        assert!(model.preview_tab_for_ticket(old_pdf_ticket).is_none());
    }

    #[test]
    fn deferred_preview_assigns_fresh_action_tickets() {
        let temp = tempfile::tempdir().unwrap();
        let mut live = WorkbenchModel::new(temp.path()).unwrap();
        let existing = live.root().join("live.md");
        let saved = live.root().join("saved.md");
        for path in [&existing, &saved] {
            fs::write(path, "synthetic contents").unwrap();
        }
        let make_restore = || {
            let mut restoring = WorkbenchModel::session_restore_model(temp.path()).unwrap();
            assert!(restoring.open_path(&saved));
            restoring
        };

        assert!(live.preview_path(&existing));
        let live_ticket = live.preview_tab_ticket(0).unwrap();
        assert!(live.adopt_deferred_preview(make_restore()));
        let restored_ticket = live.preview_tab_ticket(1).unwrap();
        assert_ne!(live_ticket, restored_ticket);
        assert_eq!(live.preview_tab_for_ticket(live_ticket).unwrap().path, existing);

        live.close_tab(1);
        live.close_tab(0);
        assert!(live.adopt_deferred_preview(make_restore()));
        assert!(live.preview_tab_for_ticket(live_ticket).is_none());
        assert!(live.preview_tab_for_ticket(restored_ticket).is_none());
        assert_eq!(live.tabs()[0].path, saved);
    }

    #[test]
    fn single_click_reuses_one_transient_preview_while_explicit_open_pins_it() {
        let temp = tempfile::tempdir().unwrap();
        for file in ["one.txt", "two.txt", "three.txt", "four.txt"] {
            fs::write(temp.path().join(file), file).unwrap();
        }
        let mut model = WorkbenchModel::new(temp.path()).unwrap();
        let one = model.root().join("one.txt");
        let two = model.root().join("two.txt");
        let three = model.root().join("three.txt");
        let four = model.root().join("four.txt");
        assert!(model.preview_path(&one));
        assert_eq!(model.tabs().len(), 1);
        assert!(model.active_document().unwrap().transient);
        assert!(model.preview_path(&two));
        assert_eq!(model.tabs().len(), 1, "only one replaceable preview");
        assert_eq!(model.selected_path(), Some(two.as_path()));
        assert!(model.open_path(&two));
        assert!(!model.active_document().unwrap().transient);
        assert!(model.preview_path(&three));
        assert_eq!(model.tabs().len(), 2);
        assert!(model.preview_path(&four));
        assert_eq!(model.tabs().len(), 2);
        assert_eq!(model.tabs()[0].path, two);
        assert_eq!(model.tabs()[1].path, four);
        assert!(!model.tabs()[0].transient);
        assert!(model.tabs()[1].transient);
        assert!(!model.preview_path(temp.path().join("../outside.txt")));
        assert_eq!(model.selected_path(), Some(four.as_path()));
        let large = model.root().join("large.txt");
        fs::write(&large, vec![b'x'; MAX_FILE_BYTES as usize + 1]).unwrap();
        assert!(!model.preview_path(&large));
        assert_eq!(model.selected_path(), Some(four.as_path()));
    }

    #[test]
    fn release_path_drops_only_the_editor_owned_preview_and_repairs_selection() {
        let temp = tempfile::tempdir().unwrap();
        for file in ["a.txt", "b.txt", "c.txt"] {
            fs::write(temp.path().join(file), file).unwrap();
        }
        let mut model = WorkbenchModel::new(temp.path()).unwrap();
        let root = model.root().to_path_buf();
        let a = root.join("a.txt");
        let b = root.join("b.txt");
        let c = root.join("c.txt");
        assert!(model.open_path(&a));
        assert!(model.open_path(&b));
        assert!(model.preview_path(&c));
        assert_eq!(model.tabs().len(), 3);
        model.activate_tab(1);
        // Releasing a non-active preview keeps the current selection.
        assert!(model.release_path(&a));
        assert_eq!(model.tabs().len(), 2);
        assert_eq!(model.selected_path(), Some(b.as_path()));
        assert!(
            model.tabs()[1].transient,
            "surviving preview stays untouched"
        );
        // An aliased spelling of the same canonical file still releases it.
        assert!(model.release_path(&root.join(".").join("b.txt")));
        assert_eq!(model.tabs().len(), 1);
        assert_eq!(model.selected_path(), Some(c.as_path()));
        assert!(model.release_path(&c));
        assert!(model.tabs().is_empty());
        assert_eq!(model.active_tab(), None);
        assert!(!model.release_path(&root.join("missing.txt")));
    }

    #[test]
    fn forgetting_previous_or_active_file_keeps_correct_preview_selected() {
        let temporary = tempfile::tempdir().unwrap();
        for (name, content) in [("a.txt", "A"), ("b.txt", "B"), ("c.txt", "C")] {
            fs::write(temporary.path().join(name), content).unwrap();
        }
        let mut model = WorkbenchModel::new(temporary.path()).unwrap();
        let root = model.root().to_path_buf();
        for name in ["a.txt", "b.txt", "c.txt"] {
            assert!(model.open_path(root.join(name)));
        }
        assert_eq!(model.content(), "C");
        model.forget_path_and_children(&root.join("a.txt"));
        assert_eq!(model.active_tab(), Some(1));
        assert_eq!(model.content(), "C");
        model.forget_path_and_children(&root.join("c.txt"));
        assert_eq!(model.active_tab(), Some(0));
        assert_eq!(model.content(), "B");
        model.forget_path_and_children(&root.join("b.txt"));
        assert_eq!(model.active_tab(), None);
        assert!(model.tabs().is_empty());
    }

    #[test]
    fn forgetting_directory_closes_only_descendant_previews() {
        let temporary = tempfile::tempdir().unwrap();
        fs::create_dir(temporary.path().join("sub")).unwrap();
        fs::write(temporary.path().join("outside.txt"), "outside").unwrap();
        fs::write(temporary.path().join("sub").join("inside.txt"), "inside").unwrap();
        let mut model = WorkbenchModel::new(temporary.path()).unwrap();
        let root = model.root().to_path_buf();
        assert!(model.open_path(root.join("outside.txt")));
        assert!(model.open_path(root.join("sub").join("inside.txt")));
        model.forget_path_and_children(&root.join("sub"));
        assert_eq!(model.tabs().len(), 1);
        assert_eq!(model.content(), "outside");
        assert_eq!(model.directory(), root.as_path());
    }

    #[test]
    fn sorts_directories_before_files_and_skips_generated() {
        let temp = tempfile::tempdir().unwrap();
        fs::create_dir(temp.path().join("src")).unwrap();
        fs::create_dir(temp.path().join("target")).unwrap();
        fs::write(temp.path().join("main.rs"), "fn main() {}").unwrap();
        let model = WorkbenchModel::new(temp.path()).unwrap();
        assert_eq!(model.entries().len(), 2);
        assert!(model.entries()[0].is_directory);
        assert_eq!(model.entries()[1].name, "main.rs");
    }

    #[test]
    fn can_navigate_and_preview_without_leaving_root() {
        let temp = tempfile::tempdir().unwrap();
        fs::create_dir(temp.path().join("src")).unwrap();
        let mut source = fs::File::create(temp.path().join("src").join("main.rs")).unwrap();
        writeln!(source, "fn main() {{}}").unwrap();
        let mut model = WorkbenchModel::new(temp.path()).unwrap();
        assert!(!model.can_go_up());
        model.open_entry(0);
        assert!(model.can_go_up());
        model.open_entry(0);
        assert!(model.content().contains("fn main()"));
        model.go_up();
        model.go_up();
        assert_eq!(model.directory(), model.root());
    }

    #[test]
    fn refuses_oversized_previews() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("large.txt");
        fs::write(&file, vec![b'x'; MAX_FILE_BYTES as usize + 1]).unwrap();
        let err = read_preview(&file).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn tab_activation_closing_and_reopen_have_stable_indices() {
        let temp = tempfile::tempdir().unwrap();
        fs::write(temp.path().join("a.txt"), "A").unwrap();
        fs::write(temp.path().join("b.txt"), "B").unwrap();
        fs::write(temp.path().join("c.txt"), "C").unwrap();
        let mut model = WorkbenchModel::new(temp.path()).unwrap();
        model.open_entry(0);
        model.open_entry(1);
        model.open_entry(2);
        assert_eq!(model.tabs().len(), 3);
        assert_eq!(model.active_tab(), Some(2));
        model.open_entry(1);
        assert_eq!(model.tabs().len(), 3, "already-open file reuses its tab");
        assert_eq!(model.active_tab(), Some(1));
        model.close_tab(0);
        assert_eq!(model.active_tab(), Some(0));
        assert_eq!(model.content(), "B");
        model.close_tab(0);
        assert_eq!(model.active_tab(), Some(0));
        assert_eq!(model.content(), "C");
        model.close_tab(0);
        assert_eq!(model.active_tab(), None);
        assert_eq!(model.content(), "");
    }

    #[test]
    fn reload_updates_preview_without_discarding_last_good_content_on_failure() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("note.txt");
        fs::write(&file, "before").unwrap();
        let mut model = WorkbenchModel::new(temp.path()).unwrap();
        model.open_entry(0);
        fs::write(&file, "after").unwrap();
        model.reload_active();
        assert_eq!(model.content(), "after");
        fs::write(&file, vec![b'x'; MAX_FILE_BYTES as usize + 1]).unwrap();
        model.reload_active();
        assert_eq!(model.content(), "after", "keep last good preview");
        assert!(model.status().contains("Cannot reload"));
    }

    #[test]
    fn caps_open_tabs_and_rejects_out_of_range_controls() {
        let temp = tempfile::tempdir().unwrap();
        for index in 0..MAX_TABS + 1 {
            fs::write(temp.path().join(format!("{index:02}.txt")), "preview").unwrap();
        }
        let mut model = WorkbenchModel::new(temp.path()).unwrap();
        for index in 0..MAX_TABS + 1 {
            model.open_entry(index);
        }
        assert_eq!(model.tabs().len(), MAX_TABS);
        assert!(model.status().contains("Preview limit reached"));
        model.close_tab(MAX_TABS);
        model.activate_tab(MAX_TABS);
        assert_eq!(model.tabs().len(), MAX_TABS);
    }

    #[test]
    fn deferred_preview_fills_an_untouched_model_and_keeps_user_tabs() {
        let temp = tempfile::tempdir().unwrap();
        fs::create_dir(temp.path().join("src")).unwrap();
        fs::write(temp.path().join("src").join("a.txt"), "alpha").unwrap();
        fs::write(temp.path().join("b.txt"), "beta").unwrap();

        let mut restored = WorkbenchModel::session_restore_model(temp.path()).unwrap();
        assert!(restored.branch().is_empty());
        assert!(restored.open_path(temp.path().join("src")));
        assert!(restored.open_path(temp.path().join("src").join("a.txt")));
        let mut live = WorkbenchModel::new(temp.path()).unwrap();
        let branch = live.branch().to_owned();
        assert!(live.adopt_deferred_preview(restored));
        assert_eq!(live.branch(), branch);
        assert!(live.directory().ends_with("src"));
        assert_eq!(live.content(), "alpha");

        let mut user = WorkbenchModel::new(temp.path()).unwrap();
        assert!(user.open_path(user.root().join("b.txt")));
        let mut again = WorkbenchModel::session_restore_model(temp.path()).unwrap();
        assert!(again.open_path(temp.path().join("src").join("a.txt")));
        assert!(user.adopt_deferred_preview(again));
        assert_eq!(user.tabs().len(), 2);
        assert_eq!(user.content(), "beta");
        assert_eq!(user.directory(), user.root());

        let other = tempfile::tempdir().unwrap();
        let foreign = WorkbenchModel::session_restore_model(other.path()).unwrap();
        assert!(!user.adopt_deferred_preview(foreign));
        assert_eq!(user.tabs().len(), 2);
    }
}
