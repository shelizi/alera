//! Bounded, query-independent filename directory snapshots. Every lookup
//! opens the directory through the same pinned no-follow workspace root.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use super::filename_cursor::{validate_directory_entries, DirectoryScan};
use cap_std::fs::Dir;

use super::{
    collect_workspace_directory_entries_from_dir, open_workspace_directory_from_root,
    WorkspaceDirectoryEntry, WorkspaceDirectoryView, WorkspaceFileError, WorkspaceFileRoot,
};

const MAX_DIRECTORIES: usize = 512;
const MAX_BYTES: usize = 16 * 1024 * 1024;
// Seed a stable resident segment, leaving at least a quarter of both
// budgets for new directories. A sequential scan must not evict residents.
const RESIDENT_DIRECTORIES: usize = MAX_DIRECTORIES * 3 / 4;
const RESIDENT_BYTES: usize = MAX_BYTES * 3 / 4;
const TTL: Duration = Duration::from_secs(20);

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
struct Key {
    root: PathBuf,
    relative: String,
    hidden: bool,
}

impl Key {
    fn path(&self) -> PathBuf {
        self.root.join(&self.relative)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(C)]
struct DirectoryIdentity {
    volume: u64,
    file: [u8; 16],
}

// Keep only the identity value. Retaining a cloned directory handle can
// prevent rename/delete on Windows, even when the search is idle.
#[cfg(windows)]
fn directory_identity(directory: &Dir) -> Option<DirectoryIdentity> {
    use std::os::windows::io::AsRawHandle;
    #[link(name = "kernel32")]
    extern "system" {
        fn GetFileInformationByHandleEx(
            handle: *mut std::ffi::c_void,
            class: i32,
            information: *mut std::ffi::c_void,
            size: u32,
        ) -> i32;
    }
    let file = directory.try_clone().ok()?.into_std_file();
    let mut identity = DirectoryIdentity {
        volume: 0,
        file: [0; 16],
    };
    // SAFETY: FILE_ID_INFO consists of a u64 volume serial number and a
    // 16-byte file ID. Both the handle and aligned output live across the call.
    let ok = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            18, // FileIdInfo
            (&mut identity as *mut DirectoryIdentity).cast(),
            std::mem::size_of::<DirectoryIdentity>() as u32,
        )
    };
    if ok == 0 || identity.file == [0; 16] {
        None
    } else {
        Some(identity)
    }
}

#[cfg(unix)]
fn directory_identity(directory: &Dir) -> Option<DirectoryIdentity> {
    use std::os::unix::fs::MetadataExt;
    let metadata = directory
        .try_clone()
        .ok()?
        .into_std_file()
        .metadata()
        .ok()?;
    Some(DirectoryIdentity {
        volume: metadata.dev(),
        file: u128::from(metadata.ino()).to_le_bytes(),
    })
}

#[cfg(not(any(windows, unix)))]
fn directory_identity(_directory: &Dir) -> Option<DirectoryIdentity> {
    None
}

struct Stamp {
    identity: DirectoryIdentity,
    modified: SystemTime,
}

fn modified(directory: &Dir) -> Option<SystemTime> {
    Some(directory.metadata(".").ok()?.modified().ok()?.into_std())
}

impl Stamp {
    fn read(directory: &Dir) -> Option<Self> {
        Some(Self {
            identity: directory_identity(directory)?,
            modified: modified(directory)?,
        })
    }

    fn matches(&self, other: &Self) -> bool {
        self.identity == other.identity && self.modified == other.modified
    }
}

struct IndexedDirectory {
    rows: Box<[WorkspaceDirectoryEntry]>,
    normalized: Box<[Option<Box<str>>]>,
    cost: usize,
}

