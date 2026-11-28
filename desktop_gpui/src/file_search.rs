//! Bounded, read-only project-wide file discovery for native Quick Open.
//! No project files are read or modified while indexing. Open-time canonical
//! containment still belongs to WorkbenchModel::open_path.
use crate::explorer_visibility::{
    ExplorerVisibility, ExplorerVisibilityOptions, MIN_PARALLEL_INDEX_ROWS,
};
use alera_core::workspace_files::top_matches::TopMatches;
use std::cmp::Reverse;
use std::collections::HashSet;

use std::fs;
use std::io;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const MAX_INDEXED_FILES: usize = 30_000;
const MAX_SCANNED_ENTRIES: usize = 75_000;
const MAX_DEPTH: usize = 20;
const MAX_CACHED_QUERY_BYTES: usize = 4096;
#[derive(Clone, Copy)]
struct IndexScanLimits {
    files: usize,
    visits: usize,
    depth: usize,
}

impl Default for IndexScanLimits {
    fn default() -> Self {
        Self {
            files: MAX_INDEXED_FILES,
            visits: MAX_SCANNED_ENTRIES,
            depth: MAX_DEPTH,
        }
    }
}

#[derive(Debug, Clone)]
pub struct WorkspaceFileIndex {
    root: PathBuf,
    files: Vec<IndexedSearchPath>,
    directories: Vec<IndexedSearchPath>,
    parent_names: Box<[String]>,
    quick_open_memo: Arc<Mutex<Option<SearchMemo>>>,
    explorer_memo: Arc<Mutex<Option<SearchMemo>>>,
    pub truncated: bool,
}

/// An immutable index generation owns two independent search memos. The
/// candidates contain ALL matching row IDs, never just the displayed top K.
/// Candidate bits stay bounded by the existing index visit budget.
#[derive(Debug)]
struct SearchMemo {
    query: String,
    exclusions: Vec<String>,
    limit: usize,
    results: Vec<ExplorerSearchHit>,
    candidates: Option<SearchCandidates>,
}

#[derive(Debug)]
struct SearchCandidates {
    bits: Vec<u64>,
    count: usize,
}

impl SearchCandidates {
    fn new(rows: usize) -> Self {
        Self {
            bits: vec![0; rows.div_ceil(64)],
            count: 0,
        }
    }

    fn insert(&mut self, id: usize) {
        self.bits[id / 64] |= 1 << (id % 64);
        self.count += 1;
    }

    fn ids(&self) -> impl Iterator<Item = usize> + '_ {
        self.bits
            .iter()
            .copied()
            .enumerate()
            .flat_map(|(chunk, mut bits)| {
                std::iter::from_fn(move || {
                    if bits == 0 {
                        return None;
                    }
                    let bit = bits.trailing_zeros() as usize;
                    bits &= bits - 1;
                    Some(chunk * 64 + bit)
                })
            })
    }
}

/// Cache query-independent text once per bounded index generation. Keep the
/// original path for ordering, display and open-time validation.
#[derive(Debug, Clone)]
struct IndexedSearchPath {
    relative: PathBuf,
    path: String,
    name_start: usize,
    path_end: usize,
    byte_mask: u64,
    depth: usize,
    parent_names: Range<usize>,
}

/// Store parent components once per adjacent sibling run in an immutable
/// index-local arena. Ranges remain valid after moving or cloning the index.
/// Use the original OS path for exclusions, not the normalized search
/// string (literal backslashes on Unix are not directory separators).
fn build_indexed_files(
    paths: impl IntoIterator<Item = PathBuf>,
) -> (Vec<IndexedSearchPath>, Box<[String]>) {
    let paths = paths.into_iter();
    let mut rows: Vec<IndexedSearchPath> = Vec::with_capacity(paths.size_hint().0);
    let mut names = Vec::new();
    for relative in paths {
        let parent = relative.parent();
        let range =
            if parent.is_none_or(|parent| parent.as_os_str().is_empty()) {
                0..0
            } else if let Some(previous) = rows.last().filter(|previous| {
                previous.relative.parent().map(Path::as_os_str) == parent.map(Path::as_os_str)
            }) {
                previous.parent_names.clone()
            } else {
                let start = names.len();
                names.extend(parent.into_iter().flat_map(Path::components).filter_map(
                    |component| match component {
                        std::path::Component::Normal(name) => {
                            Some(name.to_string_lossy().to_lowercase())
                        }
                        _ => None,
                    },
                ));
                start..names.len()
            };
        rows.push(IndexedSearchPath::new(relative, range));
    }
    (rows, names.into_boxed_slice())
}

fn build_indexed_directories(paths: impl IntoIterator<Item = PathBuf>) -> Vec<IndexedSearchPath> {
    paths
        .into_iter()
        .map(|relative| IndexedSearchPath::new(relative, 0..0))
        .collect()
}

impl IndexedSearchPath {
    fn new(relative: PathBuf, parent_names: Range<usize>) -> Self {
        let raw = relative.to_string_lossy();
        let raw_name = relative.file_name().map(|name| name.to_string_lossy());
        let mut path = raw.replace('\\', "/");
        if path.is_ascii() {
            path.make_ascii_lowercase();
        } else {
            path = path.to_lowercase();
        }
        let path_end = path.len();
        let depth = path.bytes().filter(|&byte| byte == b'/').count();
        // Ordinary filenames are already the suffix of the normalized path.
        // Preserve the original filename semantics for exceptional paths,
        // such as a literal backslash in a Unix filename or a trailing dot.
        let name_start = if raw_name.as_deref() == raw.rsplit(['/', '\\']).next() {
            path.rfind('/').map_or(0, |index| index + 1)
        } else {
            if let Some(name) = raw_name {
                path.push_str(&name.to_lowercase());
            }
            path_end
        };
        let byte_mask = search_byte_mask(&path);
        Self {
            relative,
            path,
            name_start,
            path_end,
            byte_mask,
            depth,
            parent_names,
        }
    }

    fn name(&self) -> &str {
        &self.path[self.name_start..]
    }

    fn search_path(&self) -> &str {
        &self.path[..self.path_end]
    }

    fn matches_mask(&self, required: u64) -> bool {
        self.byte_mask & required == required
    }

    fn score(&self, words: &[&str]) -> Option<i32> {
        let name = self.name();
        let path = self.search_path();
        let mut score = 0;
        for word in words {
            score += if name == *word {
                1000
            } else if name.starts_with(word) {
                650
            } else if name.contains(word) {
                400
            } else if path.contains(word) {
                200
            } else if is_subsequence(word, path) {
                60
            } else {
                return None;
            };
        }
        Some(score)
    }

