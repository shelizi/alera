//! Bounded pull-based filename traversal using the same directory snapshots
//! and visibility policy as the ordinary mobile Explorer.
use std::collections::{HashSet, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::{
    collect_workspace_directory_entries, WorkspaceDirectoryEntry, WorkspaceDirectoryView,
    WorkspaceFileError, WorkspaceFileErrorKind, WorkspaceFileRoot, WorkspaceFilenameSnapshotCache,
    MAX_REMOTE_DIRECTORY_PAGE_ENTRIES,
};

const DIRECTORIES_PER_PAGE: usize = 32;
const SLICE_TIME: Duration = Duration::from_millis(150);
const MAX_PENDING_DIRECTORIES: usize = 50_000;
const MAX_RETAINED_BYTES: usize = 16 * 1024 * 1024;
const MAX_RELATIVE_PATH_BYTES: usize = 4096;
const MAX_DIRECTORY_WORKERS: usize = 3;
const MAX_EXTRA_WORKERS: usize = 4;
const SLOW_DIRECTORY: Duration = Duration::from_millis(3);
static EXTRA_WORKERS: AtomicUsize = AtomicUsize::new(0);

type DirectoryRead = Result<(DirectoryScan, bool), WorkspaceFileError>;

struct WorkerPermit<'a>(&'a AtomicUsize);

impl<'a> WorkerPermit<'a> {
    fn acquire(active: &'a AtomicUsize) -> Option<Self> {
        active
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |count| {
                (count < MAX_EXTRA_WORKERS).then_some(count + 1)
            })
            .ok()
            .map(|_| Self(active))
    }
}

impl Drop for WorkerPermit<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

// All worker results are joined before a page returns. Commit them in
// breadth-first order even if an earlier directory is slower than a later one.
fn read_ordered(
    paths: &[String],
    active: &AtomicUsize,
    read: &(impl Fn(&str) -> DirectoryRead + Sync),
) -> Vec<DirectoryRead> {
    if paths.len() <= 1 {
        return paths.iter().map(|path| read(path)).collect();
    }
    std::thread::scope(|scope| {
        let workers = paths[1..]
            .iter()
            .map(|path| {
                WorkerPermit::acquire(active).and_then(|permit| {
                    std::thread::Builder::new()
                        .name("filename-directory".into())
                        .spawn_scoped(scope, move || {
                            let _permit = permit;
                            read(path)
                        })
                        .ok()
                })
            })
            .collect::<Vec<_>>();
        let mut results = Vec::with_capacity(paths.len());
        results.push(read(&paths[0]));
        for (path, worker) in paths[1..].iter().zip(workers) {
            results.push(match worker {
                Some(worker) => worker.join().unwrap_or_else(|_| {
                    Err(WorkspaceFileError::new(
                        WorkspaceFileErrorKind::Io,
                        "Filename directory worker failed",
                    ))
                }),
                None => read(path),
            });
        }
        results
    })
}

#[derive(Default)]
struct ScanPacing {
    slow: u8,
    fast: u8,
    parallel: bool,
    baseline: Duration,
    cooldown: u8,
}

impl ScanPacing {
    fn width(&self, workers: usize) -> usize {
        if self.parallel {
            workers.clamp(1, MAX_DIRECTORY_WORKERS)
        } else {
            1
        }
    }

    fn observe(&mut self, width: usize, elapsed: Duration) {
        if width > 1 {
            // Retreat when thread startup or disk contention cancels the
            // benefit of a wave. Reassess after some sequential reads.
            if elapsed < SLOW_DIRECTORY || elapsed / width as u32 >= self.baseline {
                self.fast = self.fast.saturating_add(1);
                if self.fast >= 2 {
                    self.parallel = false;
                    self.slow = 0;
                    self.cooldown = 12;
                }
            } else {
                self.fast = 0;
            }
            return;
        }
        if self.cooldown > 0 {
            self.cooldown -= 1;
            return;
        }
        if elapsed >= SLOW_DIRECTORY {
            self.baseline = elapsed;
            self.fast = 0;
            self.slow = self.slow.saturating_add(1);
            if self.slow >= 2 {
                self.parallel = true;
            }
        } else {
            self.slow = 0;
            self.fast = self.fast.saturating_add(1);
            if self.fast >= 2 {
                self.parallel = false;
            }
        }
    }
}

