//! Lazy, read-only workspace tree for the native GPUI Explorer.
//! The UI owns selection; this model owns expansion and safe visible rows.
use crate::explorer_visibility::{DirectoryContents, ExplorerVisibility, ExplorerVisibilityOptions};
#[cfg(test)]
use alera_core::workspace_files::desktop_listing::sort_desktop_directory_entries;
#[cfg(test)]
use alera_core::workspace_files::desktop_listing::sort_desktop_directory_prefix;
use alera_core::workspace_files::desktop_listing::DesktopDirectoryPrefix;
use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

/// Tests build trees around this limit, so theirs stays small.
pub const MAX_TREE_ROWS: usize = if cfg!(test) { 4_000 } else { 50_000 };
const MAX_TREE_DEPTH: usize = 128;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeRow {
    pub relative_path: PathBuf,
    pub name: String,
    pub depth: usize,
    pub is_directory: bool,
    pub expanded: bool,
    /// Shown, never followed: a link to a folder is a leaf as well.
    pub is_symlink: bool,
    /// False only for a folder known to be empty, which gets no chevron.
    pub has_children: bool,
}

#[derive(Debug)]
pub struct WorkspaceTree {
    root: PathBuf,
    visibility: ExplorerVisibility,
    expanded: BTreeSet<PathBuf>,
    expansion_store: Option<crate::session::PreviewSessionStore>,
    rows: Vec<TreeRow>,
    truncated: bool,
    revision: u64,
    /// Known `has_children` answers while a folder is opened or closed, so a
    /// click does not read every visible folder again.
    known_children: HashMap<PathBuf, bool>,
}

/// Detached request for visible-row reconciliation. No session store or
/// Git repository handle is carried to the background worker.
pub struct WorkspaceTreeRefresh {
    root: PathBuf,
    options: ExplorerVisibilityOptions,
    expanded: BTreeSet<PathBuf>,
    revision: u64,
}

/// Memory-only rows and expansion for an inactive Explorer workspace.
/// No repository handle, watcher, file contents or editor state is retained.
pub struct WorkspaceTreeWarmSnapshot {
    root: PathBuf,
    options: ExplorerVisibilityOptions,
    expanded: BTreeSet<PathBuf>,
    rows: Vec<TreeRow>,
    truncated: bool,
}

impl WorkspaceTreeWarmSnapshot {
    pub fn root(&self) -> &Path { &self.root }
    pub fn options(&self) -> ExplorerVisibilityOptions { self.options }
    pub fn records(&self) -> usize { self.rows.len() + self.expanded.len() }

    pub fn estimated_bytes(&self) -> usize {
        self.root.capacity()
            + self.rows.capacity() * std::mem::size_of::<TreeRow>()
            + self.rows.iter().map(|row| row.relative_path.capacity() + row.name.capacity()).sum::<usize>()
            + self.expanded.iter().map(|path| path.capacity() + 96).sum::<usize>()
    }

    /// The caller verified the workspace identity. Recreate visibility
    /// rules without enumerating any directory.
    pub fn restore(self, store: Option<&crate::session::PreviewSessionStore>) -> WorkspaceTree {
        WorkspaceTree {
            visibility: ExplorerVisibility::new(&self.root, self.options),
            root: self.root,
            expanded: self.expanded,
            expansion_store: store.cloned(),
            rows: self.rows,
            truncated: self.truncated,
            revision: 0,
            known_children: HashMap::new(),
        }
    }
}

impl WorkspaceTreeRefresh {
    pub fn load(self) -> io::Result<WorkspaceTree> {
        let mut tree = WorkspaceTree {
            visibility: ExplorerVisibility::new(&self.root, self.options),
            root: self.root,
            expanded: self.expanded,
            expansion_store: None,
            rows: Vec::new(),
            truncated: false,
            revision: self.revision,
            known_children: HashMap::new(),
        };
        tree.expanded = tree.expanded.iter()
            .filter(|path| tree.checked_relative(path).is_ok_and(|meta| meta.is_dir()))
            .cloned().collect();
        tree.refresh_rows()?;
        Ok(tree)
    }
}

impl WorkspaceTree {
    pub fn new(root: &Path) -> io::Result<Self> {
        Self::new_with_options(root, ExplorerVisibilityOptions::default())
    }

