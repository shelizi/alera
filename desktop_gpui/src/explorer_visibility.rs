//! Shared Explorer visibility rules for the tree and filtered file index.
//! This never follows symlinks and never exposes Git metadata directories.
use git2::Repository;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

const VISIBILITY_BATCH_SIZE: usize = 1024;
const MAX_VISIBILITY_WORKERS: usize = 4;
const MIN_PARALLEL_VISIBILITY_ROWS: usize = 128;
// A whole-workspace index can amortize a two-way split even for small
// directories. Keep the tree's higher threshold for interactive expansion.
pub(crate) const MIN_PARALLEL_INDEX_ROWS: usize = 32;
// Share the extra-worker limit across simultaneous directory listings.
static ACTIVE_VISIBILITY_WORKERS: AtomicUsize = AtomicUsize::new(0);

struct VisibilityWorkerPermit;
impl VisibilityWorkerPermit {
    fn try_claim() -> Option<Self> {
        ACTIVE_VISIBILITY_WORKERS
            .fetch_update(Ordering::AcqRel, Ordering::Relaxed, |active| {
                (active < MAX_VISIBILITY_WORKERS - 1).then_some(active + 1)
            })
            .ok()?;
        Some(Self)
    }
}
impl Drop for VisibilityWorkerPermit {
    fn drop(&mut self) {
        ACTIVE_VISIBILITY_WORKERS.fetch_sub(1, Ordering::Release);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExplorerVisibilityOptions {
    pub show_ignored: bool,
    pub show_hidden: bool,
}

impl Default for ExplorerVisibilityOptions {
    fn default() -> Self {
        Self {
            show_ignored: false,
            // Flutter Classic displays this toggle only on Windows.
            show_hidden: !cfg!(windows),
        }
    }
}

const MAX_CONTENT_DEPTH: usize = 32;
const MAX_CONTENT_VISITS: usize = 2048;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DirectoryContents {
    Empty,
    IgnoredOnly,
    Listable,
}

pub struct ExplorerVisibility {
    root: PathBuf,
    options: ExplorerVisibilityOptions,
    repository: Option<Repository>,
    git_workdir: Option<PathBuf>,
}

impl std::fmt::Debug for ExplorerVisibility {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ExplorerVisibility")
            .field("root", &self.root)
            .field("options", &self.options)
            .finish_non_exhaustive()
    }
}

impl ExplorerVisibility {
    pub fn new(root: &Path, options: ExplorerVisibilityOptions) -> Self {
        let repository = Repository::discover(root).ok();
        let git_workdir = repository
            .as_ref()
            .and_then(|repository| repository.workdir())
            .map(|path| dunce::canonicalize(path).unwrap_or_else(|_| path.to_path_buf()));
        Self {
            root: root.to_path_buf(),
            options,
            repository,
            git_workdir,
        }
    }

    pub fn options(&self) -> ExplorerVisibilityOptions {
        self.options
    }

    pub fn includes(&self, path: &Path, is_directory: bool) -> bool {
        self.includes_with_hidden(path, is_directory, |name| is_hidden(path, name))
    }

    /// Enumeration fast path, retaining the GPUI-specific visibility policy.
    pub fn includes_entry(&self, entry: &std::fs::DirEntry, is_directory: bool) -> bool {
        self.includes_entry_at_path(entry, &entry.path(), is_directory)
    }

    /// The caller supplies the path from this same DirEntry so subsequent
    /// indexing can reuse it rather than asking the OS string for it again.
    pub(crate) fn includes_entry_at_path(
        &self,
        entry: &std::fs::DirEntry,
        path: &Path,
        is_directory: bool,
    ) -> bool {
        self.includes_with_hidden(path, is_directory, |name| {
            #[cfg(windows)]
            if !is_directory {
                use alera_core::workspace_files::desktop_listing::reusable_desktop_enumeration_metadata;
                use std::os::windows::fs::MetadataExt;
                if let Some(metadata) = reusable_desktop_enumeration_metadata(path, || entry.metadata().ok()) {
                    return metadata.file_attributes() & 0x2 != 0;
                }
            }
            is_hidden(path, name)
        })
    }

    /// Reopen the exact same repository/worktree for a read-only worker.
    /// A missing or different repository is not a new visibility policy.
    fn independent_worker(&self) -> Option<Self> {
        let original = self.repository.as_ref()?;
        let repository = Repository::open(self.git_workdir.as_ref()?).ok()?;
        if repository.path() != original.path() || repository.workdir() != original.workdir() {
            return None;
        }
        Some(Self {
            root: self.root.clone(),
            options: self.options,
            repository: Some(repository),
            git_workdir: self.git_workdir.clone(),
        })
    }