impl IndexedDirectory {
    fn new(relative: &str, rows: Vec<WorkspaceDirectoryEntry>) -> Result<Self, WorkspaceFileError> {
        validate_directory_entries(relative, &rows)?;
        let normalized: Box<[_]> = rows
            .iter()
            .map(|entry| {
                if entry.name.is_ascii() && !entry.name.bytes().any(|b| b.is_ascii_uppercase()) {
                    None
                } else {
                    let lower = entry.name.to_lowercase();
                    (lower != entry.name).then(|| lower.into_boxed_str())
                }
            })
            .collect();
        let cost = rows
            .iter()
            .zip(normalized.iter())
            .map(|(entry, folded)| {
                std::mem::size_of::<WorkspaceDirectoryEntry>()
                    + std::mem::size_of::<Option<Box<str>>>()
                    + entry.name.capacity()
                    + entry.relative_path.capacity()
                    + folded.as_ref().map_or(0, |name| name.len())
                    + 32
            })
            .sum();
        Ok(Self {
            rows: rows.into_boxed_slice(),
            normalized,
            cost,
        })
    }

    fn select(
        &self,
        query: &str,
        mut verify: impl FnMut(&mut WorkspaceDirectoryEntry) -> bool,
    ) -> Option<DirectoryScan> {
        let mut scan = DirectoryScan::empty(self.rows.len());
        for (entry, folded) in self.rows.iter().zip(self.normalized.iter()) {
            if entry.is_directory {
                scan.children.push(entry.relative_path.clone());
            }
            if folded.as_deref().unwrap_or(&entry.name).contains(query) {
                let mut matched = entry.clone();
                if !verify(&mut matched) {
                    return None;
                }
                scan.matches.push(matched);
            }
        }
        Some(scan)
    }
}

struct Snapshot {
    stamp: Stamp,
    entries: Arc<IndexedDirectory>,
    created: Instant,
    last_use: u64,
    cost: usize,
    resident: bool,
}

#[derive(Default)]
struct State {
    entries: HashMap<Key, Snapshot>,
    bytes: usize,
    resident_count: usize,
    resident_bytes: usize,
    next_expiry: Option<Instant>,
    epoch: u64,
    clock: u64,
}

impl State {
    fn remove(&mut self, key: &Key) {
        if let Some(old) = self.entries.remove(key) {
            self.bytes -= old.cost;
            if old.resident {
                self.resident_count -= 1;
                self.resident_bytes -= old.cost;
            }
        }
    }

    fn recount(&mut self) {
        self.bytes = 0;
        self.resident_count = 0;
        self.resident_bytes = 0;
        self.next_expiry = None;
        for entry in self.entries.values() {
            self.bytes += entry.cost;
            let expiry = entry.created + TTL;
            self.next_expiry = Some(self.next_expiry.map_or(expiry, |old| old.min(expiry)));
            if entry.resident {
                self.resident_count += 1;
                self.resident_bytes += entry.cost;
            }
        }
    }

    fn expire(&mut self) {
        if self
            .next_expiry
            .is_none_or(|expiry| Instant::now() < expiry)
        {
            return;
        }
        self.entries
            .retain(|_, entry| entry.created.elapsed() < TTL);
        self.recount();
    }

    fn resident_fits(&self, cost: usize) -> bool {
        self.resident_count < RESIDENT_DIRECTORIES
            && cost <= RESIDENT_BYTES.saturating_sub(self.resident_bytes)
    }

    fn promote(&mut self, key: &Key, cost: usize) {
        if cost > RESIDENT_BYTES {
            return;
        }
        while !self.resident_fits(cost) {
            let Some((_, entry)) = self
                .entries
                .iter_mut()
                .filter(|(_, entry)| entry.resident)
                .min_by_key(|(_, entry)| entry.last_use)
            else {
                return;
            };
            entry.resident = false;
            self.resident_count -= 1;
            self.resident_bytes -= entry.cost;
        }
        if let Some(entry) = self.entries.get_mut(key) {
            entry.resident = true;
            self.resident_count += 1;
            self.resident_bytes += entry.cost;
        }
    }

    fn invalidate(&mut self, mut affected: impl FnMut(&Key) -> bool) {
        // Advance even if no snapshot is retained yet: an in-flight scan
        // must not repopulate this cache after an observed change.
        self.epoch = self.epoch.wrapping_add(1);
        self.entries.retain(|key, _| !affected(key));
        self.recount();
    }