    fn excluded(&self, parent_names: &[String], excluded: &HashSet<String>) -> bool {
        parent_names[self.parent_names.clone()]
            .iter()
            .any(|name| excluded.contains(name) || matches!(name.as_str(), ".git" | ".hg" | ".svn"))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExplorerSearchHit {
    pub path: PathBuf,
    pub is_directory: bool,
}

impl WorkspaceFileIndex {
    fn from_paths(
        root: PathBuf,
        files: impl IntoIterator<Item = PathBuf>,
        directories: impl IntoIterator<Item = PathBuf>,
        truncated: bool,
    ) -> Self {
        let (files, parent_names) = build_indexed_files(files);
        Self {
            root,
            files,
            directories: build_indexed_directories(directories),
            parent_names,
            quick_open_memo: Arc::default(),
            explorer_memo: Arc::default(),
            truncated,
        }
    }

    pub fn scan(root: &Path) -> io::Result<Self> {
        Self::scan_with_options(root, ExplorerVisibilityOptions::default())
    }

    pub fn scan_with_options(root: &Path, options: ExplorerVisibilityOptions) -> io::Result<Self> {
        Self::scan_with_limits(root, options, IndexScanLimits::default(), None)
    }

    fn scan_with_limits(
        root: &Path,
        options: ExplorerVisibilityOptions,
        limits: IndexScanLimits,
        workers: Option<usize>,
    ) -> io::Result<Self> {
        Self::scan_with_threshold(root, options, limits, workers, MIN_PARALLEL_INDEX_ROWS)
    }

    fn scan_with_threshold(
        root: &Path,
        options: ExplorerVisibilityOptions,
        limits: IndexScanLimits,
        workers: Option<usize>,
        minimum: usize,
    ) -> io::Result<Self> {
        let root = dunce::canonicalize(root)?;
        if !root.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Not a workspace",
            ));
        }
        let visibility = ExplorerVisibility::new(&root, options);
        let mut stack = vec![(root.clone(), 0)];
        let mut files = Vec::new();
        let mut directories = Vec::new();
        let workers = workers.unwrap_or_else(|| visibility.parallel_worker_count());
        let mut remaining_visits = limits.visits;
        let mut truncated = false;
        while let Some((directory, depth)) = stack.pop() {
            let entries = match fs::read_dir(&directory) {
                Ok(entries) => entries,
                Err(error) if error.kind() == io::ErrorKind::PermissionDenied => continue,
                Err(error) => return Err(error),
            };
            truncated = visibility.visit_visible_index_entries(
                entries,
                workers,
                &mut remaining_visits,
                limits.files.saturating_sub(files.len()),
                minimum,
                |path, is_directory| {
                    if is_directory {
                        directories.push(path.strip_prefix(&root).unwrap().to_path_buf());
                        if depth < limits.depth {
                            stack.push((path, depth + 1));
                        }
                    } else {
                        files.push(path.strip_prefix(&root).unwrap().to_path_buf());
                    }
                },
            )?;
            if truncated {
                break;
            }
        }
        files.sort();
        directories.sort();
        Ok(Self::from_paths(root, files, directories, truncated))
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn total(&self) -> usize {
        self.files.len()
    }

    /// A case-insensitive Unicode filename/path fuzzy matcher. Prefer exact
    /// filename, prefix, word-boundary, then subsequence matches.
    pub fn search(&self, query: &str, limit: usize) -> Vec<PathBuf> {
        let default =
            alera_core::desktop_settings_contract::QUICK_OPEN_DEFAULT_EXCLUDED_DIRECTORIES
                .iter()
                .map(|name| (*name).to_owned())
                .collect::<Vec<_>>();
        self.search_with_exclusions(query, limit, &default)
    }

    /// Ctrl+P exclusions must not hide items from the Explorer's independent
    /// fuzzy filter, which intentionally uses the very same bounded index.
    pub fn search_with_exclusions(
        &self,
        query: &str,
        limit: usize,
        excluded_directory_names: &[String],
    ) -> Vec<PathBuf> {
        self.search_cached::<false>(query, limit.min(60), excluded_directory_names)
            .into_iter()
            .map(|hit| hit.path)
            .collect()
    }
    /// The original Flutter Explorer filter searches files and directories
    /// across the project even when their ancestors are collapsed. Unlike
    /// Ctrl+P, this includes folders and caps the list at 200 results.
    pub fn search_explorer(&self, query: &str, limit: usize) -> Vec<ExplorerSearchHit> {
        self.search_cached::<true>(query, limit.min(200), &[])
    }

    fn search_cached<'a, const EXPLORER: bool>(
        &'a self,
        query: &str,
        limit: usize,
        exclusions: &[String],
    ) -> Vec<ExplorerSearchHit> {
        let query = query.trim().to_lowercase().replace('\\', "/");
        if limit == 0 || (EXPLORER && query.is_empty()) {
            return Vec::new();
        }
        let cache = if EXPLORER {
            &self.explorer_memo
        } else {
            &self.quick_open_memo
        };
        let mut memo = cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(previous) = memo.as_ref().filter(|previous| {
            previous.query == query && previous.exclusions == exclusions && previous.limit >= limit
        }) {
            return previous.results.iter().take(limit).cloned().collect();
        }
        // A normalized prefix extension can only narrow the set of matches:
        // every old word remains a word or a prefix of a new word. Unicode
        // context-sensitive case changes, deletion, edits and exclusions
        // that fail this check take the complete scan path.
        let previous = memo.take();
        let prior_candidates = previous.as_ref().and_then(|previous| {
            (previous.exclusions == exclusions && query.starts_with(&previous.query))
                .then_some(previous.candidates.as_ref())
                .flatten()
        });
        let words: Vec<_> = query.split_whitespace().collect();
        let required = words
            .iter()
            .fold(0, |mask, word| mask | search_byte_mask(word));
        let excluded: HashSet<_> = exclusions.iter().map(|name| name.to_lowercase()).collect();
        let directory_count = if EXPLORER { self.directories.len() } else { 0 };
        let row_count = directory_count + self.files.len();
        let cacheable = query.len() <= MAX_CACHED_QUERY_BYTES
            && exclusions.len() <= 256
            && exclusions.iter().map(String::len).sum::<usize>() <= MAX_CACHED_QUERY_BYTES;
        let mut candidates = (!query.is_empty() && cacheable && row_count <= MAX_SCANNED_ENTRIES)
            .then(|| SearchCandidates::new(row_count));
        let mut matches = TopMatches::new(limit);
        let mut visit = |id: usize, entry: &'a IndexedSearchPath, is_directory: bool| {
            if !entry.matches_mask(required)
                || (!EXPLORER && entry.excluded(&self.parent_names, &excluded))
            {
                return;
            }
            if let Some(score) = entry.score(&words) {
                matches.push((Reverse(score), entry.depth, &entry.relative, !is_directory));
                if let Some(ids) = &mut candidates {
                    ids.insert(id);
                }
            }
        };
        // Contiguous full scans are cheaper than indirect visits for dense sets.
        if let Some(prior) = prior_candidates.filter(|set| set.count <= row_count / 2) {
            for id in prior.ids() {
                if id < directory_count {
                    visit(id, &self.directories[id], true);
                } else {
                    visit(id, &self.files[id - directory_count], false);
                }
            }
        } else {
            if EXPLORER {
                for (id, entry) in self.directories.iter().enumerate() {
                    visit(id, entry, true);
                }
            }
            for (id, entry) in self.files.iter().enumerate() {
                visit(directory_count + id, entry, false);
            }
        }
        let results: Vec<_> = matches
            .into_sorted_vec()
            .into_iter()
            .map(|(_, _, relative, is_file)| ExplorerSearchHit {
                path: self.root.join(relative),
                is_directory: !is_file,
            })
            .collect();
        if cacheable {
            *memo = Some(SearchMemo {
                query,
                exclusions: exclusions.to_vec(),
                limit,
                results: results.clone(),
                candidates,
            });
        }
        results
    }
}