#[derive(Debug)]
pub struct WorkspaceFilenameSearchPage {
    pub entries: Vec<WorkspaceDirectoryEntry>,
    pub has_more: bool,
    /// Cumulative counts for progress reporting and regression tests.
    pub scanned_directories: u64,
    pub scanned_entries: u64,
    pub cached_directories: u64,
}

/// One search owns one validated root and one fixed visibility/query scope.
/// A paused cursor does not run a worker or hold an open directory iterator.
pub struct WorkspaceFilenameSearchCursor {
    root: WorkspaceFileRoot,
    traversal: Traversal,
    include_hidden: bool,
    cache: Option<Arc<WorkspaceFilenameSnapshotCache>>,
    bypass_cache: bool,
    workers: usize,
}

impl WorkspaceFilenameSearchCursor {
    pub fn new(
        root: WorkspaceFileRoot,
        query: &str,
        include_hidden: bool,
    ) -> Result<Self, WorkspaceFileError> {
        Ok(Self {
            root,
            traversal: Traversal::new(query)?,
            include_hidden,
            cache: None,
            bypass_cache: false,
            workers: std::thread::available_parallelism()
                .map_or(1, |n| n.get().min(MAX_DIRECTORY_WORKERS)),
        })
    }

    pub fn with_snapshot_cache(mut self, cache: Arc<WorkspaceFilenameSnapshotCache>) -> Self {
        self.cache = Some(cache);
        self
    }

    /// Refresh every visited directory, rebuilding snapshots for later queries.
    pub fn with_fresh_snapshot_cache(mut self, cache: Arc<WorkspaceFilenameSnapshotCache>) -> Self {
        self.cache = Some(cache);
        self.bypass_cache = true;
        self
    }

    pub fn next_page(
        &mut self,
        limit: usize,
    ) -> Result<WorkspaceFilenameSearchPage, WorkspaceFileError> {
        let root = &self.root;
        let include_hidden = self.include_hidden;
        let cache = &self.cache;
        let bypass_cache = self.bypass_cache;
        let query = self.traversal.query.clone();
        let read = |directory: &str| -> DirectoryRead {
            if let Some(cache) = cache {
                return if bypass_cache {
                    cache.read_fresh(root, directory, include_hidden, &query)
                } else {
                    cache.read(root, directory, include_hidden, &query)
                };
            }
            let entries = collect_workspace_directory_entries(
                root,
                directory,
                include_hidden,
                &WorkspaceDirectoryView::default(),
            )?;
            Ok((DirectoryScan::from_rows(directory, entries, &query)?, false))
        };
        self.traversal.next_page_scan(limit, self.workers, |paths| {
            read_ordered(paths, &EXTRA_WORKERS, &read)
        })
    }
}

struct Traversal {
    query: String,
    pending: VecDeque<String>,
    matches: VecDeque<WorkspaceDirectoryEntry>,
    retained_bytes: usize,
    scanned_directories: u64,
    scanned_entries: u64,
    cached_directories: u64,
    pacing: ScanPacing,
    delivered_first_match: bool,
    failed: bool,
}

fn invalid_path(message: &str) -> WorkspaceFileError {
    WorkspaceFileError::new(WorkspaceFileErrorKind::InvalidPath, message)
}

fn too_large() -> WorkspaceFileError {
    WorkspaceFileError::new(
        WorkspaceFileErrorKind::Unsupported,
        "Filename search cursor exceeded its retained-state limit; refresh or use directory paging",
    )
}

fn path_cost(path: &str) -> usize {
    path.len() + 64
}
fn match_cost(entry: &WorkspaceDirectoryEntry) -> usize {
    entry.relative_path.len() + entry.name.len() + 128
}

/// Only the information the traversal needs. The original complete count
/// is preserved even when nonmatching files are never copied.
pub(super) struct DirectoryScan {
    pub(super) children: Vec<String>,
    pub(super) matches: Vec<WorkspaceDirectoryEntry>,
    pub(super) scanned_entries: usize,
}