    #[cfg(test)]
    fn filter_entry_chunk(&self, entries: &mut [DirectoryVisibilityEntry], workers: usize) {
        let serial = |visibility: &Self, entries: &mut [DirectoryVisibilityEntry]| {
            for row in entries {
                row.visible = visibility.includes_entry(&row.entry, row.is_directory);
            }
        };
        if workers <= 1 || entries.len() < MIN_PARALLEL_VISIBILITY_ROWS {
            serial(self, entries);
            return;
        }
        let requested = workers
            .min(MAX_VISIBILITY_WORKERS)
            .min(entries.len().div_ceil(64));
        let mut independent = Vec::new();
        for _ in 1..requested {
            let Some(permit) = VisibilityWorkerPermit::try_claim() else {
                break;
            };
            let Some(worker) = self.independent_worker() else {
                // If repository identity cannot be verified, preserve the
                // original handle and policy for every row.
                serial(self, entries);
                return;
            };
            independent.push((permit, worker));
        }
        if independent.is_empty() {
            serial(self, entries);
            return;
        }
        let chunk_size = entries.len().div_ceil(independent.len() + 1);
        let complete = std::thread::scope(|scope| {
            let mut chunks = entries.chunks_mut(chunk_size);
            let first = chunks.next().expect("nonempty visibility batch");
            let mut handles = Vec::new();
            let mut complete = true;
            for ((permit, worker), chunk) in independent.into_iter().zip(chunks) {
                match std::thread::Builder::new()
                    .name("alera-gpui-visibility".into())
                    .spawn_scoped(scope, move || {
                        let _permit = permit;
                        serial(&worker, chunk);
                    }) {
                    Ok(handle) => handles.push(handle),
                    Err(_) => complete = false,
                }
            }
            serial(self, first);
            for handle in handles {
                if let Err(panic) = handle.join() {
                    std::panic::resume_unwind(panic);
                }
            }
            complete
        });
        if !complete {
            // Thread creation failed. Recheck the complete batch serially
            // rather than publishing an unchecked or partial result.
            serial(self, entries);
        }
    }

    /// Retain idle libgit2 handles only within the caller's current
    /// directory enumeration. Permits are still acquired for each batch,
    /// and released by the worker before its handle is returned.
    fn filter_entry_chunk_reusing(
        &self,
        entries: &mut [DirectoryVisibilityEntry],
        workers: usize,
        reused: &mut Vec<Self>,
    ) {
        self.filter_entry_chunk_with_threshold(
            entries,
            workers,
            reused,
            MIN_PARALLEL_VISIBILITY_ROWS,
        );
    }

    fn filter_entry_chunk_with_threshold(
        &self,
        entries: &mut [DirectoryVisibilityEntry],
        workers: usize,
        reused: &mut Vec<Self>,
        minimum: usize,
    ) {
        let serial = |visibility: &Self, entries: &mut [DirectoryVisibilityEntry]| {
            for row in entries {
                row.visible = visibility.includes_entry(&row.entry, row.is_directory);
            }
        };
        if workers <= 1 || entries.len() < minimum {
            serial(self, entries);
            return;
        }
        let requested = workers
            .min(MAX_VISIBILITY_WORKERS)
            .min(entries.len().div_ceil(64).max(2));
        let mut independent = Vec::new();
        for _ in 1..requested {
            let Some(permit) = VisibilityWorkerPermit::try_claim() else {
                break;
            };
            let Some(worker) = reused.pop().or_else(|| self.independent_worker()) else {
                // If repository identity cannot be verified, preserve the
                // original handle and policy for every row.
                serial(self, entries);
                return;
            };
            independent.push((permit, worker));
        }
        if independent.is_empty() {
            serial(self, entries);
            return;
        }
        let chunk_size = entries.len().div_ceil(independent.len() + 1);
        let complete = std::thread::scope(|scope| {
            let mut chunks = entries.chunks_mut(chunk_size);
            let first = chunks.next().expect("nonempty visibility batch");
            let mut handles = Vec::new();
            let mut complete = true;
            for ((permit, worker), chunk) in independent.into_iter().zip(chunks) {
                match std::thread::Builder::new()
                    .name("alera-gpui-visibility".into())
                    .spawn_scoped(scope, move || {
                        let _permit = permit;
                        serial(&worker, chunk);
                        worker
                    }) {
                    Ok(handle) => handles.push(handle),
                    Err(_) => complete = false,
                }
            }
            serial(self, first);
            for handle in handles {
                match handle.join() {
                    Ok(worker) => reused.push(worker),
                    Err(panic) => std::panic::resume_unwind(panic),
                }
            }
            complete
        });
        if !complete {
            // Thread creation failed. Recheck the complete batch serially
            // rather than publishing an unchecked or partial result.
            serial(self, entries);
        }
    }

    /// Enumerate every ordinary child, retaining read_dir/file_type errors,
    /// and emit visible rows in their original enumeration order. The
    /// expensive Git ignore checks use independent read-only libgit2
    /// handles in bounded batches; no external process or result cache.
    pub(crate) fn visit_visible_directory_entries(
        &self,
        directory: std::fs::ReadDir,
        visit: impl FnMut(std::fs::DirEntry, bool),
    ) -> io::Result<()> {
        self.visit_visible_directory_entries_with_workers(
            directory,
            self.parallel_worker_count(),
            visit,
        )
    }

    /// Classic leaves a folder out when everything in it is ignored, but shows
    /// it while it is empty or holds an empty folder. The search is bounded and
    /// an unclear answer shows the folder.
    pub(crate) fn directory_contents(&self, directory: &Path) -> DirectoryContents {
        let mut pending = vec![(directory.to_path_buf(), 0)];
        let mut visits = 0;
        let mut nested_empty = false;
        while let Some((current, depth)) = pending.pop() {
            let Ok(entries) = std::fs::read_dir(&current) else { return DirectoryContents::Listable; };
            let mut empty = true;
            for entry in entries.flatten() {
                if matches!(entry.file_name().to_str(), Some(".git" | ".worktrees")) { continue; }
                if self.options.show_ignored { return DirectoryContents::Listable; }
                empty = false;
                visits += 1;
                if visits > MAX_CONTENT_VISITS { return DirectoryContents::Listable; }
                let path = entry.path();
                if self.is_ignored(&path) { continue; }
                if !entry.file_type().is_ok_and(|kind| kind.is_dir()) || depth >= MAX_CONTENT_DEPTH {
                    return DirectoryContents::Listable;
                }
                pending.push((path, depth + 1));
            }
            if empty {
                if depth == 0 { return DirectoryContents::Empty; }
                nested_empty = true;
            }
        }
        if nested_empty { DirectoryContents::Listable } else { DirectoryContents::IgnoredOnly }
    }