    fn lookup(&mut self, key: &Key, stamp: &Stamp) -> Option<Arc<IndexedDirectory>> {
        let valid = self
            .entries
            .get(key)
            .is_some_and(|entry| entry.created.elapsed() < TTL && entry.stamp.matches(stamp));
        if !valid {
            self.remove(key);
            return None;
        }
        self.clock = self.clock.wrapping_add(1);
        let entry = self.entries.get_mut(key)?;
        entry.last_use = self.clock;
        let rows = Arc::clone(&entry.entries);
        let cost = entry.cost;
        let resident = entry.resident;
        if !resident {
            self.promote(key, cost);
        }
        Some(rows)
    }

    fn insert(&mut self, key: Key, stamp: Stamp, rows: Arc<IndexedDirectory>, epoch: u64) {
        if epoch != self.epoch {
            return;
        }
        let cost = key.root.as_os_str().len() + key.relative.len() + 512 + rows.cost;
        if cost > MAX_BYTES {
            return;
        }
        self.remove(&key);
        if !self.resident_fits(cost)
            || self.entries.len() >= MAX_DIRECTORIES
            || self.bytes + cost > MAX_BYTES
        {
            self.expire();
        }
        // Reject a large one-off snapshot if admitting it would displace
        // residents. It can still be searched directly without caching.
        if cost > MAX_BYTES.saturating_sub(self.resident_bytes) {
            return;
        }
        let resident = self.resident_fits(cost);
        while self.entries.len() >= MAX_DIRECTORIES || self.bytes + cost > MAX_BYTES {
            let Some(oldest) = self
                .entries
                .iter()
                .filter(|(_, entry)| !entry.resident)
                .min_by_key(|(_, entry)| entry.last_use)
                .map(|(key, _)| key.clone())
            else {
                return;
            };
            self.remove(&oldest);
        }
        self.clock = self.clock.wrapping_add(1);
        let created = Instant::now();
        let expiry = created + TTL;
        self.next_expiry = Some(self.next_expiry.map_or(expiry, |old| old.min(expiry)));
        self.bytes += cost;
        if resident {
            self.resident_count += 1;
            self.resident_bytes += cost;
        }
        self.entries.insert(
            key,
            Snapshot {
                stamp,
                entries: rows,
                created,
                last_use: self.clock,
                cost,
                resident,
            },
        );
    }
}

/// Host-owned cache, shared by searches but not persisted. Each snapshot
/// has a fixed 20-second lifetime and a directory identity value. The
/// memory budget is an accounting bound, not an allocator measurement.
/// A stable resident segment plus rolling admission avoids the repeated
/// sequential-scan thrash of a single global LRU.
#[derive(Default)]
pub struct WorkspaceFilenameSnapshotCache {
    state: Mutex<State>,
}

impl WorkspaceFilenameSnapshotCache {
    /// Invalidate the changed entry's parent listing and cached descendants.
    /// Absolute paths can intersect multiple registered workspace roots.
    pub fn invalidate_path(&self, path: &Path) {
        if let Ok(mut state) = self.state.lock() {
            let parent = path.parent();
            state.invalidate(|key| {
                let directory = key.path();
                parent == Some(directory.as_path()) || directory.starts_with(path)
            });
        }
    }

    /// Watcher loss/overflow or a bulk mutation without precise paths.
    pub fn invalidate_root(&self, root: &Path) {
        if let Ok(mut state) = self.state.lock() {
            state.invalidate(|key| {
                let directory = key.path();
                directory.starts_with(root) || root.starts_with(&directory)
            });
        }
    }

    pub(super) fn read(
        &self,
        root: &WorkspaceFileRoot,
        relative: &str,
        hidden: bool,
        query: &str,
    ) -> Result<(DirectoryScan, bool), WorkspaceFileError> {
        self.read_with_policy(root, relative, hidden, query, false)
    }

