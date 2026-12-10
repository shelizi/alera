//! Bounded, query-independent filename directory snapshots. Every lookup
//! opens the directory through the same pinned no-follow workspace root.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use cap_std::fs::Dir;
use same_file::Handle;

use super::{
    collect_workspace_directory_entries_from_dir, open_workspace_directory_from_root,
    WorkspaceDirectoryEntry, WorkspaceDirectoryView, WorkspaceFileError, WorkspaceFileRoot,
};

const MAX_DIRECTORIES: usize = 512;
const MAX_BYTES: usize = 16 * 1024 * 1024;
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

struct Stamp {
    identity: Handle,
    modified: SystemTime,
}

fn modified(directory: &Dir) -> Option<SystemTime> {
    Some(directory.metadata(".").ok()?.modified().ok()?.into_std())
}

impl Stamp {
    fn read(directory: &Dir) -> Option<Self> {
        Some(Self {
            identity: Handle::from_file(directory.try_clone().ok()?.into_std_file()).ok()?,
            modified: modified(directory)?,
        })
    }

    fn matches(&self, other: &Self) -> bool {
        self.identity == other.identity && self.modified == other.modified
    }
}

struct Snapshot {
    stamp: Stamp,
    entries: Arc<[WorkspaceDirectoryEntry]>,
    created: Instant,
    last_use: u64,
    cost: usize,
}

#[derive(Default)]
struct State {
    entries: HashMap<Key, Snapshot>,
    bytes: usize,
    epoch: u64,
    clock: u64,
}

impl State {
    fn remove(&mut self, key: &Key) {
        if let Some(old) = self.entries.remove(key) {
            self.bytes -= old.cost;
        }
    }

    fn invalidate(&mut self, mut affected: impl FnMut(&Key) -> bool) {
        // Advance even if no snapshot is retained yet: an in-flight scan
        // must not repopulate this cache after an observed change.
        self.epoch = self.epoch.wrapping_add(1);
        self.entries.retain(|key, _| !affected(key));
        self.bytes = self.entries.values().map(|entry| entry.cost).sum();
    }

    fn lookup(&mut self, key: &Key, stamp: &Stamp) -> Option<Arc<[WorkspaceDirectoryEntry]>> {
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
        Some(Arc::clone(&entry.entries))
    }

    fn insert(&mut self, key: Key, stamp: Stamp, rows: &[WorkspaceDirectoryEntry], epoch: u64) {
        if epoch != self.epoch {
            return;
        }
        let cost = key.root.as_os_str().len()
            + key.relative.len()
            + 512
            + rows
                .iter()
                .map(|entry| {
                    std::mem::size_of::<WorkspaceDirectoryEntry>()
                        + entry.name.len()
                        + entry.relative_path.len()
                        + 32
                })
                .sum::<usize>();
        if cost > MAX_BYTES {
            return;
        }
        self.remove(&key);
        while self.entries.len() >= MAX_DIRECTORIES || self.bytes + cost > MAX_BYTES {
            let Some(oldest) = self
                .entries
                .iter()
                .min_by_key(|(_, entry)| entry.last_use)
                .map(|(key, _)| key.clone())
            else {
                break;
            };
            self.remove(&oldest);
        }
        self.clock = self.clock.wrapping_add(1);
        self.bytes += cost;
        self.entries.insert(
            key,
            Snapshot {
                stamp,
                entries: Arc::from(rows),
                created: Instant::now(),
                last_use: self.clock,
                cost,
            },
        );
    }
}

/// Host-owned cache, shared by searches but not persisted. Each snapshot
/// has a fixed 20-second lifetime and one directory identity handle. The
/// memory budget is an accounting bound, not an allocator measurement.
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
    ) -> Result<(Vec<WorkspaceDirectoryEntry>, bool), WorkspaceFileError> {
        self.read_with_policy(root, relative, hidden, query, false)
    }

    pub(super) fn read_fresh(
        &self,
        root: &WorkspaceFileRoot,
        relative: &str,
        hidden: bool,
        query: &str,
    ) -> Result<(Vec<WorkspaceDirectoryEntry>, bool), WorkspaceFileError> {
        self.read_with_policy(root, relative, hidden, query, true)
    }

    fn read_with_policy(
        &self,
        root: &WorkspaceFileRoot,
        relative: &str,
        hidden: bool,
        query: &str,
        bypass: bool,
    ) -> Result<(Vec<WorkspaceDirectoryEntry>, bool), WorkspaceFileError> {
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
            let mut rows = cached.to_vec();
            // Nonmatching file metadata is never published. Refresh each
            // match from the pinned directory, including pure content edits
            // that do not update the directory's modification time.
            let valid = rows
                .iter_mut()
                .filter(|entry| entry.name.to_lowercase().contains(query))
                .all(|entry| refresh_metadata(&directory, entry));
            if valid
                && modified(&directory) == Some(stamp.modified)
                && self
                    .state
                    .lock()
                    .ok()
                    .is_some_and(|state| Some(state.epoch) == epoch)
            {
                return Ok((rows, true));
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
        if let (Some(stamp), Some(epoch)) = (before, epoch) {
            if modified(&directory) == Some(stamp.modified) {
                if let Ok(mut state) = self.state.lock() {
                    state.insert(key, stamp, &rows, epoch);
                }
            }
        }
        Ok((rows, false))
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

    #[test]
    fn filename_snapshot_cache_refreshes_matches_and_visibility() {
        let temp = tempfile::tempdir().unwrap();
        fs::write(temp.path().join("needle.txt"), b"a").unwrap();
        fs::write(temp.path().join(".needle.txt"), b"hidden").unwrap();
        let root = open_workspace_file_root(temp.path().to_str().unwrap()).unwrap();
        let cache = WorkspaceFilenameSnapshotCache::default();
        let (first, hit) = cache.read(&root, "", false, "needle").unwrap();
        assert!(!hit);
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].size_bytes, 1);
        fs::write(temp.path().join("needle.txt"), b"updated").unwrap();
        let (next, hit) = cache.read(&root, "", false, "needle").unwrap();
        assert!(hit);
        assert_eq!(next[0].size_bytes, 7);
        let (hidden, hit) = cache.read(&root, "", true, "needle").unwrap();
        assert!(!hit);
        assert_eq!(hidden.len(), 2);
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
        assert!(rows.iter().any(|entry| entry.name == "new.txt"));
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
        state.insert(key, Stamp::read(&directory).unwrap(), &[], epoch);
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
            state.insert(key(i), Stamp::read(&directory).unwrap(), &[], 0);
        }
        assert!(state
            .lookup(&key(0), &Stamp::read(&directory).unwrap())
            .is_some());
        state.insert(
            key(MAX_DIRECTORIES),
            Stamp::read(&directory).unwrap(),
            &[],
            0,
        );
        assert!(state.entries.contains_key(&key(0)));
        assert!(!state.entries.contains_key(&key(1)));
        assert_eq!(state.entries.len(), MAX_DIRECTORIES);
        assert!(state.bytes <= MAX_BYTES);
    }
}