    fn is_ignored(&self, path: &Path) -> bool {
        // Git knows which folders are really ignored; the name list is
        // only a guess for workspaces without a repository.
        let Some(repository) = &self.repository else {
            return path.file_name().and_then(|name| name.to_str()).is_some_and(is_generated);
        };
        self.git_workdir.as_ref().and_then(|workdir| path.strip_prefix(workdir).ok())
            .is_some_and(|relative| repository.status_should_ignore(relative).unwrap_or(false))
    }

    pub(crate) fn parallel_worker_count(&self) -> usize {
        if !self.options.show_ignored && self.repository.is_some() {
            std::thread::available_parallelism()
                .map(|count| count.get().min(MAX_VISIBILITY_WORKERS))
                .unwrap_or(1)
        } else {
            1
        }
    }

    /// Links are visited as leaves, like Classic lists them. Callers must not
    /// follow them.
    fn visit_visible_directory_entries_with_workers(
        &self,
        directory: std::fs::ReadDir,
        workers: usize,
        mut visit: impl FnMut(std::fs::DirEntry, bool),
    ) -> io::Result<()> {
        if workers <= 1 || self.options.show_ignored || self.repository.is_none() {
            for entry in directory {
                let entry = entry?;
                let kind = entry.file_type()?;
                if !kind.is_symlink() && !kind.is_file() && !kind.is_dir() {
                    continue;
                }
                if self.includes_entry(&entry, kind.is_dir()) {
                    visit(entry, kind.is_dir());
                }
            }
            return Ok(());
        }
        let mut batch = Vec::new();
        let mut reused = Vec::new();
        let mut flush = |batch: &mut Vec<DirectoryVisibilityEntry>| {
            self.filter_entry_chunk_reusing(batch, workers, &mut reused);
            for row in batch.drain(..) {
                if row.visible {
                    visit(row.entry, row.is_directory);
                }
            }
        };
        for entry in directory {
            let entry = entry?;
            let kind = entry.file_type()?;
            if !kind.is_symlink() && !kind.is_file() && !kind.is_dir() {
                continue;
            }
            batch.push(DirectoryVisibilityEntry {
                entry,
                is_directory: kind.is_dir(),
                visible: false,
            });
            if batch.len() == VISIBILITY_BATCH_SIZE {
                flush(&mut batch);
            }
        }
        if !batch.is_empty() {
            flush(&mut batch);
        }
        Ok(())
    }

    #[cfg(test)]
    fn visit_directory_before_handle_reuse(
        &self,
        directory: std::fs::ReadDir,
        workers: usize,
        mut visit: impl FnMut(std::fs::DirEntry, bool),
    ) -> io::Result<()> {
        if workers <= 1 || self.options.show_ignored || self.repository.is_none() {
            for entry in directory {
                let entry = entry?;
                let kind = entry.file_type()?;
                if kind.is_symlink() || (!kind.is_file() && !kind.is_dir()) {
                    continue;
                }
                if self.includes_entry(&entry, kind.is_dir()) {
                    visit(entry, kind.is_dir());
                }
            }
            return Ok(());
        }
        let mut batch = Vec::new();
        let mut flush = |batch: &mut Vec<DirectoryVisibilityEntry>| {
            self.filter_entry_chunk(batch, workers);
            for row in batch.drain(..) {
                if row.visible {
                    visit(row.entry, row.is_directory);
                }
            }
        };
        for entry in directory {
            let entry = entry?;
            let kind = entry.file_type()?;
            if kind.is_symlink() || (!kind.is_file() && !kind.is_dir()) {
                continue;
            }
            batch.push(DirectoryVisibilityEntry {
                entry,
                is_directory: kind.is_dir(),
                visible: false,
            });
            if batch.len() == VISIBILITY_BATCH_SIZE {
                flush(&mut batch);
            }
        }
        if !batch.is_empty() {
            flush(&mut batch);
        }
        Ok(())
    }