/// A conservative query-independent signature. Equal bytes map to equal bits;
/// collisions only produce extra candidates, never discard valid matches.
fn search_byte_mask(text: &str) -> u64 {
    let mut chunks = text.as_bytes().chunks_exact(4);
    let (mut a, mut b, mut c, mut d) = (0u64, 0u64, 0u64, 0u64);
    for bytes in &mut chunks {
        a |= 1u64.rotate_left(u32::from(bytes[0]));
        b |= 1u64.rotate_left(u32::from(bytes[1]));
        c |= 1u64.rotate_left(u32::from(bytes[2]));
        d |= 1u64.rotate_left(u32::from(bytes[3]));
    }
    chunks
        .remainder()
        .iter()
        .fold(a | b | c | d, |mask, &byte| {
            mask | 1u64.rotate_left(u32::from(byte))
        })
}

fn is_subsequence(needle: &str, haystack: &str) -> bool {
    if needle.len() > haystack.len() {
        return false;
    }
    if needle.is_ascii() {
        // ASCII bytes cannot appear inside a multi-byte UTF-8 character.
        let mut bytes = haystack.bytes();
        return needle
            .bytes()
            .all(|byte| bytes.by_ref().any(|candidate| candidate == byte));
    }
    let mut chars = haystack.chars();
    needle
        .chars()
        .all(|ch| chars.by_ref().any(|candidate| candidate == ch))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn estimated_index_payload<'a>(
        entries: impl Iterator<Item = &'a IndexedSearchPath>,
        names: &[String],
    ) -> usize {
        entries
            .map(|entry| {
                std::mem::size_of::<IndexedSearchPath>() - std::mem::size_of::<PathBuf>()
                    + entry.path.capacity()
            })
            .sum::<usize>()
            + names.len() * std::mem::size_of::<String>()
            + names.iter().map(String::capacity).sum::<usize>()
    }

    #[derive(Debug, Clone)]
    struct UnsharedSearchPath {
        relative: PathBuf,
        path: String,
        name: String,
        depth: usize,
        parent_names: Box<[String]>,
    }

    impl UnsharedSearchPath {
        fn new(relative: PathBuf, is_directory: bool) -> Self {
            let path = relative.to_string_lossy().replace('\\', "/").to_lowercase();
            let name = relative
                .file_name()
                .map(|name| name.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            let depth = path.matches('/').count();
            // Preserve actual path components for exclusions, rather than
            // splitting the normalized search string (literal backslashes on Unix).
            // Directories only participate in Explorer search.
            let parent_names = if is_directory {
                Box::new([]) as Box<[String]>
            } else {
                relative
                    .parent()
                    .into_iter()
                    .flat_map(Path::components)
                    .filter_map(|component| match component {
                        std::path::Component::Normal(name) => {
                            Some(name.to_string_lossy().to_lowercase())
                        }
                        _ => None,
                    })
                    .collect()
            };
            Self {
                relative,
                path,
                name,
                depth,
                parent_names,
            }
        }
    }

    #[test]
    fn indexed_paths_share_only_equal_os_parent_components() {
        let paths = vec![
            PathBuf::from("Root.TXT"),
            PathBuf::from("SRC/\u{039f}\u{03a3}/one.rs"),
            PathBuf::from("SRC/\u{039f}\u{03a3}/two.rs"),
            PathBuf::from("SRC/Other/three.rs"),
            PathBuf::from("SRC/\u{039f}\u{03a3}/four.rs"),
            PathBuf::from(".GIT/info/private.txt"),
            PathBuf::from("SRC/../Leaf/item.rs"),
            PathBuf::from("item.txt"),
        ];
        let (actual, names) = build_indexed_files(paths.iter().cloned());
        assert!(actual[0].parent_names.is_empty());
        assert_eq!(actual[1].parent_names, actual[2].parent_names);
        assert_ne!(actual[2].parent_names, actual[3].parent_names);
        assert_ne!(actual[2].parent_names, actual[4].parent_names);
        for (path, entry) in paths.iter().zip(&actual) {
            let expected = UnsharedSearchPath::new(path.clone(), false);
            assert_eq!(entry.relative, expected.relative);
            assert_eq!(entry.search_path(), expected.path);
            assert_eq!(entry.name(), expected.name);
            assert_eq!(entry.depth, expected.depth);
            assert_eq!(
                &names[entry.parent_names.clone()],
                expected.parent_names.as_ref()
            );
        }
        let directory_entries = build_indexed_directories(paths);
        assert!(directory_entries
            .iter()
            .all(|entry| entry.parent_names.is_empty()));
    }

    #[test]
    #[ignore = "GPUI indexed path construction and payload benchmark"]
    fn benchmark_shared_index_parent_names() {
        use std::time::{Duration, Instant};
        for (label, group_size, depth) in [
            ("wide", 30000, 5),
            ("grouped", 50, 5),
            ("sparse", 1, 5),
            ("root", 30000, 0),
        ] {
            let count = 30000;
            let mut paths = Vec::with_capacity(count);
            for i in 0..count {
                let mut path = PathBuf::new();
                if depth > 0 {
                    path.push(format!("group-{:05}", i / group_size));
                    for component in 1..depth {
                        path.push(format!("Component-{component}-\u{039f}\u{03a3}"));
                    }
                }
                path.push(format!("File-{i:05}.rs"));
                paths.push(path);
            }
            paths.sort();
            let before_rows: Vec<_> = paths
                .iter()
                .cloned()
                .map(|path| UnsharedSearchPath::new(path, false))
                .collect();
            let (after_rows, names) = build_indexed_files(paths.iter().cloned());
            for (old, new) in before_rows.iter().zip(&after_rows) {
                assert_eq!(new.relative, old.relative);
                assert_eq!(new.search_path(), old.path);
                assert_eq!(new.name(), old.name);
                assert_eq!(new.depth, old.depth);
                assert_eq!(&names[new.parent_names.clone()], old.parent_names.as_ref());
            }
            let old_payload: usize = before_rows
                .iter()
                .map(|entry| {
                    std::mem::size_of::<UnsharedSearchPath>() - std::mem::size_of::<PathBuf>()
                        + entry.path.capacity()
                        + entry.name.capacity()
                        + entry.parent_names.len() * std::mem::size_of::<String>()
                        + entry
                            .parent_names
                            .iter()
                            .map(String::capacity)
                            .sum::<usize>()
                })
                .sum();
            let new_payload = estimated_index_payload(after_rows.iter(), &names);
            drop(before_rows);
            drop(after_rows);
            drop(names);
            let mut before = Vec::new();
            let mut after = Vec::new();
            for round in 0..9 {
                for optimized in if round % 2 == 0 {
                    [false, true]
                } else {
                    [true, false]
                } {
                    let start = Instant::now();
                    if optimized {
                        let (actual, names) = build_indexed_files(paths.iter().cloned());
                        after.push(start.elapsed());
                        assert_eq!(actual.len(), count);
                        std::hint::black_box((&actual, &names));
                    } else {
                        let actual: Vec<_> = paths
                            .iter()
                            .cloned()
                            .map(|path| UnsharedSearchPath::new(path, false))
                            .collect();
                        before.push(start.elapsed());
                        assert_eq!(actual.len(), count);
                        std::hint::black_box(&actual);
                    }
                }
            }
            fn median(values: &mut [Duration]) -> f64 {
                values.sort();
                values[values.len() / 2].as_secs_f64() * 1000.0
            }
            let before = median(&mut before);
            let after = median(&mut after);
            println!("shared index {label} rows={count} before_ms={before:.3} after_ms={after:.3} speedup={:.3}x old_payload={old_payload} new_payload={new_payload}",before/after);
        }
    }
    // Independent character-by-character oracle for the optimized matcher.
    fn reference_subsequence(needle: &str, haystack: &str) -> bool {
        let mut chars = haystack.chars();
        needle.chars().all(|ch| chars.by_ref().any(|c| c == ch))
    }

    #[test]
    fn shared_filename_and_subsequence_preserve_special_paths() {
        let paths = [
            "root.txt",
            "SRC/FILE.RS",
            "src/\u{039f}\u{03a3}.txt",
            "src/\u{0130}tem",
            "src/中文-\u{1f680}.md",
            "src/a/.",
            "src/a/",
            ".",
            "src//file.txt",
            "src/part\\name.rs",
        ];
        for raw in paths {
            let path = PathBuf::from(raw);
            let expected = UnsharedSearchPath::new(path.clone(), false);
            let row = IndexedSearchPath::new(path, 0..0);
            assert_eq!(row.search_path(), expected.path, "{raw}");
            assert_eq!(row.name(), expected.name, "{raw}");
            assert_eq!(row.depth, expected.depth, "{raw}");
            assert!(row.matches_mask(search_byte_mask(&expected.path)));
            assert!(row.matches_mask(search_byte_mask(&expected.name)));
            for needle in [
                "",
                "rs",
                "sf",
                "中",
                "文\u{1f680}",
                "a\\",
                "i\u{0307}",
                "\u{03bf}\u{03c2}",
                "zzzz",
                "\u{1f680}\u{1f680}",
            ] {
                assert_eq!(
                    is_subsequence(needle, row.search_path()),
                    reference_subsequence(needle, &expected.path),
                    "{needle:?} {raw:?}"
                );
            }
        }
    }

    // Test oracle: the pre-optimization search methods on the original
    // raw PathBuf index. Keep scores, sort and exclusion rules independent.
    struct LegacyIndex {
        root: PathBuf,
        files: Vec<PathBuf>,
        directories: Vec<PathBuf>,
    }

    impl LegacyIndex {
        fn search_with_exclusions(
            &self,
            query: &str,
            limit: usize,
            excluded_directory_names: &[String],
        ) -> Vec<PathBuf> {
            let query = query.trim().to_lowercase().replace('\\', "/");
            let words: Vec<_> = query.split_whitespace().filter(|s| !s.is_empty()).collect();
            let excluded = excluded_directory_names
                .iter()
                .map(|name| name.to_lowercase())
                .collect::<std::collections::HashSet<_>>();
            let mut matches: Vec<_> = self
                .files
                .iter()
                .filter(|relative| {
                    !relative.parent().is_some_and(|parent| {
                        parent.components().any(|component| {
                            if let std::path::Component::Normal(name) = component {
                                let lowercase = name.to_string_lossy().to_lowercase();
                                excluded.contains(&lowercase)
                                    || matches!(lowercase.as_str(), ".git" | ".hg" | ".svn")
                            } else {
                                false
                            }
                        })
                    })
                })
                .filter_map(|relative| {
                    let path = relative.to_string_lossy().replace('\\', "/").to_lowercase();
                    let name = relative.file_name()?.to_string_lossy().to_lowercase();
                    let mut score = 0;
                    for word in &words {
                        if name == *word {
                            score += 1000;
                        } else if name.starts_with(word) {
                            score += 650;
                        } else if name.contains(word) {
                            score += 400;
                        } else if path.contains(word) {
                            score += 200;
                        } else if reference_subsequence(word, &path) {
                            score += 60;
                        } else {
                            return None;
                        }
                    }
                    // Prefer shallow paths when scores are otherwise equal.
                    Some((score, path.matches('/').count(), relative))
                })
                .collect();
            matches.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)).then(a.2.cmp(b.2)));
            matches
                .into_iter()
                .take(limit.min(60))
                .map(|(_, _, relative)| self.root.join(relative))
                .collect()
        }
        /// The original Flutter Explorer filter searches files and directories
        /// across the project even when their ancestors are collapsed. Unlike
        /// Ctrl+P, this includes folders and caps the list at 200 results.
        fn search_explorer(&self, query: &str, limit: usize) -> Vec<ExplorerSearchHit> {
            let query = query.trim().to_lowercase().replace('\\', "/");
            if query.is_empty() {
                return Vec::new();
            }
            let words: Vec<_> = query.split_whitespace().filter(|s| !s.is_empty()).collect();
            let mut matches = self
                .directories
                .iter()
                .map(|path| (path, true))
                .chain(self.files.iter().map(|path| (path, false)))
                .filter_map(|(relative, is_directory)| {
                    let path = relative.to_string_lossy().replace('\\', "/").to_lowercase();
                    let name = relative.file_name()?.to_string_lossy().to_lowercase();
                    let mut score = 0;
                    for word in &words {
                        if name == *word {
                            score += 1000;
                        } else if name.starts_with(word) {
                            score += 650;
                        } else if name.contains(word) {
                            score += 400;
                        } else if path.contains(word) {
                            score += 200;
                        } else if reference_subsequence(word, &path) {
                            score += 60;
                        } else {
                            return None;
                        }
                    }
                    Some((score, path.matches('/').count(), relative, is_directory))
                })
                .collect::<Vec<_>>();
            matches.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)).then(a.2.cmp(b.2)));
            matches
                .into_iter()
                .take(limit.min(200))
                .map(|(_, _, relative, is_directory)| ExplorerSearchHit {
                    path: self.root.join(relative),
                    is_directory,
                })
                .collect()
        }
    }

    impl WorkspaceFileIndex {
        fn scan_before_parallel_visibility(
            root: &Path,
            options: ExplorerVisibilityOptions,
            limits: IndexScanLimits,
        ) -> io::Result<Self> {
            let root = dunce::canonicalize(root)?;
            if !root.is_dir() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "Not a workspace",
                ));
            }
            let visibility = ExplorerVisibility::new(&root, options);
            let mut stack = vec![(root.clone(), 0)];
            let mut files = Vec::new();
            let mut directories = Vec::new();
            let mut visited = 0;
            let mut truncated = false;
            while let Some((directory, depth)) = stack.pop() {
                let entries = match fs::read_dir(&directory) {
                    Ok(entries) => entries,
                    Err(error) if error.kind() == io::ErrorKind::PermissionDenied => continue,
                    Err(error) => return Err(error),
                };
                for entry in entries {
                    let entry = entry?;
                    visited += 1;
                    if visited > limits.visits {
                        truncated = true;
                        break;
                    }
                    let kind = entry.file_type()?;
                    // Never follow directory or file symlinks out of the workspace.
                    if kind.is_symlink() {
                        continue;
                    }
                    if !kind.is_dir() && !kind.is_file() {
                        continue;
                    }
                    let path = entry.path();
                    if !visibility.includes_entry_at_path(&entry, &path, kind.is_dir()) {
                        continue;
                    }
                    if kind.is_dir() {
                        directories.push(path.strip_prefix(&root).unwrap().to_path_buf());
                    }
                    if kind.is_dir() && depth < limits.depth {
                        stack.push((path, depth + 1));
                    } else if kind.is_file() {
                        files.push(path.strip_prefix(&root).unwrap().to_path_buf());
                        if files.len() >= limits.files {
                            truncated = true;
                            break;
                        }
                    }
                }
                if truncated {
                    break;
                }
            }
            files.sort();
            directories.sort();
            Ok(Self::from_paths(root, files, directories, truncated))
        }
    }

    fn scan_fixture(count: usize, many_directories: bool) -> tempfile::TempDir {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        git2::Repository::init(root).unwrap();
        fs::write(root.join(".gitignore"), "*.tmp\nignored-dir/\n!keep.tmp\n").unwrap();
        for name in ["src/deep", "ignored-dir", "node_modules", "other/deep/more"] {
            fs::create_dir_all(root.join(name)).unwrap();
            fs::write(root.join(name).join("nested.rs"), "fixture").unwrap();
        }
        fs::write(root.join("src/.gitignore"), "*.rs\n!keep.rs\n").unwrap();
        fs::write(root.join("src/keep.rs"), "fixture").unwrap();
        fs::write(root.join("src/keep.tmp"), "fixture").unwrap();
        fs::write(root.join("src/\u{4e2d}\u{6587}.txt"), "fixture").unwrap();
        let groups = if many_directories { 12 } else { 1 };
        for group in 0..groups {
            fs::create_dir_all(root.join(format!("src/deep/group-{group:02}"))).unwrap();
        }
        for index in 0..count {
            let extension = match index % 5 {
                0 => "tmp",
                1 => "rs",
                _ => "txt",
            };
            let path = root.join(format!(
                "src/deep/group-{:02}/file-{index:05}.{extension}",
                index % groups
            ));
            fs::write(path, "fixture").unwrap();
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(root.join("src"), root.join("alias")).unwrap();
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .attributes(0x2)
                .open(root.join("src/hidden.txt"))
                .unwrap();
        }
        temp
    }

    fn assert_scan_parity(before: &WorkspaceFileIndex, after: &WorkspaceFileIndex) {
        assert_eq!(before.root, after.root);
        assert_eq!(before.truncated, after.truncated);
        assert_eq!(
            before
                .files
                .iter()
                .map(|row| &row.relative)
                .collect::<Vec<_>>(),
            after
                .files
                .iter()
                .map(|row| &row.relative)
                .collect::<Vec<_>>()
        );
        assert_eq!(
            before
                .directories
                .iter()
                .map(|row| &row.relative)
                .collect::<Vec<_>>(),
            after
                .directories
                .iter()
                .map(|row| &row.relative)
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn parallel_scan_matches_previous_index_order_and_limits() {
        let root = scan_fixture(1450, true);
        for show_ignored in [false, true] {
            for show_hidden in [false, true] {
                let options = ExplorerVisibilityOptions {
                    show_ignored,
                    show_hidden,
                };
                for limits in [
                    IndexScanLimits {
                        files: 1,
                        visits: 75000,
                        depth: 20,
                    },
                    IndexScanLimits {
                        files: 129,
                        visits: 75000,
                        depth: 20,
                    },
                    IndexScanLimits {
                        files: 300,
                        visits: 127,
                        depth: 20,
                    },
                    IndexScanLimits {
                        files: 300,
                        visits: 1024,
                        depth: 20,
                    },
                    IndexScanLimits {
                        files: 30000,
                        visits: 75000,
                        depth: 0,
                    },
                    IndexScanLimits {
                        files: 30000,
                        visits: 75000,
                        depth: 2,
                    },
                    IndexScanLimits::default(),
                ] {
                    let before = WorkspaceFileIndex::scan_before_parallel_visibility(
                        root.path(),
                        options,
                        limits,
                    )
                    .unwrap();
                    let after =
                        WorkspaceFileIndex::scan_with_limits(root.path(), options, limits, Some(4))
                            .unwrap();
                    assert_scan_parity(&before, &after);
                    for query in ["file", "keep", "group", "\u{4e2d}\u{6587}", "ignored"] {
                        assert_eq!(before.search(query, 60), after.search(query, 60));
                        assert_eq!(
                            before.search_explorer(query, 200),
                            after.search_explorer(query, 200)
                        );
                    }
                }
            }
        }
        let options = ExplorerVisibilityOptions::default();
        let previous = WorkspaceFileIndex::scan_with_options(root.path(), options).unwrap();
        fs::write(root.path().join("src/.gitignore"), "*.txt\n!keep.txt\n").unwrap();
        let after = WorkspaceFileIndex::scan_with_options(root.path(), options).unwrap();
        let expected = WorkspaceFileIndex::scan_before_parallel_visibility(
            root.path(),
            options,
            IndexScanLimits::default(),
        )
        .unwrap();
        assert_scan_parity(&expected, &after);
        assert_ne!(previous.total(), after.total());
    }

    fn small_directory_fixture(groups: usize, rows: usize, nested: bool) -> tempfile::TempDir {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        git2::Repository::init(root).unwrap();
        fs::write(root.join(".gitignore"), "*.tmp\n!keep.tmp\n").unwrap();
        let parent = if nested {
            root.join("src/one/two/three")
        } else {
            root.join("src")
        };
        fs::create_dir_all(&parent).unwrap();
        for group in 0..groups {
            let directory = parent.join(format!("group-{group:03}"));
            fs::create_dir(&directory).unwrap();
            for i in 0..rows {
                let ext = if i % 5 == 0 { "tmp" } else { "txt" };
                fs::write(directory.join(format!("file-{i:04}.{ext}")), "fixture").unwrap();
            }
        }
        temp
    }

    #[test]
    fn small_directory_index_threshold_preserves_dfs_and_cap_results() {
        let root = small_directory_fixture(12, 65, true);
        for show_ignored in [false, true] {
            for show_hidden in [false, true] {
                let options = ExplorerVisibilityOptions {
                    show_ignored,
                    show_hidden,
                };
                for (files, visits, depth) in [
                    (31, 75000, 20),
                    (32, 75000, 20),
                    (33, 75000, 20),
                    (64, 75000, 20),
                    (127, 75000, 20),
                    (30000, 31, 20),
                    (30000, 32, 20),
                    (30000, 128, 20),
                    (30000, 75000, 3),
                    (30000, 75000, 20),
                ] {
                    let limits = IndexScanLimits {
                        files,
                        visits,
                        depth,
                    };
                    let expected = WorkspaceFileIndex::scan_with_threshold(
                        root.path(),
                        options,
                        limits,
                        Some(4),
                        128,
                    )
                    .unwrap();
                    let actual =
                        WorkspaceFileIndex::scan_with_limits(root.path(), options, limits, Some(4))
                            .unwrap();
                    assert_scan_parity(&expected, &actual);
                    let serial = WorkspaceFileIndex::scan_before_parallel_visibility(
                        root.path(),
                        options,
                        limits,
                    )
                    .unwrap();
                    assert_scan_parity(&serial, &actual);
                }
            }
        }
    }
    #[test]
    #[ignore = "small directory parallel threshold benchmark"]
    fn benchmark_small_directory_parallel_threshold() {
        use std::time::Instant;
        for (groups, rows, nested) in [
            (32, 16, false),
            (32, 32, true),
            (24, 64, true),
            (16, 96, true),
            (12, 127, true),
            (6, 512, true),
        ] {
            let root = small_directory_fixture(groups, rows, nested);
            let options = ExplorerVisibilityOptions {
                show_ignored: false,
                show_hidden: true,
            };
            let limits = IndexScanLimits::default();
            let expected =
                WorkspaceFileIndex::scan_with_threshold(root.path(), options, limits, Some(4), 128)
                    .unwrap();
            let thresholds = [128, 64, 32];
            let mut timings = [Vec::new(), Vec::new(), Vec::new()];
            for round in 0..5 {
                for offset in 0..3 {
                    let i = (round + offset) % 3;
                    let start = Instant::now();
                    let actual = WorkspaceFileIndex::scan_with_threshold(
                        root.path(),
                        options,
                        limits,
                        Some(4),
                        thresholds[i],
                    )
                    .unwrap();
                    let elapsed = start.elapsed();
                    assert_scan_parity(&expected, &actual);
                    timings[i].push(elapsed);
                }
            }
            let mut medians = [0.0; 3];
            for (i, values) in timings.iter_mut().enumerate() {
                values.sort();
                medians[i] = values[values.len() / 2].as_secs_f64() * 1000.0;
            }
            println!("small dirs groups={groups} rows={rows} nested={nested} indexed={} threshold128={:.3} threshold64={:.3} threshold32={:.3}", expected.total(), medians[0], medians[1], medians[2]);
        }
    }
    #[test]
    #[ignore = "actual GPUI file index filesystem benchmark"]
    fn benchmark_parallel_workspace_file_index() {
        use std::time::{Duration, Instant};
        for (count, many_directories) in [(1500, false), (6000, false), (6000, true)] {
            let root = scan_fixture(count, many_directories);
            for (show_ignored, show_hidden) in [(false, false), (false, true), (true, true)] {
                let options = ExplorerVisibilityOptions {
                    show_ignored,
                    show_hidden,
                };
                let limits = IndexScanLimits::default();
                let expected = WorkspaceFileIndex::scan_before_parallel_visibility(
                    root.path(),
                    options,
                    limits,
                )
                .unwrap();
                assert_scan_parity(
                    &expected,
                    &WorkspaceFileIndex::scan_with_options(root.path(), options).unwrap(),
                );
                let mut before = Vec::new();
                let mut after = Vec::new();
                for round in 0..7 {
                    for optimized in if round % 2 == 0 {
                        [false, true]
                    } else {
                        [true, false]
                    } {
                        let start = Instant::now();
                        let actual = if optimized {
                            WorkspaceFileIndex::scan_with_options(root.path(), options)
                        } else {
                            WorkspaceFileIndex::scan_before_parallel_visibility(
                                root.path(),
                                options,
                                limits,
                            )
                        }
                        .unwrap();
                        let elapsed = start.elapsed();
                        assert_scan_parity(&expected, &actual);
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
                println!("GPUI file index entries={count} distributed={many_directories} show_ignored={show_ignored} show_hidden={show_hidden} indexed={} before_ms={before:.3} after_ms={after:.3} speedup={:.2}x", expected.total(), before / after);
            }
        }
    }
    fn synthetic_pair(count: usize) -> (LegacyIndex, WorkspaceFileIndex) {
        let root = PathBuf::from("fixture");
        let mut files = Vec::with_capacity(count);
        let mut directories = Vec::new();
        for index in 0..count {
            let group = match index % 11 {
                0 => ".svn",
                1 => ".hg",
                2 => ".git",
                3 => "Generated",
                _ => "Packages",
            };
            let dir = PathBuf::from(group)
                .join(format!("Feature-{:03}", index % 137))
                .join("src");
            let name = match index % 7 {
                0 => format!("TestSearch-{index:05}.rs"),
                1 => format!("testsearch-{index:05}.rs"),
                2 => format!("中文-{index:05}.ts"),
                3 => format!("\u{0130}tem-{index:05}.txt"),
                4 => format!("emoji-\u{1f680}-{index:05}.md"),
                5 => format!("Read Me-{index:05}.md"),
                _ => format!("main-{index:05}.rs"),
            };
            files.push(dir.join(name));
            directories.push(dir);
        }
        files.sort();
        directories.sort();
        directories.dedup();
        let index = WorkspaceFileIndex::from_paths(
            root.clone(),
            files.iter().cloned(),
            directories.iter().cloned(),
            false,
        );
        let legacy = LegacyIndex {
            root,
            files,
            directories,
        };
        (legacy, index)
    }

    #[test]
    fn incremental_search_memo_preserves_full_candidates_and_invalidates_safely() {
        let root = PathBuf::from("fixture");
        let mut files: Vec<_> = (0..300)
            .map(|id| PathBuf::from(format!("src/test-{id:03}.rs")))
            .collect();
        files.extend([
            PathBuf::from("generated/test-unique.rs"),
            PathBuf::from("src/test-unique.rs"),
            PathBuf::from("src/\u{039f}\u{03a3}A.txt"),
            PathBuf::from("src/\u{039f}\u{03a3}.txt"),
            PathBuf::from("src/中文-文件.rs"),
        ]);
        files.sort();
        let directories = vec![PathBuf::from("generated"), PathBuf::from("src")];
        let legacy = LegacyIndex {
            root: root.clone(),
            files: files.clone(),
            directories: directories.clone(),
        };
        let index = WorkspaceFileIndex::from_paths(root.clone(), files, directories, false);
        let exclusions = vec!["generated".to_owned()];
        // The displayed top 1 cannot contain the later unique match.
        assert_eq!(
            index.search_with_exclusions("test", 1, &exclusions),
            legacy.search_with_exclusions("test", 1, &exclusions)
        );
        assert_eq!(
            index
                .quick_open_memo
                .lock()
                .unwrap()
                .as_ref()
                .unwrap()
                .candidates
                .as_ref()
                .unwrap()
                .count,
            301
        );
        for (query, limit, excluded) in [
            ("test-u", 1, exclusions.as_slice()),
            ("test-unique", 60, exclusions.as_slice()),
            ("test-unique", 60, &[][..]),
            ("test", 1, &[][..]),
            ("test", 60, &[][..]),
            ("TEST", 3, &[][..]),
            ("test rs", 3, &[][..]),
            ("src\\test", 60, &[][..]),
            ("src/test-", 60, &[][..]),
            ("\u{039f}\u{03a3}", 60, &[][..]),
            ("\u{039f}\u{03a3}A", 60, &[][..]),
            ("中文", 60, &[][..]),
            ("中文-文", 60, &[][..]),
            ("", 60, &[][..]),
        ] {
            assert_eq!(
                index.search_with_exclusions(query, limit, excluded),
                legacy.search_with_exclusions(query, limit, excluded),
                "{query:?}"
            );
            assert_eq!(
                index.search_explorer(query, limit),
                legacy.search_explorer(query, limit),
                "{query:?}"
            );
        }
        // Both interfaces own independent cache keys and candidate sets.
        assert_eq!(
            index.search_explorer("test", 200),
            legacy.search_explorer("test", 200)
        );
        assert_eq!(
            index.search_with_exclusions("test", 60, &exclusions),
            legacy.search_with_exclusions("test", 60, &exclusions)
        );
        assert_eq!(
            index.search_explorer("test-unique", 200),
            legacy.search_explorer("test-unique", 200)
        );
        assert_eq!(
            index
                .clone()
                .search_with_exclusions("test-u", 60, &exclusions),
            legacy.search_with_exclusions("test-u", 60, &exclusions)
        );
        let refreshed = WorkspaceFileIndex::from_paths(
            root.clone(),
            [PathBuf::from("new/test-unique.rs")],
            [],
            false,
        );
        assert_eq!(
            refreshed.search_with_exclusions("test-unique", 60, &exclusions),
            vec![root.join("new/test-unique.rs")]
        );
    }

    #[test]
    fn broad_search_memo_preserves_all_candidate_bits() {
        let root = PathBuf::from("fixture");
        let mut files: Vec<_> = (0..9000)
            .map(|id| PathBuf::from(format!("src/test-{id:05}.rs")))
            .collect();
        files.push(PathBuf::from("src/test-zzunique.rs"));
        let index = WorkspaceFileIndex::from_paths(root.clone(), files, [], false);
        assert_eq!(index.search_explorer("test", 1).len(), 1);
        assert!(index
            .explorer_memo
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .candidates
            .as_ref()
            .is_some_and(|set| set.count == 9001));
        assert_eq!(
            index.search_explorer("test-zzunique", 200),
            vec![ExplorerSearchHit {
                path: root.join("src/test-zzunique.rs"),
                is_directory: false
            }]
        );
        assert_eq!(index.search_with_exclusions("test", 1, &[]).len(), 1);
        assert!(index
            .quick_open_memo
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .candidates
            .as_ref()
            .is_some_and(|set| set.count == 9001));
        assert_eq!(
            index.search_with_exclusions("test-zzunique", 60, &[]),
            vec![root.join("src/test-zzunique.rs")]
        );
        assert!(index.search_explorer("nothing", 200).is_empty());
        assert_eq!(
            index
                .explorer_memo
                .lock()
                .unwrap()
                .as_ref()
                .unwrap()
                .candidates
                .as_ref()
                .map(|set| set.count),
            Some(0)
        );
        assert!(index.search_explorer("nothingmore", 200).is_empty());
        assert_eq!(index.search_explorer("test-zzunique", 1).len(), 1);
    }

    #[test]
    fn search_byte_mask_matches_scalar_reference() {
        let text = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789/\\ 中文\u{0130}\u{039f}\u{03a3}\u{1f680}";
        for (end, _) in text
            .char_indices()
            .chain(std::iter::once((text.len(), ' ')))
        {
            for (start, _) in text[..end]
                .char_indices()
                .chain(std::iter::once((end, ' ')))
            {
                let part = &text[start..end];
                let reference = part
                    .bytes()
                    .fold(0u64, |mask, byte| mask | 1u64.rotate_left(u32::from(byte)));
                assert_eq!(search_byte_mask(part), reference);
            }
        }
    }

    #[test]
    fn cached_search_matches_legacy_full_sort_across_queries_and_limits() {
        let (legacy, index) = synthetic_pair(2400);
        let queries = [
            "",
            " ",
            "src",
            "TESTSEARCH",
            "tssr",
            "中文",
            "i\u{0307}tem",
            "\u{1f680}",
            "Packages\\Feature-012",
            "test rs",
            "read me",
            "zzzzmissing",
        ];
        for query in queries {
            for limit in [0, 1, 17, 60, 200, 999] {
                for exclusions in [
                    vec![],
                    vec!["PACKAGES".to_owned()],
                    vec!["generated".to_owned(), "feature-012".to_owned()],
                ] {
                    assert_eq!(
                        legacy.search_with_exclusions(query, limit, &exclusions),
                        index.search_with_exclusions(query, limit, &exclusions),
                        "quick open query={query:?} limit={limit} exclusions={exclusions:?}",
                    );
                }
                assert_eq!(
                    legacy.search_explorer(query, limit),
                    index.search_explorer(query, limit),
                    "explorer query={query:?} limit={limit}",
                );
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn cached_exclusions_do_not_split_literal_backslashes_in_unix_names() {
        let root = PathBuf::from("fixture");
        let files = vec![
            PathBuf::from("literal\\generated/find.rs"),
            PathBuf::from("generated/find.rs"),
        ];
        let index =
            WorkspaceFileIndex::from_paths(root.clone(), files.iter().cloned(), Vec::new(), false);
        let legacy = LegacyIndex {
            root,
            files,
            directories: Vec::new(),
        };
        let excluded = vec!["generated".to_owned()];
        assert_eq!(
            legacy.search_with_exclusions("find", 20, &excluded),
            index.search_with_exclusions("find", 20, &excluded)
        );
        assert_eq!(index.search_with_exclusions("find", 20, &excluded).len(), 1);
    }

    #[test]
    #[ignore = "synthetic in-memory search performance benchmark"]
    fn benchmark_cached_gpui_search_top_matches() {
        use std::time::{Duration, Instant};
        let (legacy, index) = synthetic_pair(30_000);
        let queries = [
            "",
            "src",
            "tssr",
            "中文",
            "Packages\\Feature-012",
            "test rs",
            "zzzzmissing",
        ];
        let excluded = vec!["generated".to_owned(), "feature-012".to_owned()];
        let expected_quick: Vec<_> = queries
            .iter()
            .map(|query| legacy.search_with_exclusions(query, 60, &excluded))
            .collect();
        let expected_explorer: Vec<_> = queries
            .iter()
            .map(|query| legacy.search_explorer(query, 200))
            .collect();
        for (i, query) in queries.iter().enumerate() {
            assert_eq!(
                expected_quick[i],
                index.search_with_exclusions(query, 60, &excluded)
            );
            assert_eq!(expected_explorer[i], index.search_explorer(query, 200));
        }
        fn median(values: &mut [Duration]) -> f64 {
            values.sort();
            values[values.len() / 2].as_secs_f64() * 1000.0
        }
        for explorer in [false, true] {
            let mut old = Vec::new();
            let mut new = Vec::new();
            for sample in 0..7 {
                for optimized in if sample % 2 == 0 {
                    [false, true]
                } else {
                    [true, false]
                } {
                    let started = Instant::now();
                    if explorer {
                        let actual: Vec<_> = queries
                            .iter()
                            .map(|query| {
                                if optimized {
                                    index.search_explorer(query, 200)
                                } else {
                                    legacy.search_explorer(query, 200)
                                }
                            })
                            .collect();
                        let elapsed = started.elapsed();
                        assert_eq!(actual, expected_explorer);
                        if optimized {
                            new.push(elapsed);
                        } else {
                            old.push(elapsed);
                        }
                    } else {
                        let actual: Vec<_> = queries
                            .iter()
                            .map(|query| {
                                if optimized {
                                    index.search_with_exclusions(query, 60, &excluded)
                                } else {
                                    legacy.search_with_exclusions(query, 60, &excluded)
                                }
                            })
                            .collect();
                        let elapsed = started.elapsed();
                        assert_eq!(actual, expected_quick);
                        if optimized {
                            new.push(elapsed);
                        } else {
                            old.push(elapsed);
                        }
                    }
                }
            }
            let old = median(&mut old);
            let new = median(&mut new);
            println!("GPUI search explorer={explorer} files={} dirs={} queries={} old_ms={old:.3} new_ms={new:.3} speedup={:.2}x", index.files.len(), index.directories.len(), queries.len(), old/new);
        }
        let mut construction = Vec::new();
        for _ in 0..7 {
            let started = Instant::now();
            let (files, names) = build_indexed_files(legacy.files.iter().cloned());
            let dirs = build_indexed_directories(legacy.directories.iter().cloned());
            construction.push(started.elapsed());
            std::hint::black_box(&names);
            assert_eq!(files.len(), index.files.len());
            assert_eq!(dirs.len(), index.directories.len());
        }
        let payload_bytes = estimated_index_payload(
            index.files.iter().chain(&index.directories),
            &index.parent_names,
        );
        println!(
            "GPUI cached index construction_ms={:.3} estimated_extra_payload_bytes={payload_bytes}",
            median(&mut construction)
        );
    }

    #[test]
    fn filtered_results_and_quick_open_follow_ignored_visibility_mode() {
        let root = tempfile::tempdir().unwrap();
        git2::Repository::init(root.path()).unwrap();
        fs::write(root.path().join(".gitignore"), "ignored/\n*.tmp\n").unwrap();
        fs::create_dir(root.path().join("ignored")).unwrap();
        fs::write(root.path().join("ignored/file.rs"), "ignore").unwrap();
        fs::write(root.path().join("something.tmp"), "ignore").unwrap();
        fs::write(root.path().join("kept.rs"), "keep").unwrap();
        let hidden = WorkspaceFileIndex::scan(root.path()).unwrap();
        assert_eq!(hidden.search("kept", 20).len(), 1);
        assert!(hidden.search("file", 20).is_empty());
        assert!(hidden.search_explorer("ignored", 20).is_empty());
        let visible = WorkspaceFileIndex::scan_with_options(
            root.path(),
            ExplorerVisibilityOptions {
                show_hidden: true,
                show_ignored: true,
            },
        )
        .unwrap();
        assert_eq!(visible.search("file", 20).len(), 1);
        assert_eq!(visible.search_explorer("ignored", 20).len(), 2);
        // When hidden files are explicitly enabled, .gitignore is a valid
        // searchable file. Only .git control metadata must stay excluded.
        let git_hits = visible.search_explorer(".git", 200);
        assert!(git_hits
            .iter()
            .any(|entry| entry.path.ends_with(".gitignore")));
        assert!(git_hits.iter().all(|entry| {
            entry
                .path
                .strip_prefix(visible.root())
                .unwrap()
                .components()
                .all(|component| component.as_os_str() != std::ffi::OsStr::new(".git"))
        }));
    }

    #[test]
    fn ctrl_p_excludes_host_names_but_explorer_search_still_finds_visible_files() {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir_all(root.path().join("packages/MyNested")).unwrap();
        fs::create_dir_all(root.path().join("src")).unwrap();
        fs::create_dir_all(root.path().join("generated")).unwrap();
        fs::create_dir_all(root.path().join(".svn/private")).unwrap();
        fs::write(root.path().join("packages/MyNested/find.rs"), "code").unwrap();
        fs::write(root.path().join("src/find.rs"), "code").unwrap();
        fs::write(root.path().join("generated/find.rs"), "code").unwrap();
        fs::write(root.path().join(".svn/private/find.rs"), "code").unwrap();
        let index = WorkspaceFileIndex::scan_with_options(
            root.path(),
            ExplorerVisibilityOptions {
                show_hidden: true,
                show_ignored: true,
            },
        )
        .unwrap();
        let excluded = vec!["PACKAGES".to_owned(), "generated".to_owned()];
        let matches = index.search_with_exclusions("find", 18, &excluded);
        assert_eq!(matches.len(), 1);
        assert!(matches[0].ends_with("src/find.rs"));
        // Explorer's independent search is not filtered by Ctrl+P exclusions.
        let explorer = index.search_explorer("find", 40);
        assert!(explorer
            .iter()
            .any(|hit| hit.path.ends_with("packages/MyNested/find.rs")));
        assert!(explorer
            .iter()
            .any(|hit| hit.path.ends_with("generated/find.rs")));
        let cleared = index.search_with_exclusions("find", 18, &[]);
        assert_eq!(cleared.len(), 3);
        assert!(cleared
            .iter()
            .all(|path| !path.to_string_lossy().contains(".svn")));
        // Config changes take effect without rescanning Explorer's index.
        assert!(index
            .search_with_exclusions("find", 18, &["src".to_owned()])
            .iter()
            .any(|path| path.ends_with("generated/find.rs")));
    }

    #[test]
    fn finds_nested_unicode_and_fuzzy_names_without_indexing_generated_dirs() {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir_all(root.path().join("src/nested")).unwrap();
        fs::create_dir_all(root.path().join("node_modules/hidden")).unwrap();
        fs::write(root.path().join("src/nested/女主角.ts"), b"test").unwrap();
        fs::write(root.path().join("src/nested/TestSearch.rs"), b"test").unwrap();
        fs::write(root.path().join("node_modules/hidden/nope.ts"), b"test").unwrap();
        let index = WorkspaceFileIndex::scan(root.path()).unwrap();
        assert_eq!(index.total(), 2);
        assert_eq!(index.search("女主", 10).len(), 1);
        assert_eq!(index.search("tssr", 10).len(), 1);
        assert!(index.search("nope", 10).is_empty());
        assert_eq!(index.search("missing", 10).len(), 0);
        let filter = index.search_explorer("src", 200);
        assert!(filter
            .iter()
            .any(|entry| entry.is_directory && entry.path.ends_with("src")));
        assert!(filter
            .iter()
            .any(|entry| entry.is_directory && entry.path.ends_with("src/nested")));
        assert_eq!(index.search_explorer("女主", 200).len(), 1);
        assert!(index.search_explorer("node_modules", 200).is_empty());
        assert!(index.search_explorer(" ", 200).is_empty());
        assert_eq!(index.search_explorer("src", 1).len(), 1);
    }
}