    pub(super) fn read_fresh(
        &self,
        root: &WorkspaceFileRoot,
        relative: &str,
        hidden: bool,
        query: &str,
    ) -> Result<(DirectoryScan, bool), WorkspaceFileError> {
        self.read_with_policy(root, relative, hidden, query, true)
    }

    fn read_with_policy(
        &self,
        root: &WorkspaceFileRoot,
        relative: &str,
        hidden: bool,
        query: &str,
        bypass: bool,
    ) -> Result<(DirectoryScan, bool), WorkspaceFileError> {
        let directory = open_workspace_directory_from_root(root, relative)?;
        let key = Key {
            root: root.canonical_path().to_owned(),
            relative: relative.into(),
            hidden,
        };
        let stamp = Stamp::read(&directory);
        let (epoch, cached) = if let Ok(mut state) = self.state.lock() {
            let cached = if bypass {
                state.remove(&key);
                None
            } else {
                stamp.as_ref().and_then(|stamp| state.lookup(&key, stamp))
            };
            (Some(state.epoch), cached)
        } else {
            (None, None)
        };

        if let (Some(stamp), Some(cached)) = (&stamp, cached) {
            let scan = cached.select(query, |entry| refresh_metadata(&directory, entry));
            if modified(&directory) == Some(stamp.modified)
                && self
                    .state
                    .lock()
                    .ok()
                    .is_some_and(|state| Some(state.epoch) == epoch)
            {
                if let Some(scan) = scan {
                    return Ok((scan, true));
                }
            }
            if let Ok(mut state) = self.state.lock() {
                state.remove(&key);
            }
        }

        let before = Stamp::read(&directory);
        let epoch = self.state.lock().ok().map(|state| state.epoch);
        let rows = collect_workspace_directory_entries_from_dir(
            &directory,
            relative,
            hidden,
            &WorkspaceDirectoryView::default(),
        )?;
        let indexed = Arc::new(IndexedDirectory::new(relative, rows)?);
        let scan = indexed
            .select(query, |_| true)
            .expect("unconditional selection");
        if let (Some(stamp), Some(epoch)) = (before, epoch) {
            if modified(&directory) == Some(stamp.modified) {
                if let Ok(mut state) = self.state.lock() {
                    state.insert(key, stamp, indexed, epoch);
                }
            }
        }
        Ok((scan, false))
    }
}

fn refresh_metadata(directory: &Dir, entry: &mut WorkspaceDirectoryEntry) -> bool {
    let Ok(metadata) = directory.symlink_metadata(&entry.name) else {
        return false;
    };
    let kind = metadata.file_type();
    if kind.is_symlink()
        || (entry.is_directory && !kind.is_dir())
        || (!entry.is_directory && !kind.is_file())
    {
        return false;
    }
    entry.size_bytes = if entry.is_directory {
        0
    } else {
        metadata.len()
    };
    entry.modified_at_ms = metadata
        .modified()
        .ok()
        .and_then(|time| time.into_std().duration_since(std::time::UNIX_EPOCH).ok())
        .and_then(|duration| u64::try_from(duration.as_millis()).ok());
    true
}

#[cfg(test)]
mod tests {
    use super::super::open_workspace_file_root;
    use super::*;
    use std::fs;

    fn empty_index() -> Arc<IndexedDirectory> {
        Arc::new(IndexedDirectory::new("", Vec::new()).unwrap())
    }