    /// Indexing has two additional stopping conditions: raw entries visited
    /// and visible files retained. Size each batch by both remaining budgets
    /// so it never reads or probes an entry after the file limit is reached.
    /// As in the serial indexer, probe one iterator item at the visit limit
    /// to distinguish exact exhaustion from truncation (or an iterator error).
    pub(crate) fn visit_visible_index_entries(
        &self,
        mut entries: impl Iterator<Item = io::Result<std::fs::DirEntry>>,
        workers: usize,
        remaining_visits: &mut usize,
        mut remaining_files: usize,
        minimum: usize,
        mut visit: impl FnMut(PathBuf, bool),
    ) -> io::Result<bool> {
        if remaining_files == 0 {
            return Ok(true);
        }
        if workers <= 1 || self.options.show_ignored || self.repository.is_none() {
            for entry in entries {
                let entry = entry?;
                if *remaining_visits == 0 {
                    return Ok(true);
                }
                *remaining_visits -= 1;
                let kind = entry.file_type()?;
                if kind.is_symlink() || (!kind.is_dir() && !kind.is_file()) {
                    continue;
                }
                let path = entry.path();
                if !self.includes_entry_at_path(&entry, &path, kind.is_dir()) {
                    continue;
                }
                visit(path, kind.is_dir());
                if kind.is_file() {
                    remaining_files -= 1;
                    if remaining_files == 0 {
                        return Ok(true);
                    }
                }
            }
            return Ok(false);
        }

        let mut batch = Vec::new();
        let mut reused = Vec::new();
        loop {
            let budget = VISIBILITY_BATCH_SIZE
                .min(*remaining_visits)
                .min(remaining_files);
            if budget == 0 {
                // File exhaustion is checked immediately after publication.
                // Here only the raw visit budget can be exhausted.
                return match entries.next() {
                    Some(entry) => {
                        entry?;
                        Ok(true)
                    }
                    None => Ok(false),
                };
            }
            let mut exhausted = false;
            for _ in 0..budget {
                let Some(entry) = entries.next() else {
                    exhausted = true;
                    break;
                };
                let entry = entry?;
                *remaining_visits -= 1;
                let kind = entry.file_type()?;
                if kind.is_symlink() || (!kind.is_dir() && !kind.is_file()) {
                    continue;
                }
                batch.push(DirectoryVisibilityEntry {
                    entry,
                    is_directory: kind.is_dir(),
                    visible: false,
                });
            }
            self.filter_entry_chunk_with_threshold(&mut batch, workers, &mut reused, minimum);
            for row in batch.drain(..) {
                if !row.visible {
                    continue;
                }
                visit(row.entry.path(), row.is_directory);
                if !row.is_directory {
                    remaining_files -= 1;
                    if remaining_files == 0 {
                        return Ok(true);
                    }
                }
            }
            if exhausted {
                return Ok(false);
            }
        }
    }
    fn includes_with_hidden(
        &self,
        path: &Path,
        is_directory: bool,
        hidden: impl FnOnce(&str) -> bool,
    ) -> bool {
        if !path.starts_with(&self.root) {
            return false;
        }
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            return false;
        };
        if matches!(name, ".git" | ".worktrees") {
            return false;
        }
        if !self.options.show_hidden && hidden(name) {
            return false;
        }
        if !self.options.show_ignored && self.is_ignored(path) {
            return false;
        }
        // Explicitly record directory-ness at call sites; visibility itself
        // must never traverse into a directory or modify any entry.
        let _ = is_directory;
        true
    }
}

struct DirectoryVisibilityEntry {
    entry: std::fs::DirEntry,
    is_directory: bool,
    visible: bool,
}
fn is_generated(name: &str) -> bool {
    matches!(
        name,
        "node_modules"
            | "target"
            | "dist"
            | "build"
            | ".next"
            | ".dart_tool"
            | ".venv"
            | "vendor"
            | ".idea"
    )
}