    pub fn new_with_options(root: &Path, options: ExplorerVisibilityOptions) -> io::Result<Self> {
        let root = dunce::canonicalize(root)?;
        if !root.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Not a workspace",
            ));
        }
        let mut tree = Self {
            visibility: ExplorerVisibility::new(&root, options),
            root,
            expanded: BTreeSet::new(),
            expansion_store: None,
            rows: Vec::new(),
            truncated: false,
            revision: 0,
            known_children: HashMap::new(),
        };
        tree.refresh()?;
        Ok(tree)
    }

    pub fn new_with_persisted_expansion(root: &Path, options: ExplorerVisibilityOptions, store: Option<&crate::session::PreviewSessionStore>) -> io::Result<Self> {
        let mut tree = Self::new_with_options(root, options)?;
        if let Some(store) = store {
            match store.load_explorer_expansion(&tree.root) {
                Ok(paths) => {
                    tree.expansion_store = Some(store.clone());
                    // Check every component again after restart: directories
                    // may have disappeared or been replaced by symlinks.
                    tree.expanded = paths.into_iter().filter(|path| {
                        path.components().count() < MAX_TREE_DEPTH
                            && tree.checked_relative(path).is_ok_and(|meta| meta.is_dir())
                    }).collect();
                    if let Err(error) = tree.refresh() {
                        eprintln!("Alera GPUI: unable to restore Explorer expansion: {error}");
                        tree.expanded.clear();
                        tree.refresh()?;
                    }
                }
                Err(error) => eprintln!("Alera GPUI: unable to read Explorer expansion: {error}"),
            }
        }
        Ok(tree)
    }

    fn refresh_and_save_expansion(&mut self) -> io::Result<()> {
        self.known_children = self.rows.iter().filter(|row| row.is_directory && !row.expanded)
            .map(|row| (row.relative_path.clone(), row.has_children)).collect();
        let refreshed = self.refresh();
        self.known_children.clear();
        refreshed?;
        if let Some(store) = self.expansion_store.as_ref() {
            store.save_explorer_expansion(&self.root, self.expanded.iter().cloned().collect())
                .map_err(|error| io::Error::new(error.kind(), format!("Explorer expansion not saved: {error}")))?;
        }
        Ok(())
    }

    pub fn set_visibility_options(&mut self, options: ExplorerVisibilityOptions) -> io::Result<()> {
        if self.visibility.options() == options {
            return Ok(());
        }
        let previous = std::mem::replace(
            &mut self.visibility,
            ExplorerVisibility::new(&self.root, options),
        );
        if let Err(error) = self.refresh() {
            self.visibility = previous;
            return Err(error);
        }
        Ok(())
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn rows(&self) -> &[TreeRow] {
        &self.rows
    }

    pub fn truncated(&self) -> bool {
        self.truncated
    }

    pub fn prepare_refresh(&self) -> WorkspaceTreeRefresh {
        WorkspaceTreeRefresh {
            root: self.root.clone(),
            options: self.visibility.options(),
            expanded: self.expanded.clone(),
            revision: self.revision,
        }
    }

    pub fn into_warm_snapshot(self) -> WorkspaceTreeWarmSnapshot {
        WorkspaceTreeWarmSnapshot {
            root: self.root,
            options: self.visibility.options(),
            expanded: self.expanded,
            rows: self.rows,
            truncated: self.truncated,
        }
    }

    /// Reject a snapshot if expansion/visibility or a synchronous refresh
    /// changed while it was being read. Keep the active persistence owner.
    pub fn apply_refresh(&mut self, fresh: Self) -> bool {
        if self.root != fresh.root || self.revision != fresh.revision
            || self.visibility.options() != fresh.visibility.options()
        {
            return false;
        }
        self.rows = fresh.rows;
        self.truncated = fresh.truncated;
        self.expanded = fresh.expanded;
        self.visibility = fresh.visibility;
        self.revision = self.revision.wrapping_add(1);
        true
    }

    /// Mirrors Flutter Classic Explorer's Collapse All without replacing the
    /// workspace, clearing the selected file, or mutating the filesystem.
    pub fn collapse_all(&mut self) -> io::Result<()> {
        self.expanded.clear();
        self.refresh_and_save_expansion()
    }

    /// Unlike toggle, a context-menu Collapse operation may never expand a
    /// folder that was already closed.
    pub fn collapse(&mut self, relative: &Path) -> io::Result<bool> {
        if !self.checked_relative(relative)?.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Not a directory",
            ));
        }
        if !self.expanded.remove(relative) {
            return Ok(false);
        }
        self.refresh_and_save_expansion()?;
        Ok(true)
    }

    /// Filtered folder hits can be nested beneath collapsed ancestors.
    /// Reveal the folder in its original tree, then expand it once.
    pub fn reveal_directory(&mut self, relative: &Path) -> io::Result<()> {
        if !self.checked_relative(relative)?.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Not a directory",
            ));
        }
        let mut ancestor = Some(relative);
        while let Some(directory) = ancestor {
            if directory.as_os_str().is_empty() {
                break;
            }
            self.expanded.insert(directory.to_path_buf());
            ancestor = directory.parent();
        }
        self.refresh_and_save_expansion()
    }

    /// Never expand a symlink, a path outside the workspace, or a file.
    pub fn toggle(&mut self, relative: &Path) -> io::Result<()> {
        if !self.checked_relative(relative)?.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Not a directory",
            ));
        }
        if !self.expanded.insert(relative.to_path_buf()) {
            self.expanded.remove(relative);
        }
        self.refresh_and_save_expansion()
    }

    /// Reveal a file by expanding only its ancestors, without opening it.
    /// False means the entry is excluded or beyond the bounded visible rows.
    pub fn reveal(&mut self, relative: &Path) -> io::Result<bool> {
        if !self.checked_relative(relative)?.is_file() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "Not a file"));
        }
        let mut ancestor = relative.parent();
        while let Some(directory) = ancestor {
            if directory.as_os_str().is_empty() {
                break;
            }
            self.expanded.insert(directory.to_path_buf());
            ancestor = directory.parent();
        }
        self.refresh_and_save_expansion()?;
        Ok(self.rows.iter().any(|row| row.relative_path == relative))
    }

    /// Keep a renamed or moved folder open. The caller refreshes afterwards.
    pub fn relocate_expansion(&mut self, old: &Path, new: &Path) {
        let (Ok(old), Ok(new)) = (old.strip_prefix(&self.root), new.strip_prefix(&self.root)) else {
            return;
        };
        self.expanded = std::mem::take(&mut self.expanded)
            .into_iter()
            .map(|path| match path.strip_prefix(old) {
                Ok(inside) if inside.as_os_str().is_empty() => new.to_path_buf(),
                Ok(inside) => new.join(inside),
                Err(_) => path,
            })
            .collect();
    }

    /// Preserve the last complete viewport if an I/O error interrupts refresh.
    pub fn refresh(&mut self) -> io::Result<()> {
        self.revision = self.revision.wrapping_add(1);
        self.refresh_rows()
    }

    fn refresh_rows(&mut self) -> io::Result<()> {
        let mut rows = Vec::new();
        let mut truncated = false;
        self.load_children(Path::new(""), 0, &mut rows, &mut truncated)?;
        self.rows = rows;
        self.truncated = truncated;
        Ok(())
    }

    fn checked_relative(&self, relative: &Path) -> io::Result<fs::Metadata> {
        if relative.as_os_str().is_empty() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "Empty path"));
        }
        let mut candidate = self.root.clone();
        for component in relative.components() {
            let Component::Normal(part) = component else {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "Invalid path",
                ));
            };
            candidate.push(part);
            if fs::symlink_metadata(&candidate)?.file_type().is_symlink() {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "Symlink refused",
                ));
            }
        }
        if !dunce::canonicalize(&candidate)?.starts_with(&self.root) {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "Outside workspace",
            ));
        }
        fs::metadata(candidate)
    }

    /// None when the folder only holds ignored files and is not listed.
    fn has_children(&self, relative: &Path) -> Option<bool> {
        if let Some(known) = self.known_children.get(relative) { return Some(*known); }
        match self.visibility.directory_contents(&self.root.join(relative)) {
            DirectoryContents::IgnoredOnly => None,
            contents => Some(contents == DirectoryContents::Listable),
        }
    }

    fn load_children(
        &self,
        relative: &Path,
        depth: usize,
        rows: &mut Vec<TreeRow>,
        truncated: &mut bool,
    ) -> io::Result<()> {
        if depth >= MAX_TREE_DEPTH {
            *truncated = true;
            return Ok(());
        }
        let remaining = MAX_TREE_ROWS.saturating_sub(rows.len());
        let mut entries = DesktopDirectoryPrefix::new(remaining);
        let directory = match fs::read_dir(self.root.join(relative)) {
            Ok(directory) => directory,
            Err(error) if error.kind() == io::ErrorKind::PermissionDenied => return Ok(()),
            Err(error) => return Err(error),
        };
        self.visibility
            .visit_visible_directory_entries(directory, |entry, is_directory| {
                // Defer relative path construction until the sorted row is
                // actually visible. Preserve the OS filename on the unlikely
                // non-Unicode fallback, while reusing the common UTF-8 name.
                entries.push(
                    || {
                        let (name, original) = match entry.file_name().into_string() {
                            Ok(name) => (name, None),
                            Err(original) => {
                                (original.to_string_lossy().into_owned(), Some(original))
                            }
                        };
                        let is_symlink = !is_directory && entry.file_type().is_ok_and(|kind| kind.is_symlink());
                        (name, is_directory, original, is_symlink)
                    },
                    |entry| (entry.0.as_str(), entry.1),
                );
            })?;
        // Every direct child consumes at least one visible row. Descendants
        // of expanded children can only reduce this remaining budget, so
        // no row beyond this stable sorted prefix can ever be displayed.
        let (entries, omitted) = entries.finish(|entry| (entry.0.as_str(), entry.1));
        *truncated |= omitted;
        for (name, is_directory, original, is_symlink) in entries {
            if rows.len() >= MAX_TREE_ROWS {
                *truncated = true;
                break;
            }
            let path = relative.join(
                original
                    .as_deref()
                    .unwrap_or_else(|| std::ffi::OsStr::new(&name)),
            );
            let expanded = is_directory && self.expanded.contains(&path);
            let recurse = expanded.then(|| path.clone());
            let Some(has_children) = (if is_directory { self.has_children(&path) } else { Some(false) }) else { continue; };
            rows.push(TreeRow {
                relative_path: path,
                name,
                depth,
                is_directory,
                expanded,
                is_symlink,
                has_children,
            });
            if let Some(path) = recurse {
                self.load_children(&path, depth + 1, rows, truncated)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn background_refresh_updates_visible_rows_and_prunes_deleted_expansion() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir(root.join("src")).unwrap();
        fs::write(root.join("src/old.rs"), "old").unwrap();
        let mut tree = WorkspaceTree::new(root).unwrap();
        tree.toggle(Path::new("src")).unwrap();
        fs::remove_dir_all(root.join("src")).unwrap();
        fs::write(root.join("new.rs"), "new").unwrap();
        let fresh = tree.prepare_refresh().load().unwrap();
        assert!(tree.rows().iter().any(|row| row.relative_path == Path::new("src/old.rs")));
        assert!(tree.apply_refresh(fresh));
        assert_eq!(tree.rows().len(), 1);
        assert_eq!(tree.rows()[0].relative_path, Path::new("new.rs"));
        assert!(tree.expanded.is_empty());
    }

    #[test]
    fn background_refresh_cannot_overwrite_newer_expansion_or_other_workspace() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("src")).unwrap();
        fs::write(dir.path().join("src/main.rs"), "text").unwrap();
        let mut tree = WorkspaceTree::new(dir.path()).unwrap();
        let request = tree.prepare_refresh();
        tree.toggle(Path::new("src")).unwrap();
        assert!(!tree.apply_refresh(request.load().unwrap()));
        assert!(tree.rows().iter().any(|row| row.relative_path == Path::new("src/main.rs")));
        let other = tempfile::tempdir().unwrap();
        let mut other_tree = WorkspaceTree::new(other.path()).unwrap();
        assert!(!other_tree.apply_refresh(tree.prepare_refresh().load().unwrap()));
    }

    impl WorkspaceTree {
        fn load_children_before_deferred_paths(
            &self,
            relative: &Path,
            depth: usize,
            rows: &mut Vec<TreeRow>,
            truncated: &mut bool,
        ) -> io::Result<()> {
            if depth >= MAX_TREE_DEPTH {
                *truncated = true;
                return Ok(());
            }
            let mut entries = Vec::new();
            let directory = match fs::read_dir(self.root.join(relative)) {
                Ok(directory) => directory,
                Err(error) if error.kind() == io::ErrorKind::PermissionDenied => return Ok(()),
                Err(error) => return Err(error),
            };
            for entry in directory {
                let entry = entry?;
                let name = entry.file_name().to_string_lossy().into_owned();
                let kind = entry.file_type()?;
                if kind.is_symlink() || (!kind.is_dir() && !kind.is_file()) {
                    continue;
                }
                if !self.visibility.includes_entry(&entry, kind.is_dir()) {
                    continue;
                }
                entries.push((name, kind.is_dir(), relative.join(entry.file_name())));
            }
            sort_desktop_directory_entries(&mut entries, |entry| (entry.0.as_str(), entry.1));
            for (name, is_directory, path) in entries {
                if rows.len() >= MAX_TREE_ROWS {
                    *truncated = true;
                    break;
                }
                let expanded = is_directory && self.expanded.contains(&path);
                rows.push(TreeRow {
                    relative_path: path.clone(),
                    name,
                    depth,
                    is_directory,
                    expanded,
                    is_symlink: false,
                    has_children: is_directory && self.has_children(&path).unwrap_or_default(),
                });
                if expanded {
                    self.load_children_before_deferred_paths(&path, depth + 1, rows, truncated)?;
                }
            }
            Ok(())
        }
    }

    impl WorkspaceTree {
        fn load_children_before_prefix_selection(
            &self,
            relative: &Path,
            depth: usize,
            rows: &mut Vec<TreeRow>,
            truncated: &mut bool,
        ) -> io::Result<()> {
            if depth >= MAX_TREE_DEPTH {
                *truncated = true;
                return Ok(());
            }
            let mut entries = Vec::new();
            let directory = match fs::read_dir(self.root.join(relative)) {
                Ok(directory) => directory,
                Err(error) if error.kind() == io::ErrorKind::PermissionDenied => return Ok(()),
                Err(error) => return Err(error),
            };
            for entry in directory {
                let entry = entry?;
                let kind = entry.file_type()?;
                if kind.is_symlink() || (!kind.is_dir() && !kind.is_file()) {
                    continue;
                }
                if !self.visibility.includes_entry(&entry, kind.is_dir()) {
                    continue;
                }
                // Defer relative path construction until the sorted row is
                // actually visible. Preserve the OS filename on the unlikely
                // non-Unicode fallback, while reusing the common UTF-8 name.
                let (name, original) = match entry.file_name().into_string() {
                    Ok(name) => (name, None),
                    Err(original) => (original.to_string_lossy().into_owned(), Some(original)),
                };
                entries.push((name, kind.is_dir(), original));
            }
            sort_desktop_directory_entries(&mut entries, |entry| (entry.0.as_str(), entry.1));
            for (name, is_directory, original) in entries {
                if rows.len() >= MAX_TREE_ROWS {
                    *truncated = true;
                    break;
                }
                let path = relative.join(
                    original
                        .as_deref()
                        .unwrap_or_else(|| std::ffi::OsStr::new(&name)),
                );
                let expanded = is_directory && self.expanded.contains(&path);
                let recurse = expanded.then(|| path.clone());
                let has_children = is_directory && self.has_children(&path).unwrap_or_default();
                rows.push(TreeRow {
                    relative_path: path,
                    name,
                    depth,
                    is_directory,
                    expanded,
                    is_symlink: false,
                    has_children,
                });
                if let Some(path) = recurse {
                    self.load_children_before_prefix_selection(&path, depth + 1, rows, truncated)?;
                }
            }
            Ok(())
        }
    }

    impl WorkspaceTree {
        fn load_children_before_bounded_collection(
            &self,
            relative: &Path,
            depth: usize,
            rows: &mut Vec<TreeRow>,
            truncated: &mut bool,
        ) -> io::Result<()> {
            if depth >= MAX_TREE_DEPTH {
                *truncated = true;
                return Ok(());
            }
            let mut entries = Vec::new();
            let directory = match fs::read_dir(self.root.join(relative)) {
                Ok(directory) => directory,
                Err(error) if error.kind() == io::ErrorKind::PermissionDenied => return Ok(()),
                Err(error) => return Err(error),
            };
            for entry in directory {
                let entry = entry?;
                let kind = entry.file_type()?;
                if kind.is_symlink() || (!kind.is_dir() && !kind.is_file()) {
                    continue;
                }
                if !self.visibility.includes_entry(&entry, kind.is_dir()) {
                    continue;
                }
                // Defer relative path construction until the sorted row is
                // actually visible. Preserve the OS filename on the unlikely
                // non-Unicode fallback, while reusing the common UTF-8 name.
                let (name, original) = match entry.file_name().into_string() {
                    Ok(name) => (name, None),
                    Err(original) => (original.to_string_lossy().into_owned(), Some(original)),
                };
                entries.push((name, kind.is_dir(), original));
            }
            // Every direct child consumes at least one visible row. Descendants
            // of expanded children can only reduce this remaining budget, so
            // no row beyond this stable sorted prefix can ever be displayed.
            let remaining = MAX_TREE_ROWS.saturating_sub(rows.len());
            if sort_desktop_directory_prefix(&mut entries, remaining, |entry| {
                (entry.0.as_str(), entry.1)
            }) {
                *truncated = true;
            }
            for (name, is_directory, original) in entries {
                if rows.len() >= MAX_TREE_ROWS {
                    *truncated = true;
                    break;
                }
                let path = relative.join(
                    original
                        .as_deref()
                        .unwrap_or_else(|| std::ffi::OsStr::new(&name)),
                );
                let expanded = is_directory && self.expanded.contains(&path);
                let recurse = expanded.then(|| path.clone());
                let has_children = is_directory && self.has_children(&path).unwrap_or_default();
                rows.push(TreeRow {
                    relative_path: path,
                    name,
                    depth,
                    is_directory,
                    expanded,
                    is_symlink: false,
                    has_children,
                });
                if let Some(path) = recurse {
                    self.load_children_before_bounded_collection(
                        &path,
                        depth + 1,
                        rows,
                        truncated,
                    )?;
                }
            }
            Ok(())
        }
    }

    impl WorkspaceTree {
        fn load_children_before_parallel_visibility(
            &self,
            relative: &Path,
            depth: usize,
            rows: &mut Vec<TreeRow>,
            truncated: &mut bool,
        ) -> io::Result<()> {
            if depth >= MAX_TREE_DEPTH {
                *truncated = true;
                return Ok(());
            }
            let remaining = MAX_TREE_ROWS.saturating_sub(rows.len());
            let mut entries = DesktopDirectoryPrefix::new(remaining);
            let directory = match fs::read_dir(self.root.join(relative)) {
                Ok(directory) => directory,
                Err(error) if error.kind() == io::ErrorKind::PermissionDenied => return Ok(()),
                Err(error) => return Err(error),
            };
            for entry in directory {
                let entry = entry?;
                let kind = entry.file_type()?;
                if kind.is_symlink() || (!kind.is_dir() && !kind.is_file()) {
                    continue;
                }
                if !self.visibility.includes_entry(&entry, kind.is_dir()) {
                    continue;
                }
                // Defer relative path construction until the sorted row is
                // actually visible. Preserve the OS filename on the unlikely
                // non-Unicode fallback, while reusing the common UTF-8 name.
                entries.push(
                    || {
                        let (name, original) = match entry.file_name().into_string() {
                            Ok(name) => (name, None),
                            Err(original) => {
                                (original.to_string_lossy().into_owned(), Some(original))
                            }
                        };
                        (name, kind.is_dir(), original)
                    },
                    |entry| (entry.0.as_str(), entry.1),
                );
            }
            // Every direct child consumes at least one visible row. Descendants
            // of expanded children can only reduce this remaining budget, so
            // no row beyond this stable sorted prefix can ever be displayed.
            let (entries, omitted) = entries.finish(|entry| (entry.0.as_str(), entry.1));
            *truncated |= omitted;
            for (name, is_directory, original) in entries {
                if rows.len() >= MAX_TREE_ROWS {
                    *truncated = true;
                    break;
                }
                let path = relative.join(
                    original
                        .as_deref()
                        .unwrap_or_else(|| std::ffi::OsStr::new(&name)),
                );
                let expanded = is_directory && self.expanded.contains(&path);
                let recurse = expanded.then(|| path.clone());
                let has_children = is_directory && self.has_children(&path).unwrap_or_default();
                rows.push(TreeRow {
                    relative_path: path,
                    name,
                    depth,
                    is_directory,
                    expanded,
                    is_symlink: false,
                    has_children,
                });
                if let Some(path) = recurse {
                    self.load_children_before_parallel_visibility(
                        &path,
                        depth + 1,
                        rows,
                        truncated,
                    )?;
                }
            }
            Ok(())
        }
    }

    fn wide_tree_fixture(count: usize) -> tempfile::TempDir {
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join(".gitignore"), "*.tmp\n").unwrap();
        git2::Repository::init(root.path()).unwrap();
        let directory = root.path().join("src/deep/visible");
        fs::create_dir_all(&directory).unwrap();
        fs::create_dir_all(directory.join("a-subdirectory")).unwrap();
        fs::write(directory.join("a-subdirectory/\u{4e2d}\u{6587}.rs"), "code").unwrap();
        fs::create_dir_all(directory.join("node_modules")).unwrap();
        fs::write(directory.join("node_modules/ignored.txt"), "ignored").unwrap();
        for index in 0..count {
            let name = match index % 5 {
                0 => format!("cache-{index:05}.tmp"),
                1 => format!("File-{index:05}.TXT"),
                2 => format!("unicode-\u{4e2d}\u{6587}-{index:05}.rs"),
                _ => format!("file-{index:05}.txt"),
            };
            fs::write(directory.join(name), "fixture").unwrap();
        }
        fs::write(root.path().join("z-last.txt"), "root").unwrap();
        root
    }

    fn listing_with_policy(tree: &WorkspaceTree, optimized: bool) -> (Vec<TreeRow>, bool) {
        let mut rows = Vec::new();
        let mut truncated = false;
        if optimized {
            tree.load_children(Path::new(""), 0, &mut rows, &mut truncated)
                .unwrap();
        } else {
            tree.load_children_before_deferred_paths(Path::new(""), 0, &mut rows, &mut truncated)
                .unwrap();
        }
        (rows, truncated)
    }

    #[test]
    fn deferred_paths_match_wide_tree_limit_order_and_expansion() {
        let root = wide_tree_fixture(MAX_TREE_ROWS + 257);
        let mut tree = WorkspaceTree::new_with_options(
            root.path(),
            ExplorerVisibilityOptions {
                show_ignored: true,
                show_hidden: true,
            },
        )
        .unwrap();
        tree.reveal_directory(Path::new("src/deep/visible/a-subdirectory"))
            .unwrap();
        for show_ignored in [true, false] {
            for show_hidden in [true, false] {
                tree.set_visibility_options(ExplorerVisibilityOptions {
                    show_ignored,
                    show_hidden,
                })
                .unwrap();
                let expected = listing_with_policy(&tree, false);
                let actual = listing_with_policy(&tree, true);
                assert_eq!(actual, expected);
                assert_eq!(tree.rows(), actual.0);
                assert_eq!(tree.truncated(), actual.1);
                assert!(actual.0.iter().any(|row| row.name == "\u{4e2d}\u{6587}.rs"));
                assert_eq!(actual.1, show_ignored);
                if actual.1 {
                    assert_eq!(actual.0.len(), MAX_TREE_ROWS);
                }
            }
        }
        tree.collapse_all().unwrap();
        assert_eq!(
            listing_with_policy(&tree, true),
            listing_with_policy(&tree, false)
        );
    }

    fn listing_with_prefix_policy(tree: &WorkspaceTree, optimized: bool) -> (Vec<TreeRow>, bool) {
        let mut rows = Vec::new();
        let mut truncated = false;
        if optimized {
            tree.load_children(Path::new(""), 0, &mut rows, &mut truncated)
                .unwrap();
        } else {
            tree.load_children_before_prefix_selection(Path::new(""), 0, &mut rows, &mut truncated)
                .unwrap();
        }
        (rows, truncated)
    }

    #[test]
    fn prefix_selection_matches_recursive_tree_at_row_budget_boundaries() {
        let root = wide_tree_fixture(MAX_TREE_ROWS * 2 + 157);
        let mut tree = WorkspaceTree::new_with_options(
            root.path(),
            ExplorerVisibilityOptions {
                show_ignored: true,
                show_hidden: true,
            },
        )
        .unwrap();
        tree.reveal_directory(Path::new("src/deep/visible/a-subdirectory"))
            .unwrap();
        for show_ignored in [true, false] {
            tree.set_visibility_options(ExplorerVisibilityOptions {
                show_ignored,
                show_hidden: true,
            })
            .unwrap();
            let expected = listing_with_prefix_policy(&tree, false);
            assert_eq!(listing_with_prefix_policy(&tree, true), expected);
            assert_eq!(tree.rows(), expected.0);
            assert!(tree.truncated());
            assert_eq!(tree.rows().len(), MAX_TREE_ROWS);
            assert!(tree.rows().iter().any(|row| row.name == "中文.rs"));
            for used in [0, MAX_TREE_ROWS - 1, MAX_TREE_ROWS] {
                let dummy = TreeRow {
                    name: "placeholder".to_owned(),
                    relative_path: PathBuf::from("placeholder"),
                    depth: 0,
                    is_directory: false,
                    expanded: false,
                    is_symlink: false,
                    has_children: false,
                };
                let mut expected_rows = vec![dummy.clone(); used];
                let mut actual_rows = expected_rows.clone();
                let mut expected_truncated = false;
                let mut actual_truncated = false;
                let path = Path::new("src/deep/visible");
                tree.load_children_before_prefix_selection(
                    path,
                    0,
                    &mut expected_rows,
                    &mut expected_truncated,
                )
                .unwrap();
                tree.load_children(path, 0, &mut actual_rows, &mut actual_truncated)
                    .unwrap();
                assert_eq!(actual_rows, expected_rows, "used={used}");
                assert_eq!(actual_truncated, expected_truncated, "used={used}");
            }
        }
    }

    fn listing_with_collection_policy(
        tree: &WorkspaceTree,
        optimized: bool,
    ) -> (Vec<TreeRow>, bool) {
        let mut rows = Vec::new();
        let mut truncated = false;
        if optimized {
            tree.load_children(Path::new(""), 0, &mut rows, &mut truncated)
                .unwrap();
        } else {
            tree.load_children_before_bounded_collection(
                Path::new(""),
                0,
                &mut rows,
                &mut truncated,
            )
            .unwrap();
        }
        (rows, truncated)
    }

    fn listing_with_parallel_policy(tree: &WorkspaceTree, optimized: bool) -> (Vec<TreeRow>, bool) {
        let mut rows = Vec::new();
        let mut truncated = false;
        if optimized {
            tree.load_children(Path::new(""), 0, &mut rows, &mut truncated)
                .unwrap();
        } else {
            tree.load_children_before_parallel_visibility(
                Path::new(""),
                0,
                &mut rows,
                &mut truncated,
            )
            .unwrap();
        }
        (rows, truncated)
    }

    #[test]
    #[ignore = "GPUI parallel visibility filesystem benchmark"]
    fn benchmark_parallel_workspace_tree_visibility() {
        use std::time::{Duration, Instant};
        for count in [1500, 6000] {
            let root = wide_tree_fixture(count);
            let mut tree = WorkspaceTree::new_with_options(
                root.path(),
                ExplorerVisibilityOptions {
                    show_ignored: true,
                    show_hidden: true,
                },
            )
            .unwrap();
            tree.reveal_directory(Path::new("src/deep/visible/a-subdirectory"))
                .unwrap();
            for (show_ignored, show_hidden) in [(false, false), (false, true), (true, true)] {
                tree.set_visibility_options(ExplorerVisibilityOptions {
                    show_ignored,
                    show_hidden,
                })
                .unwrap();
                let expected = listing_with_parallel_policy(&tree, false);
                assert_eq!(listing_with_parallel_policy(&tree, true), expected);
                let mut before = Vec::new();
                let mut after = Vec::new();
                for round in 0..7 {
                    for optimized in if round % 2 == 0 {
                        [false, true]
                    } else {
                        [true, false]
                    } {
                        let start = Instant::now();
                        let actual = listing_with_parallel_policy(&tree, optimized);
                        let elapsed = start.elapsed();
                        assert_eq!(actual, expected);
                        if optimized {
                            after.push(elapsed);
                        } else {
                            before.push(elapsed);
                        }
                    }
                }
                fn median_ms(values: &mut [Duration]) -> f64 {
                    values.sort();
                    values[values.len() / 2].as_secs_f64() * 1000.0
                }
                let before = median_ms(&mut before);
                let after = median_ms(&mut after);
                println!("GPUI parallel visibility entries={count} show_ignored={show_ignored} show_hidden={show_hidden} rows={} before_ms={before:.3} after_ms={after:.3} speedup={:.2}x", expected.0.len(), before / after);
            }
        }
    }
    #[test]
    #[ignore = "GPUI wide directory bounded collection filesystem benchmark"]
    fn benchmark_bounded_workspace_tree_collection() {
        use std::time::{Duration, Instant};
        for count in [12000, 40000] {
            let root = wide_tree_fixture(count);
            let mut tree = WorkspaceTree::new_with_options(
                root.path(),
                ExplorerVisibilityOptions {
                    show_ignored: true,
                    show_hidden: true,
                },
            )
            .unwrap();
            tree.reveal_directory(Path::new("src/deep/visible/a-subdirectory"))
                .unwrap();
            let expected = listing_with_collection_policy(&tree, false);
            assert_eq!(listing_with_collection_policy(&tree, true), expected);
            let mut before = Vec::new();
            let mut after = Vec::new();
            for round in 0..9 {
                for optimized in if round % 2 == 0 {
                    [false, true]
                } else {
                    [true, false]
                } {
                    let start = Instant::now();
                    let actual = listing_with_collection_policy(&tree, optimized);
                    let elapsed = start.elapsed();
                    assert_eq!(actual, expected);
                    if optimized {
                        after.push(elapsed);
                    } else {
                        before.push(elapsed);
                    }
                }
            }
            fn median_ms(values: &mut [Duration]) -> f64 {
                values.sort();
                values[values.len() / 2].as_secs_f64() * 1000.0
            }
            let before = median_ms(&mut before);
            let after = median_ms(&mut after);
            println!("GPUI bounded collection entries={count} rows={} truncated={} before_ms={before:.3} after_ms={after:.3} speedup={:.2}x", expected.0.len(), expected.1, before / after);
        }
    }
    #[test]
    #[ignore = "GPUI bounded prefix filesystem benchmark"]
    fn benchmark_bounded_workspace_tree_prefix() {
        use std::time::{Duration, Instant};
        for count in [12000, 40000] {
            let root = wide_tree_fixture(count);
            let mut tree = WorkspaceTree::new_with_options(
                root.path(),
                ExplorerVisibilityOptions {
                    show_ignored: true,
                    show_hidden: true,
                },
            )
            .unwrap();
            tree.reveal_directory(Path::new("src/deep/visible/a-subdirectory"))
                .unwrap();
            let expected = listing_with_prefix_policy(&tree, false);
            assert_eq!(listing_with_prefix_policy(&tree, true), expected);
            let mut before = Vec::new();
            let mut after = Vec::new();
            for round in 0..9 {
                for optimized in if round % 2 == 0 {
                    [false, true]
                } else {
                    [true, false]
                } {
                    let start = Instant::now();
                    let actual = listing_with_prefix_policy(&tree, optimized);
                    let elapsed = start.elapsed();
                    assert_eq!(actual, expected);
                    if optimized {
                        after.push(elapsed);
                    } else {
                        before.push(elapsed);
                    }
                }
            }
            fn median_ms(values: &mut [Duration]) -> f64 {
                values.sort();
                values[values.len() / 2].as_secs_f64() * 1000.0
            }
            let before = median_ms(&mut before);
            let after = median_ms(&mut after);
            println!("GPUI prefix entries={count} rows={} truncated={} before_ms={before:.3} after_ms={after:.3} speedup={:.2}x", expected.0.len(), expected.1, before / after);
        }
    }
    #[test]
    #[ignore = "wide GPUI filesystem tree benchmark"]
    fn benchmark_deferred_workspace_tree_paths() {
        use std::time::{Duration, Instant};
        for count in [1500, 12000] {
            let root = wide_tree_fixture(count);
            let mut tree = WorkspaceTree::new_with_options(
                root.path(),
                ExplorerVisibilityOptions {
                    show_ignored: true,
                    show_hidden: true,
                },
            )
            .unwrap();
            tree.reveal_directory(Path::new("src/deep/visible/a-subdirectory"))
                .unwrap();
            let expected = listing_with_policy(&tree, false);
            assert_eq!(listing_with_policy(&tree, true), expected);
            let mut before = Vec::new();
            let mut after = Vec::new();
            for round in 0..9 {
                for optimized in if round % 2 == 0 {
                    [false, true]
                } else {
                    [true, false]
                } {
                    let start = Instant::now();
                    let actual = listing_with_policy(&tree, optimized);
                    let elapsed = start.elapsed();
                    assert_eq!(actual, expected);
                    if optimized {
                        after.push(elapsed);
                    } else {
                        before.push(elapsed);
                    }
                }
            }
            fn median_ms(values: &mut [Duration]) -> f64 {
                values.sort();
                values[values.len() / 2].as_secs_f64() * 1000.0
            }
            let before = median_ms(&mut before);
            let after = median_ms(&mut after);
            println!("GPUI tree entries={count} rows={} truncated={} before_ms={before:.3} after_ms={after:.3} speedup={:.2}x", expected.0.len(), expected.1, before / after);
        }
    }
    #[test]
    fn changing_gitignore_visibility_keeps_expanded_folders_and_safe_root() {
        let root = tempfile::tempdir().unwrap();
        git2::Repository::init(root.path()).unwrap();
        fs::write(root.path().join(".gitignore"), "ignored/\n").unwrap();
        fs::create_dir_all(root.path().join("src/inner")).unwrap();
        fs::create_dir(root.path().join("ignored")).unwrap();
        fs::write(root.path().join("ignored/data.txt"), "x").unwrap();
        fs::write(root.path().join("src/inner/code.rs"), "code").unwrap();
        let mut tree = WorkspaceTree::new(root.path()).unwrap();
        tree.reveal(Path::new("src/inner/code.rs")).unwrap();
        assert!(!tree.rows().iter().any(|row| row.name == "ignored"));
        tree.set_visibility_options(ExplorerVisibilityOptions {
            show_ignored: true,
            show_hidden: true,
        })
        .unwrap();
        assert!(tree.rows().iter().any(|row| row.name == "ignored"));
        assert!(tree.rows().iter().any(|row| row.name == "code.rs"));
        assert!(!tree.rows().iter().any(|row| row.name == ".git"));
        tree.set_visibility_options(ExplorerVisibilityOptions::default())
            .unwrap();
        assert!(!tree.rows().iter().any(|row| row.name == "ignored"));
        assert!(tree.rows().iter().any(|row| row.name == "code.rs"));
    }

    #[test]
    fn lazy_expansion_and_reveal_keep_paths_and_order_stable() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("src/nested")).unwrap();
        fs::create_dir_all(dir.path().join("node_modules/skip")).unwrap();
        fs::write(dir.path().join("src/nested/中文.rs"), "hello").unwrap();
        fs::write(dir.path().join("z.txt"), "hello").unwrap();
        fs::write(dir.path().join("node_modules/skip/a.rs"), "x").unwrap();
        let mut tree = WorkspaceTree::new(dir.path()).unwrap();
        assert_eq!(tree.rows().len(), 2);
        assert_eq!(tree.rows()[0].name, "src");
        assert_eq!(tree.rows()[0].depth, 0);
        assert!(tree.reveal(Path::new("src/nested/中文.rs")).unwrap());
        assert_eq!(tree.rows().len(), 4);
        assert_eq!(tree.rows()[3].name, "z.txt");
        tree.toggle(Path::new("src")).unwrap();
        assert_eq!(tree.rows().len(), 2);
        tree.toggle(Path::new("src")).unwrap();
        assert_eq!(tree.rows().len(), 4);
        assert!(tree.rows()[0].expanded);
        assert!(!tree.truncated());
    }

    #[test]
    fn reveal_nested_directory_expands_ancestors_without_opening_files() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("src/nested")).unwrap();
        fs::create_dir_all(dir.path().join("other/deep")).unwrap();
        fs::write(dir.path().join("src/nested/code.rs"), "unchanged").unwrap();
        let mut tree = WorkspaceTree::new(dir.path()).unwrap();
        tree.reveal_directory(Path::new("src/nested")).unwrap();
        assert!(tree.rows().iter().any(|row| row.relative_path == Path::new("src/nested") && row.expanded));
        assert!(tree.rows().iter().any(|row| row.relative_path == Path::new("src/nested/code.rs")));
        assert!(!tree.rows().iter().any(|row| row.relative_path == Path::new("other/deep")));
        assert!(tree.reveal_directory(Path::new("src/nested/code.rs")).is_err());
        assert!(tree.reveal_directory(Path::new("../outside")).is_err());
        assert_eq!(fs::read_to_string(dir.path().join("src/nested/code.rs")).unwrap(), "unchanged");
    }

    #[test]
    fn explorer_expansion_survives_restart_switch_and_collapse_all() {
        let root_a = tempfile::tempdir().unwrap();
        let root_b = tempfile::tempdir().unwrap();
        let state = tempfile::tempdir().unwrap();
        let store = crate::session::PreviewSessionStore::new(state.path());
        for root in [&root_a, &root_b] {
            fs::create_dir_all(root.path().join("src/nested")).unwrap();
            fs::write(root.path().join("src/nested/data.rs"), "safe").unwrap();
        }
        let open = |root: &Path| WorkspaceTree::new_with_persisted_expansion(root, ExplorerVisibilityOptions::default(), Some(&store)).unwrap();
        let mut a = open(root_a.path());
        a.reveal(Path::new("src/nested/data.rs")).unwrap();
        drop(a);
        let b = open(root_b.path());
        assert_eq!(b.rows().len(), 1);
        assert!(!b.rows()[0].expanded);
        let mut a = open(root_a.path());
        assert!(a.rows().iter().any(|row| row.name == "data.rs"));
        a.toggle(Path::new("src")).unwrap();
        drop(a);
        let mut a = open(root_a.path());
        assert_eq!(a.rows().len(), 1);
        a.toggle(Path::new("src")).unwrap();
        assert!(a.rows().iter().any(|row| row.name == "data.rs"));
        a.collapse_all().unwrap();
        drop(a);
        assert!(!open(root_a.path()).rows()[0].expanded);
        assert_eq!(fs::read_to_string(root_a.path().join("src/nested/data.rs")).unwrap(), "safe");
    }

    #[test]
    fn explorer_expansion_restore_skips_deleted_directories_and_invalid_paths() {
        let dir = tempfile::tempdir().unwrap();
        let state = tempfile::tempdir().unwrap();
        let store = crate::session::PreviewSessionStore::new(state.path());
        fs::create_dir_all(dir.path().join("src/deleted")).unwrap();
        fs::create_dir_all(dir.path().join("src/kept")).unwrap();
        let open = || WorkspaceTree::new_with_persisted_expansion(dir.path(), ExplorerVisibilityOptions::default(), Some(&store)).unwrap();
        let mut tree = open();
        tree.reveal_directory(Path::new("src/deleted")).unwrap();
        tree.reveal_directory(Path::new("src/kept")).unwrap();
        assert!(store.save_explorer_expansion(tree.root(), vec![PathBuf::from("../outside")]).is_err());
        drop(tree);
        fs::remove_dir(dir.path().join("src/deleted")).unwrap();
        let tree = open();
        assert!(tree.rows().iter().any(|row| row.name == "kept" && row.expanded));
        assert!(!tree.expanded.contains(Path::new("src/deleted")));
    }

    #[test]
    fn rejects_outside_and_non_directory_expansions_without_writes() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("src")).unwrap();
        fs::write(dir.path().join("file.txt"), "unchanged").unwrap();
        let mut tree = WorkspaceTree::new(dir.path()).unwrap();
        for path in ["../file.txt", "src/../../file.txt"] {
            assert!(tree.toggle(Path::new(path)).is_err());
        }
        assert!(tree.toggle(Path::new("file.txt")).is_err());
        assert_eq!(
            fs::read_to_string(dir.path().join("file.txt")).unwrap(),
            "unchanged"
        );
    }

    #[test]
    fn classic_collapse_all_and_filter_reveal_folder_preserve_file_data() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("src/nested")).unwrap();
        fs::write(dir.path().join("src/nested/data.rs"), "safe").unwrap();
        let mut tree = WorkspaceTree::new(dir.path()).unwrap();
        tree.reveal_directory(Path::new("src/nested")).unwrap();
        assert!(tree.rows().iter().any(|row| row.name == "data.rs"));
        assert!(tree
            .rows()
            .iter()
            .any(|row| row.name == "nested" && row.expanded));
        assert!(tree.collapse(Path::new("src/nested")).unwrap());
        assert!(!tree.collapse(Path::new("src/nested")).unwrap());
        assert!(!tree.rows().iter().any(|row| row.name == "data.rs"));
        tree.reveal_directory(Path::new("src/nested")).unwrap();
        tree.collapse_all().unwrap();
        assert_eq!(tree.rows().len(), 1);
        assert!(!tree.rows()[0].expanded);
        assert!(tree
            .reveal_directory(Path::new("src/nested/data.rs"))
            .is_err());
        assert!(tree.reveal_directory(Path::new("../src")).is_err());
        assert_eq!(
            fs::read_to_string(dir.path().join("src/nested/data.rs")).unwrap(),
            "safe"
        );
    }

    #[test]
    fn empty_folders_have_no_children_and_links_are_leaf_rows() {
        let temp = tempfile::tempdir().unwrap();
        fs::create_dir_all(temp.path().join("full/inner")).unwrap();
        fs::create_dir_all(temp.path().join("empty")).unwrap();
        fs::create_dir_all(temp.path().join("repo/.git")).unwrap();
        fs::write(temp.path().join("target.txt"), "x").unwrap();
        #[cfg(unix)]
        let linked = std::os::unix::fs::symlink(temp.path().join("full"), temp.path().join("alias")).is_ok();
        // Creating a link needs a privilege on Windows that a developer may lack.
        #[cfg(windows)]
        let linked = std::os::windows::fs::symlink_dir(temp.path().join("full"), temp.path().join("alias")).is_ok();
        let mut tree = WorkspaceTree::new_with_options(temp.path(), ExplorerVisibilityOptions { show_ignored: true, show_hidden: true }).unwrap();
        let children = |tree: &WorkspaceTree, name: &str| tree.rows().iter().find(|row| row.name == name).unwrap().has_children;
        assert!(children(&tree, "full"));
        assert!(!children(&tree, "empty") && !children(&tree, "repo"));
        if linked {
            let row = tree.rows().iter().find(|row| row.name == "alias").unwrap();
            assert!(row.is_symlink && !row.is_directory);
            assert!(tree.toggle(Path::new("alias")).is_err());
        }
        fs::write(temp.path().join("empty/new.txt"), "x").unwrap();
        tree.toggle(Path::new("full")).unwrap();
        assert!(!children(&tree, "inner"));
        tree.refresh().unwrap();
        assert!(children(&tree, "empty"));
    }

    #[test]
    fn a_folder_with_only_ignored_files_is_left_out_until_ignored_files_are_shown() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        git2::Repository::init(root).unwrap();
        fs::write(root.join(".gitignore"), "*.log\n").unwrap();
        for folder in ["logs/deep", "mixed", "empty", "holds_empty/inner"] { fs::create_dir_all(root.join(folder)).unwrap(); }
        fs::write(root.join("logs/a.log"), "x").unwrap();
        fs::write(root.join("logs/deep/b.log"), "x").unwrap();
        fs::write(root.join("mixed/a.log"), "x").unwrap();
        fs::write(root.join("mixed/a.txt"), "x").unwrap();
        let folders = |show_ignored: bool| {
            let options = ExplorerVisibilityOptions { show_ignored, show_hidden: true };
            WorkspaceTree::new_with_options(root, options).unwrap().rows().iter()
                .filter(|row| row.is_directory).map(|row| (row.name.clone(), row.has_children)).collect::<Vec<_>>()
        };
        let row = |name: &str, children: bool| (name.to_owned(), children);
        assert_eq!(folders(false), [row("empty", false), row("holds_empty", true), row("mixed", true)]);
        assert_eq!(folders(true), [row("empty", false), row("holds_empty", true), row("logs", true), row("mixed", true)]);
    }
}