    #[test]
    fn filename_snapshot_cache_refreshes_matches_and_visibility() {
        let temp = tempfile::tempdir().unwrap();
        fs::write(temp.path().join("needle.txt"), b"a").unwrap();
        fs::write(temp.path().join(".needle.txt"), b"hidden").unwrap();
        let root = open_workspace_file_root(temp.path().to_str().unwrap()).unwrap();
        let cache = WorkspaceFilenameSnapshotCache::default();
        let (first, hit) = cache.read(&root, "", false, "needle").unwrap();
        assert!(!hit);
        assert_eq!(first.scanned_entries, 1);
        assert_eq!(first.matches.len(), 1);
        assert_eq!(first.matches[0].size_bytes, 1);
        fs::write(temp.path().join("needle.txt"), b"updated").unwrap();
        let (next, hit) = cache.read(&root, "", false, "needle").unwrap();
        assert!(hit);
        assert_eq!(next.matches[0].size_bytes, 7);
        let (hidden, hit) = cache.read(&root, "", true, "needle").unwrap();
        assert!(!hit);
        assert_eq!(hidden.matches.len(), 2);
        assert!(cache.read(&root, "", true, "different").unwrap().1);
    }

    #[test]
    fn filename_snapshot_cache_path_invalidation_preserves_siblings() {
        let temp = tempfile::tempdir().unwrap();
        for name in ["a", "b"] {
            fs::create_dir(temp.path().join(name)).unwrap();
            fs::write(temp.path().join(name).join("needle.txt"), b"abc").unwrap();
        }
        let root = open_workspace_file_root(temp.path().to_str().unwrap()).unwrap();
        let cache = WorkspaceFilenameSnapshotCache::default();
        for relative in ["", "a", "b"] {
            assert!(!cache.read(&root, relative, false, "needle").unwrap().1);
        }
        fs::write(temp.path().join("a/new.txt"), b"new").unwrap();
        cache.invalidate_path(&root.canonical_path().join("a/new.txt"));
        let (rows, hit) = cache.read(&root, "a", false, "new").unwrap();
        assert!(!hit);
        assert!(rows.matches.iter().any(|entry| entry.name == "new.txt"));
        assert!(cache.read(&root, "b", false, "needle").unwrap().1);
        assert!(cache.read(&root, "", false, "needle").unwrap().1);
        cache.invalidate_root(root.canonical_path());
        assert!(!cache.read(&root, "b", false, "needle").unwrap().1);
    }

    #[test]
    fn filename_snapshot_cache_expiry_and_epoch_cannot_revive_old_scan() {
        let temp = tempfile::tempdir().unwrap();
        let root = open_workspace_file_root(temp.path().to_str().unwrap()).unwrap();
        let cache = WorkspaceFilenameSnapshotCache::default();
        cache.read(&root, "", false, "needle").unwrap();
        let key = Key {
            root: root.canonical_path().to_owned(),
            relative: String::new(),
            hidden: false,
        };
        let directory = open_workspace_directory_from_root(&root, "").unwrap();
        {
            let mut state = cache.state.lock().unwrap();
            state.entries.get_mut(&key).unwrap().created = Instant::now() - TTL;
        }
        assert!(!cache.read(&root, "", false, "needle").unwrap().1);
        let epoch = cache.state.lock().unwrap().epoch;
        cache.invalidate_root(root.canonical_path());
        let mut state = cache.state.lock().unwrap();
        state.insert(key, Stamp::read(&directory).unwrap(), empty_index(), epoch);
        assert!(state.entries.is_empty());
        assert_eq!(state.bytes, 0);
    }