impl DirectoryScan {
    pub(super) fn empty(scanned_entries: usize) -> Self {
        Self {
            children: Vec::new(),
            matches: Vec::new(),
            scanned_entries,
        }
    }

    fn from_rows(
        directory: &str,
        rows: Vec<WorkspaceDirectoryEntry>,
        query: &str,
    ) -> Result<Self, WorkspaceFileError> {
        validate_directory_entries(directory, &rows)?;
        let mut scan = Self::empty(rows.len());
        for entry in rows {
            if entry.is_directory {
                scan.children.push(entry.relative_path.clone());
            }
            if entry.name.to_lowercase().contains(query) {
                scan.matches.push(entry);
            }
        }
        Ok(scan)
    }
}

pub(super) fn validate_directory_entries(
    directory: &str,
    entries: &[WorkspaceDirectoryEntry],
) -> Result<(), WorkspaceFileError> {
    let prefix = if directory.is_empty() {
        String::new()
    } else {
        format!("{directory}/")
    };
    let mut seen = HashSet::new();
    for entry in entries {
        if entry.name.is_empty()
            || entry.name == "."
            || entry.name == ".."
            || entry.name.contains(['/', '\\', '\0'])
            || entry.relative_path.len() > MAX_RELATIVE_PATH_BYTES
            || entry.relative_path.strip_prefix(&prefix) != Some(entry.name.as_str())
            || !seen.insert(entry.name.as_str())
        {
            return Err(invalid_path(
                "Workspace directory returned an invalid or duplicate entry",
            ));
        }
    }
    Ok(())
}

impl Traversal {
    fn new(query: &str) -> Result<Self, WorkspaceFileError> {
        if query.is_empty()
            || query.len() > 256
            || query
                .chars()
                .any(|c| c.is_control() || c == '/' || c == '\\')
        {
            return Err(invalid_path("Invalid filename search query"));
        }
        Ok(Self {
            query: query.to_lowercase(),
            pending: VecDeque::from([String::new()]),
            matches: VecDeque::new(),
            retained_bytes: path_cost(""),
            scanned_directories: 0,
            scanned_entries: 0,
            cached_directories: 0,
            pacing: ScanPacing::default(),
            delivered_first_match: false,
            failed: false,
        })
    }

    fn reserve(&mut self, cost: usize) -> Result<(), WorkspaceFileError> {
        let next = self.retained_bytes.saturating_add(cost);
        if next > MAX_RETAINED_BYTES {
            return Err(too_large());
        }
        self.retained_bytes = next;
        Ok(())
    }

    fn record_directory(&mut self, scan: DirectoryScan) -> Result<(), WorkspaceFileError> {
        self.scanned_directories += 1;
        self.scanned_entries += scan.scanned_entries as u64;
        for path in scan.children {
            if self.pending.len() >= MAX_PENDING_DIRECTORIES {
                return Err(too_large());
            }
            self.reserve(path_cost(&path))?;
            self.pending.push_back(path);
        }
        for entry in scan.matches {
            self.reserve(match_cost(&entry))?;
            self.matches.push_back(entry);
        }
        Ok(())
    }

    #[cfg(test)]
    fn next_page(
        &mut self,
        limit: usize,
        mut read_directory: impl FnMut(&str) -> Result<Vec<WorkspaceDirectoryEntry>, WorkspaceFileError>,
    ) -> Result<WorkspaceFilenameSearchPage, WorkspaceFileError> {
        let query = self.query.clone();
        self.next_page_scan(limit, 1, |paths| {
            paths
                .iter()
                .map(|directory| {
                    Ok((
                        DirectoryScan::from_rows(directory, read_directory(directory)?, &query)?,
                        false,
                    ))
                })
                .collect()
        })
    }