fn is_hidden(path: &Path, name: &str) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Windows FILE_ATTRIBUTE_HIDDEN; a .gitignore file is not hidden
        // merely because its name begins with a dot.
        let _ = name;
        std::fs::metadata(path).is_ok_and(|metadata| metadata.file_attributes() & 0x2 != 0)
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        name.starts_with('.')
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn listing_fixture(count: usize) -> tempfile::TempDir {
        let root = tempfile::tempdir().unwrap();
        Repository::init(root.path()).unwrap();
        fs::write(root.path().join(".gitignore"), "*.tmp\n").unwrap();
        for index in 0..count {
            let name = if index % 5 == 0 {
                format!("cache-{index:05}.tmp")
            } else if index % 2 == 0 {
                format!("Item-{index:05}.rs")
            } else {
                format!("item-{index:05}.txt")
            };
            fs::write(root.path().join(name), "fixture").unwrap();
        }
        for name in ["src", "empty", "node_modules", ".worktrees", ".dot-dir"] {
            fs::create_dir(root.path().join(name)).unwrap();
        }
        for name in [".dotfile", "space name.txt", "unicode-\u{00e9}.txt"] {
            fs::write(root.path().join(name), "fixture").unwrap();
        }
        fs::write(root.path().join("src/.gitignore"), "private.rs\n").unwrap();
        fs::write(root.path().join("src/private.rs"), "ignored").unwrap();
        fs::write(root.path().join("src/public.rs"), "visible").unwrap();
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .attributes(0x2)
                .open(root.path().join("hidden.txt"))
                .unwrap();
            assert!(is_hidden(&root.path().join("hidden.txt"), "hidden.txt"));
        }
        root
    }

    fn collect_listing(
        root: &Path,
        relative: &Path,
        options: ExplorerVisibilityOptions,
        optimized: bool,
    ) -> Vec<(String, bool, PathBuf)> {
        let visibility = ExplorerVisibility::new(root, options);
        let mut rows = Vec::new();
        for entry in fs::read_dir(root.join(relative)).unwrap() {
            let entry = entry.unwrap();
            let kind = entry.file_type().unwrap();
            if kind.is_symlink() || (!kind.is_dir() && !kind.is_file()) {
                continue;
            }
            let included = if optimized {
                visibility.includes_entry(&entry, kind.is_dir())
            } else {
                visibility.includes(&entry.path(), kind.is_dir())
            };
            if included {
                let name = entry.file_name();
                rows.push((
                    name.to_string_lossy().into_owned(),
                    kind.is_dir(),
                    relative.join(name),
                ));
            }
        }
        if optimized {
            alera_core::workspace_files::desktop_listing::sort_desktop_directory_entries(
                &mut rows,
                |row| (row.0.as_str(), row.1),
            );
        } else {
            rows.sort_by(|a, b| {
                b.1.cmp(&a.1)
                    .then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase()))
                    .then_with(|| a.0.cmp(&b.0))
            });
        }
        rows
    }

    #[test]
    fn enumerated_visibility_and_cached_order_match_previous_gpui_policy() {
        let root = listing_fixture(100);
        let path = dunce::canonicalize(root.path()).unwrap();
        for relative in ["", "src"] {
            for show_ignored in [false, true] {
                for show_hidden in [false, true] {
                    let options = ExplorerVisibilityOptions {
                        show_ignored,
                        show_hidden,
                    };
                    let old = collect_listing(&path, Path::new(relative), options, false);
                    let new = collect_listing(&path, Path::new(relative), options, true);
                    assert_eq!(old, new, "{relative}: {options:?}");
                    assert!(!new
                        .iter()
                        .any(|row| row.0 == ".git" || row.0 == ".worktrees"));
                    if !show_ignored {
                        assert!(!new.iter().any(|row| row.0.ends_with(".tmp")
                            || row.0 == "private.rs"));
                    }
                    #[cfg(windows)]
                    if !show_hidden {
                        assert!(!new.iter().any(|row| row.0 == "hidden.txt"));
                    }
                }
            }
        }
        let options = ExplorerVisibilityOptions {
            show_ignored: true,
            show_hidden: false,
        };
        let before = collect_listing(&path, Path::new(""), options, true);
        assert!(before.iter().any(|row| row.0 == "Item-00002.rs"));
        fs::remove_file(path.join("Item-00002.rs")).unwrap();
        fs::write(path.join("fresh.txt"), "fresh").unwrap();
        let after = collect_listing(&path, Path::new(""), options, true);
        assert_eq!(after, collect_listing(&path, Path::new(""), options, false));
        assert!(after.iter().any(|row| row.0 == "fresh.txt"));
        assert!(!after.iter().any(|row| row.0 == "Item-00002.rs"));
    }

    fn visibility_paths(
        visibility: &ExplorerVisibility,
        directory: &Path,
        workers: usize,
    ) -> Vec<(PathBuf, bool)> {
        let mut paths = Vec::new();
        visibility
            .visit_visible_directory_entries_with_workers(
                fs::read_dir(directory).unwrap(),
                workers,
                |entry, kind| {
                    paths.push((entry.path(), kind));
                },
            )
            .unwrap();
        paths.sort();
        paths
    }

    fn populate_ignore_rules(root: &Path, count: usize) {
        fs::create_dir_all(root.join("src/deep")).unwrap();
        fs::write(root.join(".gitignore"), "*.tmp\nignored-dir/\n!keep.tmp\n").unwrap();
        fs::write(root.join("src/.gitignore"), "*.rs\n!keep.rs\n").unwrap();
        fs::create_dir_all(root.join("src/ignored-dir")).unwrap();
        fs::create_dir_all(root.join("src/node_modules")).unwrap();
        for name in [
            "keep.tmp",
            "tracked.tmp",
            "keep.rs",
            "drop.rs",
            "UPPER.TMP",
            "excluded.local",
            "excluded.global",
            ".dotfile",
            "unicode-\u{4e2d}\u{6587}.txt",
        ] {
            fs::write(root.join("src").join(name), "fixture").unwrap();
        }
        for i in 0..count {
            let name = match i % 3 {
                0 => format!("file-{i:05}.tmp"),
                1 => format!("file-{i:05}.rs"),
                _ => format!("file-{i:05}.txt"),
            };
            fs::write(root.join("src").join(name), "fixture").unwrap();
        }
        #[cfg(windows)]
        if !root.join("src/hidden-special.txt").exists() {
            use std::os::windows::fs::OpenOptionsExt;
            fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .attributes(0x2)
                .open(root.join("src/hidden-special.txt"))
                .unwrap();
        }
        // APFS refuses a name that is not UTF-8, so no such file can exist there.
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            use std::os::unix::ffi::OsStringExt;
            fs::write(
                root.join("src")
                    .join(std::ffi::OsString::from_vec(vec![b'x', 0xff, b'y'])),
                "invalid name",
            )
            .unwrap();
        }
        #[cfg(unix)]
        {
            if !root.join("src/alias.txt").exists() {
                std::os::unix::fs::symlink(root.join("src/keep.rs"), root.join("src/alias.txt"))
                    .unwrap();
            }
        }
    }

    #[test]
    fn bounded_parallel_visibility_preserves_ignore_rules_and_worktree_identity() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().join("base");
        fs::create_dir(&base).unwrap();
        let repo = Repository::init(&base).unwrap();
        let base = dunce::canonicalize(&base).unwrap();
        populate_ignore_rules(&base, VISIBILITY_BATCH_SIZE + 65);
        let excludes = temp.path().join("global-excludes");
        fs::write(&excludes, "excluded.global\n").unwrap();
        fs::write(repo.path().join("info/exclude"), "excluded.local\n").unwrap();
        let mut config = repo.config().unwrap();
        config
            .set_str("core.excludesfile", excludes.to_str().unwrap())
            .unwrap();
        config.set_bool("core.ignorecase", true).unwrap();
        let mut index = repo.index().unwrap();
        for path in [
            ".gitignore",
            "src/.gitignore",
            "src/tracked.tmp",
            "src/keep.rs",
        ] {
            index.add_path(Path::new(path)).unwrap();
        }
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let signature = git2::Signature::now("Test", "test@example.invalid").unwrap();
        repo.commit(Some("HEAD"), &signature, &signature, "fixture", &tree, &[])
            .unwrap();

        let linked_path = temp.path().join("linked");
        repo.worktree("linked", &linked_path, None).unwrap();
        let linked = dunce::canonicalize(&linked_path).unwrap();
        populate_ignore_rules(&linked, 350);

        for root in [&base, &linked] {
            for show_ignored in [false, true] {
                for show_hidden in [false, true] {
                    let options = ExplorerVisibilityOptions {
                        show_ignored,
                        show_hidden,
                    };
                    for workspace in [root.clone(), root.join("src")] {
                        let visibility = ExplorerVisibility::new(&workspace, options);
                        assert!(
                            visibility.independent_worker().is_some(),
                            "worktree={workspace:?}"
                        );
                        let directory = root.join("src");
                        let before = visibility_paths(&visibility, &directory, 1);
                        let after =
                            visibility_paths(&visibility, &directory, MAX_VISIBILITY_WORKERS);
                        assert_eq!(before, after, "workspace={workspace:?} options={options:?}");
                        if !show_ignored {
                            assert!(!after
                                .iter()
                                .any(|(path, _)| path.ends_with("excluded.local")
                                    || path.ends_with("excluded.global")));
                            // Not listed by any ignore file, so Git shows it.
                            assert!(after.iter().any(|(path, _)| path.ends_with("node_modules")));
                        }
                    }
                }
            }
        }

        // Re-read after an external ignore-file change; neither batch
        // selection nor the worker handle may cache visibility results.
        let visibility = ExplorerVisibility::new(
            &base,
            ExplorerVisibilityOptions {
                show_ignored: false,
                show_hidden: true,
            },
        );
        let directory = base.join("src");
        let before = visibility_paths(&visibility, &directory, MAX_VISIBILITY_WORKERS);
        fs::write(directory.join(".gitignore"), "*.txt\n").unwrap();
        let after = visibility_paths(&visibility, &directory, MAX_VISIBILITY_WORKERS);
        assert_eq!(after, visibility_paths(&visibility, &directory, 1));
        assert_ne!(before, after);
    }
    #[test]
    fn parallel_index_batches_preserve_exact_read_and_file_budgets() {
        let temp = tempfile::tempdir().unwrap();
        Repository::init(temp.path()).unwrap();
        let root = dunce::canonicalize(temp.path()).unwrap();
        let directory = root.join("data");
        fs::create_dir(&directory).unwrap();
        fs::write(root.join(".gitignore"), "*.tmp\n").unwrap();
        for i in 0..1300 {
            let extension = if i % 4 == 0 { "tmp" } else { "txt" };
            fs::write(
                directory.join(format!("file-{i:05}.{extension}")),
                "fixture",
            )
            .unwrap();
        }
        let visibility = ExplorerVisibility::new(
            &root,
            ExplorerVisibilityOptions {
                show_ignored: false,
                show_hidden: true,
            },
        );
        let run = |workers, visits, files, injected_error: Option<usize>| {
            let mut entries: Vec<_> = fs::read_dir(&directory)
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap();
            entries.sort_by_key(|entry| entry.file_name());
            let reads = std::cell::Cell::new(0);
            let entries = entries.into_iter().enumerate().map(|(index, entry)| {
                reads.set(reads.get() + 1);
                if Some(index) == injected_error {
                    Err(io::Error::new(
                        io::ErrorKind::PermissionDenied,
                        "injected iterator error",
                    ))
                } else {
                    Ok(entry)
                }
            });
            let mut remaining = visits;
            let mut paths = Vec::new();
            let result = visibility.visit_visible_index_entries(
                entries,
                workers,
                &mut remaining,
                files,
                MIN_PARALLEL_INDEX_ROWS,
                |path, is_dir| {
                    paths.push((path, is_dir));
                },
            );
            (
                result.map_err(|error| error.kind()),
                reads.get(),
                remaining,
                paths,
            )
        };
        for (visits, files, error) in [
            (0, 100, None),
            (0, 100, Some(0)),
            (1, 100, None),
            (31, 1000, None),
            (32, 1000, None),
            (33, 1000, None),
            (63, 1000, None),
            (64, 1000, None),
            (127, 1000, None),
            (128, 1000, None),
            (1024, 2000, None),
            (1300, 2000, None),
            (1301, 2000, None),
            (2000, 1, None),
            (2000, 31, None),
            (2000, 32, None),
            (2000, 33, None),
            (2000, 63, None),
            (2000, 64, None),
            (2000, 128, None),
            (2000, 512, None),
            (2000, 975, None),
            (2000, 976, None),
            (2000, 100, Some(200)),
            (128, 2000, Some(128)),
            (2000, 2000, Some(1100)),
        ] {
            let before = run(1, visits, files, error);
            let after = run(4, visits, files, error);
            assert_eq!(
                after.0, before.0,
                "visits={visits} files={files} error={error:?}"
            );
            assert_eq!(after.1, before.1, "raw iterator reads");
            assert_eq!(after.2, before.2, "remaining visit budget");
            // An iterator error aborts the whole index. No partial index
            // escapes, so only successful results need row parity.
            if before.0.is_ok() {
                assert_eq!(after.3, before.3, "publication order");
            }
        }
    }
    #[test]
    fn reused_worker_handles_preserve_fresh_directory_ignore_rules() {
        let fixture = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(fixture.path()).unwrap();
        Repository::init(&root).unwrap();
        let directory = root.join("src");
        fs::create_dir(&directory).unwrap();
        fs::write(root.join(".gitignore"), "*.tmp\n").unwrap();
        for i in 0..1400 {
            let suffix = if i % 2 == 0 { "tmp" } else { "txt" };
            fs::write(directory.join(format!("file-{i:05}.{suffix}")), "fixture").unwrap();
        }
        let options = ExplorerVisibilityOptions {
            show_ignored: false,
            show_hidden: true,
        };
        let visibility = ExplorerVisibility::new(&root, options);
        let mut rows: Vec<_> = fs::read_dir(&directory)
            .unwrap()
            .map(|entry| {
                let entry = entry.unwrap();
                DirectoryVisibilityEntry {
                    entry,
                    is_directory: false,
                    visible: false,
                }
            })
            .collect();
        let mut reused = Vec::new();
        for batch in rows.chunks_mut(VISIBILITY_BATCH_SIZE) {
            visibility.filter_entry_chunk_reusing(batch, MAX_VISIBILITY_WORKERS, &mut reused);
        }
        assert!(reused.len() <= MAX_VISIBILITY_WORKERS - 1);
        assert_eq!(rows.iter().filter(|row| row.visible).count(), 700);
        // The scope belongs to this single enumeration; the next listing
        // must obtain fresh independent handles even if the original
        // ExplorerVisibility object itself remains alive.
        drop(reused);
        fs::write(root.join(".gitignore"), "*.txt\n!file-00001.txt\n").unwrap();
        let before = visibility_paths(&visibility, &directory, 1);
        let after = visibility_paths(&visibility, &directory, MAX_VISIBILITY_WORKERS);
        assert_eq!(after, before);
        assert_eq!(after.len(), 701);
        assert!(after
            .iter()
            .any(|(path, _)| path.ends_with("file-00001.txt")));
        assert!(!after
            .iter()
            .any(|(path, _)| path.ends_with("file-00003.txt")));
    }
    #[test]
    #[ignore = "per-directory Git worker handle reuse benchmark"]
    fn benchmark_reusing_git_worker_handles() {
        use std::time::Instant;
        let fixture = listing_fixture(6000);
        let root = dunce::canonicalize(fixture.path()).unwrap();
        let directory = root.join("one/two/three");
        fs::create_dir_all(&directory).unwrap();
        for row in fs::read_dir(&root).unwrap() {
            let row = row.unwrap();
            if row.file_type().unwrap().is_file() && row.file_name() != ".gitignore" {
                fs::rename(row.path(), directory.join(row.file_name())).unwrap();
            }
        }
        let options = ExplorerVisibilityOptions {
            show_ignored: false,
            show_hidden: true,
        };
        let mut rows: Vec<_> = fs::read_dir(&directory)
            .unwrap()
            .map(|entry| {
                let entry = entry.unwrap();
                let is_directory = entry.file_type().unwrap().is_dir();
                DirectoryVisibilityEntry {
                    entry,
                    is_directory,
                    visible: false,
                }
            })
            .collect();
        let visibility = ExplorerVisibility::new(&root, options);
        visibility.filter_entry_chunk(&mut rows, 1);
        let expected: Vec<_> = rows.iter().map(|row| row.visible).collect();
        for size in [128, 512, 1024] {
            let mut before = Vec::new();
            let mut after = Vec::new();
            for round in 0..7 {
                for optimized in if round % 2 == 0 {
                    [false, true]
                } else {
                    [true, false]
                } {
                    let visibility = ExplorerVisibility::new(&root, options);
                    let start = Instant::now();
                    let mut reused = Vec::new();
                    for batch in rows.chunks_mut(size) {
                        if optimized {
                            visibility.filter_entry_chunk_reusing(batch, 4, &mut reused);
                        } else {
                            visibility.filter_entry_chunk(batch, 4);
                        }
                    }
                    drop(reused);
                    let elapsed = start.elapsed();
                    assert_eq!(
                        rows.iter().map(|row| row.visible).collect::<Vec<_>>(),
                        expected
                    );
                    if optimized {
                        after.push(elapsed);
                    } else {
                        before.push(elapsed);
                    }
                }
            }
            before.sort();
            after.sort();
            let before = before[before.len() / 2].as_secs_f64() * 1000.0;
            let after = after[after.len() / 2].as_secs_f64() * 1000.0;
            println!("reuse git handles rows={} batch={size} before_ms={before:.3} after_ms={after:.3} speedup={:.3}x", rows.len(), before/after);
        }
    }
    #[test]
    #[ignore = "filesystem visibility worker reuse benchmark"]
    fn benchmark_directory_visibility_handle_reuse() {
        use std::time::Instant;
        let fixture = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(fixture.path()).unwrap();
        Repository::init(&root).unwrap();
        fs::write(root.join(".gitignore"), "*.tmp\n").unwrap();
        let directory = root.join("one/two/three");
        fs::create_dir_all(&directory).unwrap();
        for index in 0..6000 {
            let suffix = if index % 5 == 0 { "tmp" } else { "txt" };
            fs::write(
                directory.join(format!("item-{index:05}.{suffix}")),
                "fixture",
            )
            .unwrap();
        }
        for (show_ignored, show_hidden) in [(false, false), (false, true), (true, true)] {
            let options = ExplorerVisibilityOptions {
                show_ignored,
                show_hidden,
            };
            let expected =
                visibility_paths(&ExplorerVisibility::new(&root, options), &directory, 1);
            let mut before = Vec::new();
            let mut after = Vec::new();
            for round in 0..7 {
                for optimized in if round % 2 == 0 {
                    [false, true]
                } else {
                    [true, false]
                } {
                    let visibility = ExplorerVisibility::new(&root, options);
                    let mut actual = Vec::new();
                    let start = Instant::now();
                    if optimized {
                        visibility
                            .visit_visible_directory_entries_with_workers(
                                fs::read_dir(&directory).unwrap(),
                                4,
                                |entry, kind| actual.push((entry.path(), kind)),
                            )
                            .unwrap();
                    } else {
                        visibility
                            .visit_directory_before_handle_reuse(
                                fs::read_dir(&directory).unwrap(),
                                4,
                                |entry, kind| actual.push((entry.path(), kind)),
                            )
                            .unwrap();
                    }
                    let elapsed = start.elapsed();
                    actual.sort();
                    assert_eq!(actual, expected);
                    if optimized {
                        after.push(elapsed);
                    } else {
                        before.push(elapsed);
                    }
                }
            }
            before.sort();
            after.sort();
            let before = before[before.len() / 2].as_secs_f64() * 1000.0;
            let after = after[after.len() / 2].as_secs_f64() * 1000.0;
            println!("directory handle reuse entries=6000 show_ignored={show_ignored} show_hidden={show_hidden} before_ms={before:.3} after_ms={after:.3} speedup={:.3}x", before/after);
        }
    }
    #[test]
    #[ignore = "parallel git ignore benchmark"]
    fn benchmark_parallel_git_ignore_visibility() {
        use std::time::Instant;
        let fixture = listing_fixture(4000);
        let root = dunce::canonicalize(fixture.path()).unwrap();
        let directory = root.join("one/two/three");
        fs::create_dir_all(&directory).unwrap();
        for row in fs::read_dir(&root).unwrap() {
            let row = row.unwrap();
            if row.file_type().unwrap().is_file() && row.file_name() != ".gitignore" {
                fs::rename(row.path(), directory.join(row.file_name())).unwrap();
            }
        }
        let visibility = ExplorerVisibility::new(
            &root,
            ExplorerVisibilityOptions {
                show_ignored: false,
                show_hidden: true,
            },
        );
        assert!(visibility.independent_worker().is_some());
        let mut expected = Vec::new();
        let mut rows: Vec<_> = fs::read_dir(&directory)
            .unwrap()
            .map(|entry| {
                let entry = entry.unwrap();
                let is_directory = entry.file_type().unwrap().is_dir();
                DirectoryVisibilityEntry {
                    entry,
                    is_directory,
                    visible: false,
                }
            })
            .collect();
        visibility.filter_entry_chunk(&mut rows, 1);
        expected.extend(rows.iter().map(|row| row.visible));
        for workers in [1, 2, 4] {
            let mut times = Vec::new();
            for _ in 0..5 {
                let start = Instant::now();
                for batch in rows.chunks_mut(1024) {
                    visibility.filter_entry_chunk(batch, workers);
                }
                times.push(start.elapsed());
                assert_eq!(
                    rows.iter().map(|row| row.visible).collect::<Vec<_>>(),
                    expected
                );
            }
            times.sort();
            println!(
                "parallel ignore workers={workers} rows={} ms={:.3}",
                rows.len(),
                times[times.len() / 2].as_secs_f64() * 1000.0
            );
        }
    }
    #[test]
    #[ignore = "filesystem performance benchmark"]
    fn benchmark_gpui_shared_listing_primitives() {
        use std::time::{Duration, Instant};
        let root = listing_fixture(1600);
        let path = dunce::canonicalize(root.path()).unwrap();
        for show_ignored in [true, false] {
            let options = ExplorerVisibilityOptions {
                show_ignored,
                show_hidden: false,
            };
            let expected = collect_listing(&path, Path::new(""), options, false);
            assert_eq!(
                expected,
                collect_listing(&path, Path::new(""), options, true)
            );
            let mut old = Vec::new();
            let mut new = Vec::new();
            for index in 0..7 {
                for optimized in if index % 2 == 0 {
                    [false, true]
                } else {
                    [true, false]
                } {
                    let started = Instant::now();
                    let rows = collect_listing(&path, Path::new(""), options, optimized);
                    let elapsed = started.elapsed();
                    assert_eq!(rows, expected);
                    if optimized {
                        new.push(elapsed);
                    } else {
                        old.push(elapsed);
                    }
                }
            }
            fn median(values: &mut [Duration]) -> f64 {
                values.sort();
                values[values.len() / 2].as_secs_f64() * 1000.0
            }
            let old = median(&mut old);
            let new = median(&mut new);
            println!("GPUI listing show_ignored={show_ignored} rows={} old_ms={old:.3} new_ms={new:.3} speedup={:.2}x", expected.len(), old / new);
        }
    }

    #[test]
    fn gitignore_toggle_shows_and_hides_nested_ignored_entries() {
        let root = tempfile::tempdir().unwrap();
        Repository::init(root.path()).unwrap();
        fs::write(root.path().join(".gitignore"), "ignored/\n*.tmp\n").unwrap();
        fs::create_dir(root.path().join("ignored")).unwrap();
        fs::write(root.path().join("note.tmp"), "ignored").unwrap();
        fs::write(root.path().join("keep.txt"), "visible").unwrap();
        let hidden = ExplorerVisibility::new(root.path(), ExplorerVisibilityOptions::default());
        assert!(!hidden.includes(&root.path().join("ignored"), true));
        assert!(!hidden.includes(&root.path().join("note.tmp"), false));
        assert!(hidden.includes(&root.path().join("keep.txt"), false));
        let show_all = ExplorerVisibility::new(
            root.path(),
            ExplorerVisibilityOptions {
                show_ignored: true,
                show_hidden: true,
            },
        );
        assert!(show_all.includes(&root.path().join("ignored"), true));
        assert!(show_all.includes(&root.path().join("note.tmp"), false));
        assert!(!show_all.includes(&root.path().join(".git"), true));
    }
}