    #[test]
    fn filename_snapshot_cache_real_search_benchmark() {
        use super::super::WorkspaceFilenameSearchCursor;
        let temp = tempfile::tempdir().unwrap();
        for i in 0..48 {
            let dir = temp.path().join(format!("dir{i:02}"));
            fs::create_dir(&dir).unwrap();
            for j in 0..22 {
                fs::write(dir.join(format!("ordinary-{j:02}.txt")), b"abc").unwrap();
            }
            fs::write(dir.join("alpha.txt"), b"a").unwrap();
            fs::write(dir.join("beta.txt"), b"b").unwrap();
        }
        let cache = Arc::new(WorkspaceFilenameSnapshotCache::default());
        let run = |query: &str, fresh: bool| {
            let root = open_workspace_file_root(temp.path().to_str().unwrap()).unwrap();
            let mut cursor = WorkspaceFilenameSearchCursor::new(root, query, false).unwrap();
            cursor = if fresh {
                cursor.with_fresh_snapshot_cache(Arc::clone(&cache))
            } else {
                cursor.with_snapshot_cache(Arc::clone(&cache))
            };
            let started = Instant::now();
            let mut count = 0;
            let mut pages = 0;
            loop {
                let page = cursor.next_page(50).unwrap();
                pages += 1;
                count += page.entries.len();
                if !page.has_more {
                    return (
                        count,
                        page.scanned_directories - page.cached_directories,
                        started.elapsed().as_millis(),
                        pages,
                    );
                }
            }
        };
        let cold = run("alpha", false);
        let warm = run("beta", false);
        assert_eq!((cold.0, cold.1), (48, 49));
        assert_eq!((warm.0, warm.1), (48, 0));
        let changed = temp.path().join("dir00/beta-added.txt");
        fs::write(&changed, b"added").unwrap();
        cache.invalidate_path(&dunce::canonicalize(&changed).unwrap());
        let incremental = run("beta", false);
        assert_eq!((incremental.0, incremental.1), (49, 1));
        let fresh = run("beta", true);
        assert_eq!((fresh.0, fresh.1), (49, 49));
        let after = run("alpha", false);
        assert_eq!((after.0, after.1), (48, 0));
        println!("FILENAME_CACHE_BENCH cold={cold:?} warm={warm:?} incremental={incremental:?} fresh={fresh:?} after={after:?}");
    }

    #[test]
    fn filename_snapshot_cache_lru_budget_is_bounded() {
        let temp = tempfile::tempdir().unwrap();
        let root = open_workspace_file_root(temp.path().to_str().unwrap()).unwrap();
        let directory = open_workspace_directory_from_root(&root, "").unwrap();
        let mut state = State::default();
        let key = |i| Key {
            root: root.canonical_path().to_owned(),
            relative: format!("dir{i}"),
            hidden: false,
        };
        for i in 0..MAX_DIRECTORIES {
            state.insert(key(i), Stamp::read(&directory).unwrap(), empty_index(), 0);
        }
        assert!(state
            .lookup(&key(0), &Stamp::read(&directory).unwrap())
            .is_some());
        state.insert(
            key(MAX_DIRECTORIES),
            Stamp::read(&directory).unwrap(),
            empty_index(),
            0,
        );
        assert!(state.entries.contains_key(&key(0)));
        assert!(state.entries.contains_key(&key(1)));
        assert!(!state.entries.contains_key(&key(RESIDENT_DIRECTORIES)));
        assert_eq!(state.entries.len(), MAX_DIRECTORIES);
        assert!(state.bytes <= MAX_BYTES);
        // A reused rolling entry can replace an old resident, without
        // exceeding either accounting budget.
        let hot = key(RESIDENT_DIRECTORIES + 1);
        assert!(state
            .lookup(&hot, &Stamp::read(&directory).unwrap())
            .is_some());
        assert!(state.entries[&hot].resident);
        assert!(!state.entries[&key(1)].resident);
        state.insert(
            key(MAX_DIRECTORIES + 1),
            Stamp::read(&directory).unwrap(),
            empty_index(),
            0,
        );
        assert!(state.entries.contains_key(&hot));
        assert!(!state.entries.contains_key(&key(1)));
        assert_eq!(state.resident_count, RESIDENT_DIRECTORIES);
        assert_eq!(state.entries.len(), MAX_DIRECTORIES);
        assert_eq!(
            state.bytes,
            state
                .entries
                .values()
                .map(|entry| entry.cost)
                .sum::<usize>()
        );
        assert!(state.resident_bytes <= RESIDENT_BYTES);
        assert!(state.bytes <= MAX_BYTES);
    }