    fn next_page_scan(
        &mut self,
        limit: usize,
        workers: usize,
        mut read_batch: impl FnMut(&[String]) -> Vec<DirectoryRead>,
    ) -> Result<WorkspaceFilenameSearchPage, WorkspaceFileError> {
        if limit == 0 || limit > MAX_REMOTE_DIRECTORY_PAGE_ENTRIES {
            return Err(invalid_path("Invalid filename search page size"));
        }
        if self.failed {
            return Err(WorkspaceFileError::new(
                WorkspaceFileErrorKind::Conflict,
                "Filename search cursor must be restarted",
            ));
        }
        let started = Instant::now();
        let mut scanned = 0;
        // Preserve first-hit latency; fill subsequent pages within the
        // existing directory and time budgets.
        let target = if self.delivered_first_match { limit } else { 1 };
        while self.matches.len() < target && scanned < DIRECTORIES_PER_PAGE {
            if scanned > 0 && started.elapsed() >= SLICE_TIME {
                break;
            }
            let width = self
                .pacing
                .width(workers)
                .min(DIRECTORIES_PER_PAGE - scanned)
                .min(self.pending.len());
            if width == 0 {
                break;
            }
            let paths = self.pending.drain(..width).collect::<Vec<_>>();
            for path in &paths {
                self.retained_bytes -= path_cost(path);
            }
            let began = Instant::now();
            let results = read_batch(&paths);
            if !paths[0].is_empty() {
                self.pacing.observe(width, began.elapsed());
            }
            let result: Result<(), WorkspaceFileError> =
                results.into_iter().try_for_each(|result| {
                    let (scan, hit) = result?;
                    self.record_directory(scan)?;
                    self.cached_directories += u64::from(hit);
                    Ok(())
                });
            if let Err(error) = result {
                // No silently incomplete result after a scan or memory failure.
                self.pending.clear();
                self.matches.clear();
                self.retained_bytes = 0;
                self.failed = true;
                return Err(error);
            }
            scanned += width;
        }
        let mut entries = Vec::with_capacity(limit.min(self.matches.len()));
        while entries.len() < limit {
            let Some(entry) = self.matches.pop_front() else {
                break;
            };
            self.retained_bytes -= match_cost(&entry);
            entries.push(entry);
        }
        self.delivered_first_match |= !entries.is_empty();
        Ok(WorkspaceFilenameSearchPage {
            entries,
            has_more: !self.pending.is_empty() || !self.matches.is_empty(),
            scanned_directories: self.scanned_directories,
            scanned_entries: self.scanned_entries,
            cached_directories: self.cached_directories,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(path: &str, is_directory: bool) -> WorkspaceDirectoryEntry {
        WorkspaceDirectoryEntry {
            name: path.rsplit('/').next().unwrap().to_owned(),
            relative_path: path.to_owned(),
            is_directory,
            size_bytes: if is_directory { 0 } else { 17 },
            modified_at_ms: Some(123),
        }
    }

    #[test]
    fn filename_cursor_pacing_avoids_unprofitable_parallel_reads() {
        let mut pacing = ScanPacing::default();
        for _ in 0..10 {
            pacing.observe(1, Duration::from_micros(200));
            assert_eq!(pacing.width(3), 1);
        }
        pacing.observe(1, Duration::from_millis(8));
        assert_eq!(pacing.width(3), 1);
        pacing.observe(1, Duration::from_millis(8));
        assert_eq!(pacing.width(3), 3);
        pacing.observe(3, Duration::from_millis(10));
        assert_eq!(pacing.width(3), 3);
        for _ in 0..2 {
            pacing.observe(3, Duration::from_millis(30));
        }
        assert_eq!(pacing.width(3), 1);
        for _ in 0..12 {
            pacing.observe(1, Duration::from_millis(8));
            assert_eq!(pacing.width(3), 1);
        }
        pacing.observe(1, Duration::from_millis(8));
        pacing.observe(1, Duration::from_millis(8));
        assert_eq!(pacing.width(3), 3);
    }

    #[test]
    fn filename_cursor_parallel_worker_budget_and_order() {
        let gate = AtomicUsize::new(0);
        let permits = (0..MAX_EXTRA_WORKERS)
            .map(|_| WorkerPermit::acquire(&gate).unwrap())
            .collect::<Vec<_>>();
        assert!(WorkerPermit::acquire(&gate).is_none());
        let paths = vec!["a".to_owned(), "b".to_owned(), "c".to_owned()];
        let read = |path: &str| -> DirectoryRead {
            if path == "a" {
                std::thread::sleep(Duration::from_millis(12));
            }
            Ok((
                DirectoryScan::from_rows(
                    path,
                    vec![entry(&format!("{path}/needle.txt"), false)],
                    "needle",
                )?,
                false,
            ))
        };
        let actual = read_ordered(&paths, &gate, &read)
            .into_iter()
            .map(|result| result.unwrap().0.matches[0].relative_path.clone())
            .collect::<Vec<_>>();
        assert_eq!(actual, vec!["a/needle.txt", "b/needle.txt", "c/needle.txt"]);
        assert_eq!(gate.load(Ordering::Acquire), MAX_EXTRA_WORKERS);
        drop(permits);
        let actual = read_ordered(&paths, &gate, &read)
            .into_iter()
            .map(|result| result.unwrap().0.matches[0].relative_path.clone())
            .collect::<Vec<_>>();
        assert_eq!(actual, vec!["a/needle.txt", "b/needle.txt", "c/needle.txt"]);
        assert_eq!(gate.load(Ordering::Acquire), 0);
    }

    #[test]
    fn filename_cursor_adaptive_parallel_sparse_search_preserves_order() {
        const DIRS: usize = 24;
        let run = |workers| {
            let gate = AtomicUsize::new(0);
            let active = AtomicUsize::new(0);
            let peak = AtomicUsize::new(0);
            let calls = AtomicUsize::new(0);
            let read = |path: &str| -> DirectoryRead {
                calls.fetch_add(1, Ordering::Relaxed);
                if path.is_empty() {
                    return Ok((
                        DirectoryScan::from_rows(
                            path,
                            (0..DIRS)
                                .map(|i| entry(&format!("dir{i:02}"), true))
                                .collect(),
                            "needle",
                        )?,
                        false,
                    ));
                }
                let count = active.fetch_add(1, Ordering::AcqRel) + 1;
                peak.fetch_max(count, Ordering::AcqRel);
                let i = path[3..].parse::<usize>().unwrap();
                // Deliberately model independent slow directories with
                // different completion times. This is not a disk benchmark.
                std::thread::sleep(Duration::from_millis(if i % 3 == 0 { 16 } else { 12 }));
                active.fetch_sub(1, Ordering::AcqRel);
                let rows = if i >= 16 {
                    vec![entry(&format!("{path}/needle.txt"), false)]
                } else {
                    vec![]
                };
                Ok((DirectoryScan::from_rows(path, rows, "needle")?, i % 2 == 0))
            };
            let mut cursor = Traversal::new("needle").unwrap();
            let start = Instant::now();
            let mut first = None;
            let mut paths = Vec::new();
            loop {
                let before = calls.load(Ordering::Relaxed);
                let page = cursor
                    .next_page_scan(50, workers, |paths| read_ordered(paths, &gate, &read))
                    .unwrap();
                assert!(calls.load(Ordering::Relaxed) - before <= DIRECTORIES_PER_PAGE);
                assert_eq!(active.load(Ordering::Acquire), 0);
                assert_eq!(gate.load(Ordering::Acquire), 0);
                if !page.entries.is_empty() && first.is_none() {
                    first = Some(start.elapsed());
                }
                paths.extend(page.entries.into_iter().map(|row| row.relative_path));
                if !page.has_more {
                    assert_eq!(page.scanned_directories, DIRS as u64 + 1);
                    assert_eq!(page.scanned_entries, DIRS as u64 + 8);
                    assert_eq!(page.cached_directories, 12);
                    break;
                }
            }
            assert_eq!(cursor.retained_bytes, 0);
            assert_eq!(calls.load(Ordering::Relaxed), DIRS + 1);
            (
                paths,
                first.unwrap().as_millis(),
                start.elapsed().as_millis(),
                peak.load(Ordering::Relaxed),
            )
        };
        let serial = run(1);
        let parallel = run(3);
        assert_eq!(serial.0, parallel.0);
        assert_eq!(
            serial.0,
            (16..24)
                .map(|i| format!("dir{i:02}/needle.txt"))
                .collect::<Vec<_>>()
        );
        assert_eq!(serial.3, 1);
        assert!((1..=MAX_DIRECTORY_WORKERS).contains(&parallel.3));
        println!("FILENAME_PARALLEL_BENCH serial_first_ms={} serial_total_ms={} adaptive_first_ms={} adaptive_total_ms={} peak_workers={}", serial.1, serial.2, parallel.1, parallel.2, parallel.3);
    }

    #[test]
    fn filename_cursor_parallel_error_clears_partial_wave_and_stops_cursor() {
        let gate = AtomicUsize::new(0);
        let mut cursor = Traversal::new("needle").unwrap();
        cursor.pending = VecDeque::from(["a".to_owned(), "b".to_owned(), "c".to_owned()]);
        cursor.retained_bytes = cursor.pending.iter().map(|path| path_cost(path)).sum();
        cursor.pacing.observe(1, Duration::from_millis(8));
        cursor.pacing.observe(1, Duration::from_millis(8));
        let calls = AtomicUsize::new(0);
        let err = cursor
            .next_page_scan(50, 3, |paths| {
                assert_eq!(paths.len(), 3);
                read_ordered(paths, &gate, &|path| {
                    calls.fetch_add(1, Ordering::Relaxed);
                    if path == "b" {
                        return Err(WorkspaceFileError::new(
                            WorkspaceFileErrorKind::NotFound,
                            "directory removed",
                        ));
                    }
                    Ok((
                        DirectoryScan::from_rows(
                            path,
                            vec![entry(&format!("{path}/needle.txt"), false)],
                            "needle",
                        )?,
                        false,
                    ))
                })
            })
            .unwrap_err();
        assert_eq!(err.kind, WorkspaceFileErrorKind::NotFound);
        assert_eq!(calls.load(Ordering::Relaxed), 3);
        assert_eq!(gate.load(Ordering::Acquire), 0);
        assert!(cursor.pending.is_empty() && cursor.matches.is_empty());
        assert_eq!(cursor.retained_bytes, 0);
        let err = cursor
            .next_page_scan(50, 3, |_| panic!("failed cursor must not read again"))
            .unwrap_err();
        assert_eq!(err.kind, WorkspaceFileErrorKind::Conflict);
    }

    #[test]
    fn filename_cursor_coalesces_sparse_matches_after_first_hit() {
        let mut cursor = Traversal::new("needle").unwrap();
        let mut reads = 0;
        let mut pages = Vec::new();
        let mut paths = Vec::new();
        loop {
            let page = cursor
                .next_page(50, |dir| {
                    reads += 1;
                    Ok(if dir.is_empty() {
                        (0..120).map(|i| entry(&format!("dir{i}"), true)).collect()
                    } else {
                        vec![entry(&format!("{dir}/needle.txt"), false)]
                    })
                })
                .unwrap();
            pages.push(page.entries.len());
            if pages.len() == 1 {
                assert_eq!(reads, 2);
            }
            paths.extend(page.entries.into_iter().map(|e| e.relative_path));
            if !page.has_more {
                break;
            }
        }
        assert_eq!(reads, 121);
        assert_eq!(pages, vec![1, 32, 32, 32, 23]);
        assert_eq!(
            paths,
            (0..120)
                .map(|i| format!("dir{i}/needle.txt"))
                .collect::<Vec<_>>()
        );
        assert_eq!(cursor.retained_bytes, 0);
    }

    #[test]
    fn filename_cursor_drains_large_match_set_without_rescanning() {
        let mut cursor = Traversal::new("needle").unwrap();
        let mut reads = 0;
        let mut results = Vec::new();
        loop {
            let page = cursor
                .next_page(50, |directory| {
                    assert!(directory.is_empty());
                    reads += 1;
                    Ok((0..240)
                        .map(|i| entry(&format!("Needle-{i}.txt"), false))
                        .collect())
                })
                .unwrap();
            assert!(page.entries.len() <= 50);
            assert_eq!(page.scanned_directories, 1);
            assert_eq!(page.scanned_entries, 240);
            results.extend(page.entries);
            if !page.has_more {
                break;
            }
        }
        assert_eq!(reads, 1);
        assert_eq!(results.len(), 240);
        assert_eq!(
            results
                .iter()
                .map(|e| &e.relative_path)
                .collect::<HashSet<_>>()
                .len(),
            240
        );
        assert!(results
            .iter()
            .all(|e| e.size_bytes == 17 && e.modified_at_ms == Some(123)));
    }

    #[test]
    fn filename_cursor_scans_wide_tree_in_bounded_slices() {
        let mut cursor = Traversal::new("needle").unwrap();
        let mut reads = Vec::new();
        let mut pages = 0;
        let mut results = Vec::new();
        loop {
            let before = reads.len();
            let page = cursor
                .next_page(50, |directory| {
                    reads.push(directory.to_owned());
                    Ok(if directory.is_empty() {
                        (0..120).map(|i| entry(&format!("dir{i}"), true)).collect()
                    } else if directory == "dir119" {
                        vec![entry("dir119/needle.txt", false)]
                    } else {
                        vec![]
                    })
                })
                .unwrap();
            assert!(reads.len() - before <= DIRECTORIES_PER_PAGE);
            pages += 1;
            results.extend(page.entries);
            if !page.has_more {
                break;
            }
        }
        assert_eq!(reads.len(), 121);
        assert_eq!(reads.iter().collect::<HashSet<_>>().len(), 121);
        assert_eq!(results, vec![entry("dir119/needle.txt", false)]);
        assert!(pages >= 4 && pages < reads.len());
        assert_eq!(cursor.retained_bytes, 0);
    }

    #[test]
    fn filename_cursor_error_does_not_resume_as_complete() {
        let mut cursor = Traversal::new("needle").unwrap();
        let err = cursor
            .next_page(50, |_| Ok(vec![entry("outside/needle.txt", false)]))
            .unwrap_err();
        assert_eq!(err.kind, WorkspaceFileErrorKind::InvalidPath);
        let err = cursor
            .next_page(50, |_| panic!("failed cursor read again"))
            .unwrap_err();
        assert_eq!(err.kind, WorkspaceFileErrorKind::Conflict);
    }

    #[test]
    fn filename_cursor_preserves_explorer_visibility() {
        use super::super::open_workspace_file_root;
        use std::fs;
        let temp = tempfile::tempdir().unwrap();
        for dir in ["node_modules", ".hidden", ".git"] {
            fs::create_dir(temp.path().join(dir)).unwrap();
            fs::write(temp.path().join(dir).join("needle.txt"), b"abc").unwrap();
        }
        for hidden in [false, true] {
            let root = open_workspace_file_root(temp.path().to_str().unwrap()).unwrap();
            let mut cursor = WorkspaceFilenameSearchCursor::new(root, "NEEDLE", hidden).unwrap();
            let mut paths = Vec::new();
            loop {
                let page = cursor.next_page(50).unwrap();
                for entry in page.entries {
                    assert_eq!(entry.size_bytes, 3);
                    paths.push(entry.relative_path);
                }
                if !page.has_more {
                    break;
                }
            }
            assert!(paths.iter().any(|p| p == "node_modules/needle.txt"));
            assert_eq!(paths.iter().any(|p| p == ".hidden/needle.txt"), hidden);
            assert_eq!(paths.len(), if hidden { 2 } else { 1 });
        }
    }

    #[test]
    fn filename_cursor_rejects_duplicate_and_bounds_retained_state() {
        let mut cursor = Traversal::new("needle").unwrap();
        let err = cursor
            .next_page(50, |_| {
                Ok(vec![entry("needle.txt", false), entry("needle.txt", false)])
            })
            .unwrap_err();
        assert_eq!(err.kind, WorkspaceFileErrorKind::InvalidPath);
        let mut cursor = Traversal::new("needle").unwrap();
        assert!(cursor.reserve(MAX_RETAINED_BYTES).is_err());
        assert!(Traversal::new("../needle").is_err());
        assert!(Traversal::new("").is_err());
        assert!(cursor
            .next_page(0, |_| panic!("invalid page requested"))
            .is_err());
    }
}