    #[test]
    fn filename_snapshot_cache_large_workspace_retains_hits_across_full_scans() {
        use super::super::WorkspaceFilenameSearchCursor;
        const CHILDREN: usize = 640;
        let temp = tempfile::tempdir().unwrap();
        for i in 0..CHILDREN {
            let dir = temp.path().join(format!("dir{i:04}"));
            fs::create_dir(&dir).unwrap();
            fs::write(dir.join("alpha.txt"), b"a").unwrap();
            fs::write(dir.join("beta.txt"), b"b").unwrap();
        }
        // Reference the previous single-LRU admission policy on precisely
        // the same stable directory order, independent of disk timing.
        let mut old = std::collections::VecDeque::new();
        let mut old_warm_hits = 0;
        for round in 0..2 {
            for i in 0..=CHILDREN {
                if let Some(pos) = old.iter().position(|key| *key == i) {
                    old.remove(pos);
                    if round == 1 {
                        old_warm_hits += 1;
                    }
                } else if old.len() == MAX_DIRECTORIES {
                    old.pop_front();
                }
                old.push_back(i);
            }
        }
        assert_eq!(old_warm_hits, 0);
        let cache = Arc::new(WorkspaceFilenameSnapshotCache::default());
        let run = |query: &str| {
            let root = open_workspace_file_root(temp.path().to_str().unwrap()).unwrap();
            let mut cursor = WorkspaceFilenameSearchCursor::new(root, query, false)
                .unwrap()
                .with_snapshot_cache(Arc::clone(&cache));
            let started = Instant::now();
            let mut count = 0;
            loop {
                let page = cursor.next_page(50).unwrap();
                count += page.entries.len();
                if !page.has_more {
                    return (
                        count,
                        page.scanned_directories,
                        page.cached_directories,
                        started.elapsed().as_millis(),
                    );
                }
            }
        };
        let cold = run("alpha");
        let warm = run("beta");
        assert_eq!((cold.0, cold.1, cold.2), (CHILDREN, CHILDREN as u64 + 1, 0));
        assert_eq!((warm.0, warm.1), (CHILDREN, CHILDREN as u64 + 1));
        assert_eq!(warm.2, RESIDENT_DIRECTORIES as u64);
        let state = cache.state.lock().unwrap();
        assert_eq!(state.entries.len(), MAX_DIRECTORIES);
        assert!(state.bytes <= MAX_BYTES);
        assert!(state.resident_bytes <= RESIDENT_BYTES);
        println!("FILENAME_LARGE_CACHE_BENCH old_warm_hits={old_warm_hits} cold={cold:?} warm={warm:?} retained_bytes={}", state.bytes);
    }

    #[test]
    fn filename_snapshot_cache_indexed_selection_preserves_unicode_and_order() {
        let rows: Vec<_> = [
            "alpha.txt",
            "ALPHA.TXT",
            "Álpha",
            "İtem",
            "ΟΣ",
            "資料夾",
            "other",
        ]
        .into_iter()
        .enumerate()
        .map(|(index, name)| WorkspaceDirectoryEntry {
            name: name.into(),
            relative_path: name.into(),
            is_directory: index >= 5,
            size_bytes: index as u64,
            modified_at_ms: Some(123),
        })
        .collect();
        let indexed = IndexedDirectory::new("", rows.clone()).unwrap();
        for query in ["ALPHA", "Á", "İ", "Σ", "資料", "missing", ""] {
            let query = query.to_lowercase();
            let expected = rows
                .iter()
                .filter(|row| row.name.to_lowercase().contains(&query))
                .cloned()
                .collect::<Vec<_>>();
            let mut verified = 0;
            let scan = indexed
                .select(&query, |_| {
                    verified += 1;
                    true
                })
                .unwrap();
            assert_eq!(scan.matches, expected);
            assert_eq!(scan.scanned_entries, rows.len());
            assert_eq!(verified, expected.len());
            assert_eq!(scan.children, vec!["資料夾", "other"]);
        }
        assert!(indexed.select("alpha", |_| false).is_none());
        let mut invalid = rows;
        invalid.push(invalid[0].clone());
        assert!(IndexedDirectory::new("", invalid).is_err());
    }

    #[test]
    fn filename_snapshot_cache_large_directory_selects_only_matches() {
        let temp = tempfile::tempdir().unwrap();
        const FILES: usize = 2400;
        for i in 0..FILES {
            fs::write(temp.path().join(format!("Ordinary-{i:04}.TXT")), b"x").unwrap();
        }
        for name in ["Needle-A.txt", "Needle-B.txt"] {
            fs::write(temp.path().join(name), b"match").unwrap();
        }
        let root = open_workspace_file_root(temp.path().to_str().unwrap()).unwrap();
        let cache = WorkspaceFilenameSnapshotCache::default();
        let (cold, hit) = cache.read(&root, "", false, "ordinary").unwrap();
        assert!(!hit);
        assert_eq!(cold.matches.len(), FILES);
        let (warm, hit) = cache.read(&root, "", false, "needle").unwrap();
        assert!(hit);
        assert_eq!(warm.scanned_entries, FILES + 2);
        assert_eq!(warm.matches.len(), 2);
        assert!(warm.children.is_empty());
        let key = Key {
            root: root.canonical_path().to_owned(),
            relative: String::new(),
            hidden: false,
        };
        let index = Arc::clone(&cache.state.lock().unwrap().entries[&key].entries);
        // Compare the previous hot path's clone-all and double lower-case
        // matching to the new immutable index, excluding filesystem I/O.
        let runs = 60;
        let started = Instant::now();
        for _ in 0..runs {
            let rows = index.rows.to_vec();
            let mut count = 0;
            for row in &rows {
                if row.name.to_lowercase().contains("needle") {
                    count += 1;
                }
            }
            let actual = rows
                .into_iter()
                .filter(|row| row.name.to_lowercase().contains("needle"))
                .collect::<Vec<_>>();
            assert_eq!(count, 2);
            assert_eq!(std::hint::black_box(actual).len(), 2);
        }
        let old_us = started.elapsed().as_micros();
        let started = Instant::now();
        for _ in 0..runs {
            let actual = index.select("needle", |_| true).unwrap();
            assert_eq!(std::hint::black_box(actual).matches.len(), 2);
        }
        let new_us = started.elapsed().as_micros();
        println!("FILENAME_INDEX_BENCH rows={} selected={} repetitions={runs} old_us={old_us} new_us={new_us} indexed_bytes={}", warm.scanned_entries, warm.matches.len(), index.cost);
    }

    #[test]
    fn filename_snapshot_cache_rejects_replaced_directory_identity() {
        let temp = tempfile::tempdir().unwrap();
        let child = temp.path().join("child");
        fs::create_dir(&child).unwrap();
        fs::write(child.join("old.txt"), b"old").unwrap();
        let root = open_workspace_file_root(temp.path().to_str().unwrap()).unwrap();
        let cache = WorkspaceFilenameSnapshotCache::default();
        assert!(!cache.read(&root, "child", false, "old").unwrap().1);
        assert!(cache.read(&root, "child", false, "old").unwrap().1);
        fs::rename(&child, temp.path().join("moved")).unwrap();
        fs::create_dir(&child).unwrap();
        fs::write(child.join("new.txt"), b"new").unwrap();
        // Even if the filesystem reports the same modification time,
        // identity alone must reject the previous directory snapshot.
        let replacement =
            Stamp::read(&open_workspace_directory_from_root(&root, "child").unwrap()).unwrap();
        let key = Key {
            root: root.canonical_path().to_owned(),
            relative: "child".into(),
            hidden: false,
        };
        {
            let mut state = cache.state.lock().unwrap();
            let old = state.entries.get_mut(&key).unwrap();
            assert!(old.stamp.identity != replacement.identity);
            old.stamp.modified = replacement.modified;
        }
        let (rows, hit) = cache.read(&root, "child", false, "new").unwrap();
        assert!(!hit);
        assert_eq!(rows.scanned_entries, 1);
        assert_eq!(rows.matches.len(), 1);
        assert_eq!(rows.matches[0].name, "new.txt");
        fs::remove_dir_all(&child).unwrap();
        assert!(cache.read(&root, "child", false, "new").is_err());
    }
}
