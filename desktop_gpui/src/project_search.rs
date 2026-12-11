//! Bounded, read-only, case-sensitive literal content search, independent of GPUI.
//! Run on a background worker. Results describe disk contents, not unsaved edits.
//! Paths are checked before traversal/read; this is not an atomic filesystem
//! snapshot or a sandbox against concurrent hostile directory replacement.

use std::collections::{BTreeMap, HashSet};
use std::fs::{self, File, Metadata};
use std::io::{self, Read};
use std::ops::Range;
use std::path::{Component, Path, PathBuf};

const MAX_QUERY_BYTES: usize = 4096;
const MAX_SNIPPET_CHARS: usize = 240;

/// Shared read-only search and replacement matching options.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContentSearchOptions {
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub regex: bool,
}

impl Default for ContentSearchOptions {
    fn default() -> Self {
        Self { case_sensitive: true, whole_word: false, regex: false }
    }
}

impl ContentSearchOptions {
    pub fn classic() -> Self {
        Self { case_sensitive: false, ..Self::default() }
    }

    pub(crate) fn matcher(self, query: &str) -> io::Result<Option<regex::Regex>> {
        if query.is_empty() || self == Self::default() {
            return Ok(None);
        }
        let pattern = if self.regex { query.to_owned() } else { regex::escape(query) };
        let pattern = if self.whole_word { format!(r"\b(?:{pattern})\b") } else { pattern };
        regex::RegexBuilder::new(&pattern)
            .case_insensitive(!self.case_sensitive)
            .size_limit(2 * 1024 * 1024)
            .dfa_size_limit(2 * 1024 * 1024)
            .build()
            .map(Some)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, format!("Invalid search pattern: {error}")))
    }
}


/// Classic-style path filters shared by read-only search and immutable replacement previews.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchPathFilters {
    pub include: String,
    pub exclude: String,
    pub include_ignored: bool,
}

struct CompiledPathFilters {
    include: Option<globset::GlobSet>,
    exclude: Option<globset::GlobSet>,
    include_ignored: bool,
}

impl SearchPathFilters {
    fn compile(&self) -> io::Result<CompiledPathFilters> {
        Ok(CompiledPathFilters {
            include: compile_search_globs(&self.include)?,
            exclude: compile_search_globs(&self.exclude)?,
            include_ignored: self.include_ignored,
        })
    }
}

fn compile_search_globs(patterns: &str) -> io::Result<Option<globset::GlobSet>> {
    // Same comma-separated syntax and escaped comma semantics as Classic.
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut chars = patterns.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\\' && chars.peek() == Some(&',') {
            current.push(',');
            chars.next();
        } else if ch == ',' {
            parts.push(std::mem::take(&mut current));
        } else {
            current.push(ch);
        }
    }
    parts.push(current);
    let mut builder = globset::GlobSetBuilder::new();
    let mut any = false;
    for pattern in parts.iter().map(|p| p.trim()).filter(|p| !p.is_empty()) {
        let normalized = pattern.replace('\\', "/");
        for glob in std::iter::once(normalized.clone())
            .chain((!normalized.contains('/')).then(|| format!("**/{normalized}")))
        {
            builder.add(globset::Glob::new(&glob).map_err(|err|
                io::Error::new(io::ErrorKind::InvalidInput, format!("Invalid path pattern: {err}")))?);
        }
        any = true;
    }
    if !any { return Ok(None); }
    builder.build().map(Some).map_err(|err|
        io::Error::new(io::ErrorKind::InvalidInput, format!("Invalid path pattern: {err}")))
}

/// Callers may lower limits. Values above the defaults are clamped to them.
#[derive(Debug, Clone, Copy)]
pub struct SearchLimits {
    pub max_entries: usize,
    pub max_files: usize,
    pub max_results: usize,
    pub max_file_bytes: usize,
    pub max_total_bytes: usize,
    /// Root files are at depth zero.
    pub max_depth: usize,
}

impl Default for SearchLimits {
    fn default() -> Self {
        Self {
            max_entries: 75_000,
            max_files: 10_000,
            max_results: 1000,
            max_file_bytes: 256 * 1024,
            max_total_bytes: 32 * 1024 * 1024,
            max_depth: 20,
        }
    }
}

impl SearchLimits {
    fn bounded(self) -> Self {
        let cap = Self::default();
        Self {
            max_entries: self.max_entries.min(cap.max_entries),
            max_files: self.max_files.min(cap.max_files),
            max_results: self.max_results.min(cap.max_results),
            max_file_bytes: self.max_file_bytes.min(cap.max_file_bytes),
            max_total_bytes: self.max_total_bytes.min(cap.max_total_bytes),
            max_depth: self.max_depth.min(cap.max_depth),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentMatch {
    /// Workspace-relative path; revalidate with the workbench before opening.
    pub path: PathBuf,
    /// One-based line and Unicode scalar column, not byte or UTF-16 offsets.
    pub line: usize,
    pub column: usize,
    /// At most 240 Unicode scalars, starting up to 80 scalars before the match.
    pub snippet: String,
    /// Exact UTF-8 byte range within the bounded snippet, not the original
    /// line. A very long regex match may be clipped at the snippet boundary.
    pub snippet_match: Range<usize>,
}

impl ContentMatch {
    /// Keep the full snippet for tooltips, but leave room for the actual
    /// match in the narrow virtualized sidebar.
    pub fn display_snippet(&self) -> (String, Range<usize>) {
        let Some(prefix) = self.snippet.get(..self.snippet_match.start) else {
            return (self.snippet.clone(), 0..0);
        };
        if self.snippet.get(self.snippet_match.clone()).is_none() {
            return (self.snippet.clone(), 0..0);
        }
        let start = prefix.char_indices().rev().nth(7).map_or(0, |(byte, _)| byte);
        if start == 0 { return (self.snippet.clone(), self.snippet_match.clone()); }
        let mut text = String::from("…");
        let marker = text.len();
        text.push_str(&self.snippet[start..]);
        (text, marker + self.snippet_match.start - start..marker + self.snippet_match.end - start)
    }
}

#[derive(Debug, Default)]
pub struct SearchResults {
    pub matches: Vec<ContentMatch>,
    /// A work limit was reached, or an entry could not be inspected.
    /// Reaching a limit is conservative even if no further matches exist.
    pub truncated: bool,
    pub entries_visited: usize,
    /// Regular-file candidates, including binary and oversized files.
    pub files_visited: usize,
    /// All bytes read, including rejected files and oversize detection bytes.
    pub bytes_read: usize,
}

/// Exact original bytes and match offsets captured during the same read as
/// the preview. Normal read-only searches do not retain these snapshots.
#[derive(Debug)]
pub(crate) struct ReplaceSource {
    pub(crate) original: String,
    pub(crate) ranges: Vec<Range<usize>>,
}

#[derive(Debug, Clone)]
pub struct ProjectSearch {
    root: PathBuf,
}

impl ProjectSearch {
    pub fn new(root: &Path) -> io::Result<Self> {
        let search = Self {
            root: dunce::canonicalize(root)?,
        };
        if !search.checked_metadata(&search.root)?.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Not a workspace",
            ));
        }
        Ok(search)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn search(&self, query: &str) -> io::Result<SearchResults> {
        self.search_with_limits(query, SearchLimits::default())
    }

    /// Single-line literal matching; whitespace is significant, empty is a no-op.
    /// Occurrences do not overlap. Files must be UTF-8 without binary controls.
    /// No ignore-file parsing. Repository metadata, registered nested worktrees,
    /// and the explicit generated-directory list are always excluded.
    /// Results are sorted, but a truncated subset depends on filesystem order.
    pub fn search_with_limits(
        &self,
        query: &str,
        limits: SearchLimits,
    ) -> io::Result<SearchResults> {
        self.search_with_options(query, limits, ContentSearchOptions::default())
    }

    pub fn search_with_options(&self, query: &str, limits: SearchLimits, options: ContentSearchOptions) -> io::Result<SearchResults> {
        self.search_inner(query, limits, options, None, None)
    }

    pub fn search_with_filters(
        &self, query: &str, limits: SearchLimits, options: ContentSearchOptions,
        filters: &SearchPathFilters, cancellation: &std::sync::atomic::AtomicBool,
    ) -> io::Result<SearchResults> {
        let compiled = filters.compile()?;
        self.search_inner(query, limits, options, None, Some((&compiled, cancellation)))
    }

    pub(crate) fn replacement_sources(
        &self,
        query: &str,
        limits: SearchLimits,
    ) -> io::Result<(SearchResults, BTreeMap<PathBuf, ReplaceSource>)> {
        let mut sources = BTreeMap::new();
        let results = self.search_inner(query, limits, ContentSearchOptions::default(), Some(&mut sources), None)?;
        Ok((results, sources))
    }

    pub(crate) fn filtered_replacement_sources(
        &self,
        query: &str,
        limits: SearchLimits,
        options: ContentSearchOptions,
        filters: &SearchPathFilters,
        cancellation: &std::sync::atomic::AtomicBool,
    ) -> io::Result<(SearchResults, BTreeMap<PathBuf, ReplaceSource>)> {
        let compiled = filters.compile()?;
        let mut sources = BTreeMap::new();
        let results = self.search_inner(
            query, limits, options, Some(&mut sources),
            Some((&compiled, cancellation)),
        )?;
        Ok((results, sources))
    }

    fn search_inner(
        &self,
        query: &str,
        limits: SearchLimits,
        options: ContentSearchOptions,
        replacement_sources: Option<&mut BTreeMap<PathBuf, ReplaceSource>>,
        filters: Option<(&CompiledPathFilters, &std::sync::atomic::AtomicBool)>,
    ) -> io::Result<SearchResults> {
        if query.len() > MAX_QUERY_BYTES || query.contains(['\n', '\r']) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Query must be a single line of at most 4096 bytes",
            ));
        }
        let mut run = SearchRun {
            search: self,
            query,
            matcher: options.matcher(query)?,
            limits: limits.bounded(),
            result: SearchResults::default(),
            replacement_sources,
        };
        if query.is_empty() {
            return Ok(run.result);
        }
        if !self.checked_metadata(&self.root)?.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Not a workspace",
            ));
        }
        // Discover checkout boundaries once per scan, even for callers that
        // do not supply glob filters. A linked checkout belongs to its own
        // workspace, regardless of its physical location.
        let nested_worktrees = alera_core::workspace_files::nested_git_worktree_paths(&self.root);
        if let Some((filters, cancellation)) = filters {
            run.visit_filtered(filters, cancellation, nested_worktrees)?;
        } else {
            run.visit_directory(&self.root, 0, &nested_worktrees)?;
        }
        run.result.matches.sort_by(|a, b| {
            a.path
                .cmp(&b.path)
                .then(a.line.cmp(&b.line))
                .then(a.column.cmp(&b.column))
        });
        Ok(run.result)
    }

    /// Revalidate a displayed search hit against today's checkout boundaries.
    /// Reuse the traversal policy rather than accepting any canonical file
    /// contained by the old root (a nested worktree may have appeared).
    pub(crate) fn checked_hit_path(&self, relative: &Path) -> io::Result<PathBuf> {
        if relative.as_os_str().is_empty()
            || relative.components().any(|part| !matches!(part, Component::Normal(_)))
        {
            return Err(blocked_path());
        }
        let candidate = self.root.join(relative);
        if !self.checked_metadata(&candidate)?.is_file() {
            return Err(blocked_path());
        }
        let nested_worktrees = alera_core::workspace_files::nested_git_worktree_paths(&self.root);
        // The selected root itself is not an exclusion, even if it is a
        // managed checkout below another workspace's .worktrees directory.
        for path in candidate.ancestors().take_while(|path| *path != self.root) {
            if excluded_search_entry(path, path != candidate, &nested_worktrees) {
                return Err(blocked_path());
            }
        }
        Ok(candidate)
    }

    pub(crate) fn checked_metadata(&self, path: &Path) -> io::Result<Metadata> {
        let relative = path.strip_prefix(&self.root).map_err(|_| blocked_path())?;
        if relative
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
        {
            return Err(blocked_path());
        }
        // Check ancestors too: a directory may have changed since enumeration.
        for ancestor in path.ancestors() {
            if is_link(&fs::symlink_metadata(ancestor)?) {
                return Err(blocked_path());
            }
        }
        if dunce::canonicalize(path)? != path {
            return Err(blocked_path());
        }
        fs::symlink_metadata(path)
    }
}

struct SearchRun<'a> {
    search: &'a ProjectSearch,
    query: &'a str,
    matcher: Option<regex::Regex>,
    limits: SearchLimits,
    result: SearchResults,
    replacement_sources: Option<&'a mut BTreeMap<PathBuf, ReplaceSource>>,
}

impl SearchRun<'_> {
    fn exhausted(&mut self) -> bool {
        let stop = self.result.entries_visited >= self.limits.max_entries
            || self.result.files_visited >= self.limits.max_files
            || self.result.matches.len() >= self.limits.max_results
            || self.result.bytes_read >= self.limits.max_total_bytes;
        self.result.truncated |= stop;
        stop
    }

    fn visit_directory(&mut self, directory: &Path, depth: usize, nested_worktrees: &HashSet<PathBuf>) -> io::Result<()> {
        if self.exhausted() {
            return Ok(());
        }
        let entries = self
            .search
            .checked_metadata(directory)
            .and_then(|metadata| {
                if metadata.is_dir() {
                    fs::read_dir(directory)
                } else {
                    Err(blocked_path())
                }
            });
        let entries = match entries {
            Ok(entries) => entries,
            Err(error) if directory == self.search.root => return Err(error),
            Err(_) => {
                self.result.truncated = true;
                return Ok(());
            }
        };
        // Stream directory entries; never collect an unbounded directory in RAM.
        for entry in entries {
            if self.exhausted() {
                break;
            }
            self.result.entries_visited += 1;
            let inspected = entry.and_then(|entry| {
                let path = entry.path();
                let metadata = fs::symlink_metadata(&path)?;
                Ok((path, metadata))
            });
            let (path, metadata) = match inspected {
                Ok(entry) => entry,
                Err(_) => {
                    self.result.truncated = true;
                    continue;
                }
            };
            if is_link(&metadata) || excluded_search_entry(&path, metadata.is_dir(), nested_worktrees) {
                continue;
            }
            if metadata.is_dir() {
                if depth >= self.limits.max_depth {
                    self.result.truncated = true;
                } else {
                    self.visit_directory(&path, depth + 1, nested_worktrees)?;
                }
            } else if metadata.is_file() {
                self.result.files_visited += 1;
                if self.search_file(&path).is_err() {
                    self.result.truncated = true;
                }
            }
        }
        Ok(())
    }

    fn visit_filtered(&mut self, filters: &CompiledPathFilters, cancellation: &std::sync::atomic::AtomicBool, nested_worktrees: HashSet<PathBuf>) -> io::Result<()> {
        use std::sync::atomic::Ordering;
        let root = self.search.root.clone();
        let filter_root = root.clone();
        let mut walker = ignore::WalkBuilder::new(&root);
        walker.hidden(false).follow_links(false).git_ignore(true).git_exclude(true)
            .parents(true).max_depth(Some(self.limits.max_depth + 1))
            .filter_entry(move |entry| {
                let path = entry.path();
                path == filter_root || !excluded_search_entry(
                    path, entry.file_type().is_some_and(|kind| kind.is_dir()), &nested_worktrees)
            });
        if filters.include_ignored {
            walker.ignore(false).git_global(false).git_ignore(false).git_exclude(false);
        }
        for entry in walker.build() {
            if cancellation.load(Ordering::Relaxed) {
                return Err(io::Error::new(io::ErrorKind::Interrupted, "Search cancelled"));
            }
            if self.exhausted() { break; }
            let entry = match entry {
                Ok(entry) => entry,
                Err(_) => { self.result.truncated = true; continue; }
            };
            if entry.depth() == 0 { continue; }
            self.result.entries_visited += 1;
            if entry.depth() == self.limits.max_depth + 1 && entry.file_type().is_some_and(|kind| kind.is_dir()) {
                self.result.truncated = true;
            }
            if !entry.file_type().is_some_and(|kind| kind.is_file() && !kind.is_symlink()) {
                continue;
            }
            let path = entry.path();
            let relative = path.strip_prefix(&root).map_err(|_| blocked_path())?
                .to_string_lossy().replace('\\', "/");
            if filters.include.as_ref().is_some_and(|set| !set.is_match(&relative))
                || filters.exclude.as_ref().is_some_and(|set| set.is_match(&relative))
            {
                continue;
            }
            self.result.files_visited += 1;
            if self.search_file(path).is_err() { self.result.truncated = true; }
        }
        Ok(())
    }

    fn search_file(&mut self, path: &Path) -> io::Result<()> {
        if crate::model::external_document_format(path) || (self.replacement_sources.is_some() && protected_replace_path(&self.search.root, path)) {
            return Ok(());
        }
        let metadata = self.search.checked_metadata(path)?;
        if is_link(&metadata)
            || !metadata.is_file()
            || metadata.len() > self.limits.max_file_bytes as u64
        {
            return Ok(());
        }
        let file = File::open(path)?;
        let opened = file.metadata()?;
        if !opened.is_file() || is_link(&opened) {
            return Err(blocked_path());
        }
        self.search.checked_metadata(path)?;
        let remaining = self.limits.max_total_bytes - self.result.bytes_read;
        let cap = remaining.min(self.limits.max_file_bytes + 1);
        let mut bytes = Vec::new();
        let read = file.take(cap as u64).read_to_end(&mut bytes);
        self.result.bytes_read += bytes.len();
        read?;
        if bytes.len() > self.limits.max_file_bytes {
            return Ok(());
        }
        if opened.len() > bytes.len() as u64
            || (bytes.len() == cap && cap < self.limits.max_file_bytes + 1)
        {
            self.result.truncated = true;
            return Ok(());
        }
        if bytes
            .iter()
            .any(|byte| matches!(byte, 0..=8 | 11..=12 | 14..=31 | 127))
        {
            return Ok(());
        }
        let Ok(text) = std::str::from_utf8(&bytes) else {
            return Ok(());
        };
        let relative = path
            .strip_prefix(&self.search.root)
            .map_err(|_| blocked_path())?;
        for (line_number, line) in text.lines().enumerate() {
            let mut previous_byte = 0;
            let mut column = 1;
            // Keep the literal fast path; advanced matching remains line-based.
            // Zero-width regex matches have no selectable text and are skipped.
            let matches: Box<dyn Iterator<Item = Range<usize>> + '_> = match self.matcher.as_ref() {
                Some(matcher) => Box::new(matcher.find_iter(line).filter(|m| !m.is_empty()).map(|m| m.range())),
                None => Box::new(line.match_indices(self.query).map(|(byte, text)| byte..byte + text.len())),
            };
            for range in matches {
                let byte = range.start;
                column += line[previous_byte..byte].chars().count();
                previous_byte = byte;
                let start = line[..byte]
                    .char_indices()
                    .rev()
                    .nth(79)
                    .map_or(0, |(byte, _)| byte);
                let snippet: String = line[start..].chars().take(MAX_SNIPPET_CHARS).collect();
                // Carry exact ranges from the matcher, never re-search the
                // display text (repeated text and case folding can differ).
                let snippet_match = range.start - start..(range.end - start).min(snippet.len());
                self.result.matches.push(ContentMatch {
                    path: relative.to_path_buf(),
                    line: line_number + 1,
                    column,
                    snippet,
                    snippet_match,
                });
                if let Some(sources) = self.replacement_sources.as_mut() {
                    let source =
                        sources
                            .entry(relative.to_path_buf())
                            .or_insert_with(|| ReplaceSource {
                                original: text.to_owned(),
                                ranges: Vec::new(),
                            });
                    // str::lines returns borrowed slices of this exact UTF-8
                    // buffer. This preserves CRLF/BOM and scalar columns without
                    // converting the displayed snippet back to a byte offset.
                    let line_offset = line.as_ptr() as usize - text.as_ptr() as usize;
                    source.ranges.push(line_offset + range.start..line_offset + range.end);
                }
                if self.result.matches.len() >= self.limits.max_results {
                    self.result.truncated = true;
                    return Ok(());
                }
            }
        }
        Ok(())
    }
}

/// Unlike read-only search, replacement must never touch repository metadata
/// or a nested registered checkout. Recheck this rule just before writing.
pub(crate) fn protected_replace_path(root: &Path, path: &Path) -> bool {
    let Ok(relative) = path.strip_prefix(root) else {
        return true;
    };
    if relative.as_os_str().is_empty() {
        return true;
    }
    if relative.components().any(|part| match part {
        Component::Normal(name) => {
            let lower = name.to_string_lossy().to_ascii_lowercase();
            matches!(lower.as_str(), ".git" | ".hg" | ".svn" | ".worktrees")
                || generated_directory(Path::new(&lower))
                || lower.starts_with(".alera-gpui-replace-")
        }
        _ => true,
    }) {
        return true;
    }
    for ancestor in path
        .ancestors()
        .skip(1)
        .take_while(|parent| *parent != root)
    {
        if [".git", ".hg", ".svn"]
            .iter()
            .any(|name| fs::symlink_metadata(ancestor.join(name)).is_ok())
        {
            return true;
        }
    }
    false
}

fn blocked_path() -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        "Path is outside the workspace or contains a link",
    )
}

fn is_link(metadata: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Junctions and other reparse points must also be excluded on Windows.
        if metadata.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    metadata.file_type().is_symlink()
}

/// Apply the same hard boundaries before reading files or traversing
/// directories, regardless of ignore settings. In particular, .git may be
/// a regular file in a linked checkout or submodule. Ordinary nested
/// repositories remain readable; their administrative entries do not.
fn excluded_search_entry(path: &Path, is_dir: bool, nested_worktrees: &HashSet<PathBuf>) -> bool {
    nested_worktrees.contains(path)
        || path.file_name().and_then(|name| name.to_str()).is_some_and(|name| {
            [".git", ".hg", ".svn", ".worktrees"].iter().any(|metadata| name.eq_ignore_ascii_case(metadata))
        })
        || (is_dir && generated_directory(path))
}

fn generated_directory(path: &Path) -> bool {
    matches!(
        path.file_name().and_then(|name| name.to_str()),
        Some(
            ".git"
                | ".worktrees"
                | "node_modules"
                | "target"
                | "build"
                | "dist"
                | ".next"
                | ".dart_tool"
                | ".venv"
                | "vendor"
                | ".idea"
                | ".tools"
                | ".prebuilt"
                | "__pycache__"
                | ".cache"
                | "coverage"
        )
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn exact_highlight_survives_unicode_regex_and_clipped_long_match() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("highlight.txt");
        let prefix = "甲🙂".repeat(65);
        fs::write(&path, format!("{prefix}CaT_12 cat_345\r\n{}\n", "猫".repeat(350))).unwrap();
        let search = ProjectSearch::new(root.path()).unwrap();
        let options = ContentSearchOptions { regex: true, case_sensitive: false, whole_word: false };
        let hits = search.search_with_options(r"cat_\d+", SearchLimits::default(), options).unwrap().matches;
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].column, 131);
        assert_eq!(&hits[0].snippet[hits[0].snippet_match.clone()], "CaT_12");
        assert_eq!(&hits[1].snippet[hits[1].snippet_match.clone()], "cat_345");
        for hit in hits {
            let (display, range) = hit.display_snippet();
            assert!(display.starts_with('…'));
            assert_eq!(&display[range], &hit.snippet[hit.snippet_match]);
        }
        let result = search.search_with_options("猫+", SearchLimits::default(), options).unwrap();
        let hit = &result.matches[0];
        assert_eq!(hit.snippet.chars().count(), MAX_SNIPPET_CHARS);
        assert_eq!(hit.snippet_match, 0..hit.snippet.len());
        assert_eq!(hit.display_snippet(), (hit.snippet.clone(), hit.snippet_match.clone()));
    }

    #[test]
    fn filtered_read_only_search_matches_classic_globs_and_ignore_toggle() {
        let root = tempfile::tempdir().unwrap();
        git2::Repository::init(root.path()).unwrap();
        fs::create_dir(root.path().join("src")).unwrap();
        fs::create_dir(root.path().join("target")).unwrap();
        fs::write(root.path().join(".gitignore"), "ignored.rs\n").unwrap();
        for name in ["a.rs", "ignored.rs", "src/b.rs", "src/skip.rs", "src/x,y.rs", "target/no.rs", "plain.txt"] {
            fs::write(root.path().join(name), "needle").unwrap();
        }
        let search = ProjectSearch::new(root.path()).unwrap();
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let mut filters = SearchPathFilters { include: "*.rs".into(), exclude: "src/skip.rs".into(), include_ignored: false };
        let query = |filters: &SearchPathFilters| search.search_with_filters("needle", SearchLimits::default(), ContentSearchOptions::classic(), filters, &cancel);
        let paths = |result: SearchResults| result.matches.into_iter().map(|hit| hit.path.to_string_lossy().replace('\\', "/")).collect::<Vec<_>>();
        assert_eq!(paths(query(&filters).unwrap()), ["a.rs", "src/b.rs", "src/x,y.rs"]);
        filters.include_ignored = true;
        assert_eq!(paths(query(&filters).unwrap()), ["a.rs", "ignored.rs", "src/b.rs", "src/x,y.rs"]);
        filters.include = r"src/x\,y.rs".into();
        assert_eq!(paths(query(&filters).unwrap()), ["src/x,y.rs"]);
        filters.include = "[".into();
        assert_eq!(query(&filters).unwrap_err().kind(), io::ErrorKind::InvalidInput);
        filters.include.clear();
        cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        assert_eq!(query(&filters).unwrap_err().kind(), io::ErrorKind::Interrupted);
    }

    #[test]
    fn search_modes_exclude_metadata_files_and_directories_but_keep_nested_sources() {
        let root = tempfile::tempdir().unwrap();
        for name in [
            ".git",
            ".HG/store.txt",
            ".svn",
            ".WORKTREES/hidden.txt",
            "node_modules/hidden.txt",
            "nested/.git",
            "nested/source.txt",
            "another/.git/config",
            "another/source.txt",
            "main.txt",
        ] {
            let path = root.path().join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "needle").unwrap();
        }
        fs::write(root.path().join(".gitignore"), "# needle").unwrap();
        let search = ProjectSearch::new(root.path()).unwrap();
        let paths = |result: SearchResults| result.matches.into_iter()
            .map(|hit| hit.path.to_string_lossy().replace('\\', "/"))
            .collect::<Vec<_>>();
        let expected = [".gitignore", "another/source.txt", "main.txt", "nested/source.txt"];
        assert_eq!(paths(search.search("needle").unwrap()), expected);
        let cancel = std::sync::atomic::AtomicBool::new(false);
        for include_ignored in [false, true] {
            let filters = SearchPathFilters { include_ignored, ..Default::default() };
            assert_eq!(paths(search.search_with_filters("needle", SearchLimits::default(),
                ContentSearchOptions::default(), &filters, &cancel).unwrap()), expected);
            let (result, sources) = search.filtered_replacement_sources(
                "needle", SearchLimits::default(), ContentSearchOptions::default(), &filters, &cancel).unwrap();
            assert_eq!(paths(result), [".gitignore", "main.txt"]);
            assert_eq!(sources.len(), 2);
        }
        // The read-only scope is intentionally broader than replace scope.
        // Replacement keeps its existing nested-repository protection.
        let (result, sources) = search.replacement_sources("needle", SearchLimits::default()).unwrap();
        assert_eq!(paths(result), [".gitignore", "main.txt"]);
        assert_eq!(sources.len(), 2);
        assert_eq!(fs::read_to_string(root.path().join("nested/.git")).unwrap(), "needle");
    }

    #[test]
    fn classic_search_modes_preserve_scalar_columns_and_literal_replacement() {
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join("a.txt"), "甲 Needle needle needlework NEEDLE\n").unwrap();
        let search = ProjectSearch::new(root.path()).unwrap();
        let limits = SearchLimits::default();
        let mut options = ContentSearchOptions::classic();
        assert_eq!(search.search_with_options("needle", limits, options).unwrap().matches.len(), 4);
        options.whole_word = true;
        let hits = search.search_with_options("needle", limits, options).unwrap().matches;
        assert_eq!(hits.iter().map(|hit| hit.column).collect::<Vec<_>>(), [3, 10, 28]);
        options.regex = true;
        assert_eq!(search.search_with_options("n[eE]+dle", limits, options).unwrap().matches.len(), 3);
        assert!(search.search_with_options("[", limits, options).is_err());
        options.whole_word = false;
        assert!(search.search_with_options("^", limits, options).unwrap().matches.is_empty());
        let (literal, _) = search.replacement_sources("needle", limits).unwrap();
        assert_eq!(literal.matches.len(), 2);
    }

    #[test]
    fn finds_content_with_unicode_columns_and_bounded_snippets() {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir(root.path().join("src")).unwrap();
        fs::write(
            root.path().join("src/中文.rs"),
            "nothing\r\n甲乙搜尋 搜尋\r\n",
        )
        .unwrap();
        let search = ProjectSearch::new(root.path()).unwrap();
        let result = search.search("搜尋").unwrap();
        assert!(!result.truncated);
        assert_eq!(result.matches.len(), 2);
        assert_eq!(result.matches[0].path, Path::new("src/中文.rs"));
        assert_eq!((result.matches[0].line, result.matches[0].column), (2, 3));
        assert_eq!(result.matches[1].column, 6);
        assert_eq!(result.matches[0].snippet, "甲乙搜尋 搜尋");
        fs::write(
            root.path().join("long.txt"),
            format!("{}搜尋", "甲".repeat(400)),
        )
        .unwrap();
        let result = search.search("搜尋").unwrap();
        let hit = result
            .matches
            .iter()
            .find(|hit| hit.path == Path::new("long.txt"))
            .unwrap();
        assert_eq!(hit.column, 401);
        assert!(hit.snippet.contains("搜尋"));
        assert!(hit.snippet.chars().count() <= MAX_SNIPPET_CHARS);
        assert!(search.search("").unwrap().matches.is_empty());
        assert!(search.search("\n").is_err());
    }

    #[test]
    fn skips_generated_binary_and_oversized_files() {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir(root.path().join("target")).unwrap();
        fs::write(root.path().join("target/hidden"), "needle").unwrap();
        fs::write(root.path().join("binary"), b"needle\0").unwrap();
        fs::write(root.path().join("invalid"), b"needle\xff").unwrap();
        fs::write(root.path().join("large"), "needle".repeat(10)).unwrap();
        fs::write(root.path().join("ok"), "needle").unwrap();
        let search = ProjectSearch::new(root.path()).unwrap();
        let result = search
            .search_with_limits(
                "needle",
                SearchLimits {
                    max_file_bytes: 16,
                    ..SearchLimits::default()
                },
            )
            .unwrap();
        assert_eq!(result.matches.len(), 1);
        assert_eq!(result.matches[0].path, Path::new("ok"));
        assert!(result.bytes_read <= result.files_visited * 17);
        assert!(ProjectSearch::new(&root.path().join("ok")).is_err());
    }

    #[test]
    fn bounds_work_and_reports_partial_results() {
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join("a"), "needle needle needle").unwrap();
        fs::write(root.path().join("b"), "needle").unwrap();
        let search = ProjectSearch::new(root.path()).unwrap();
        for limits in [
            SearchLimits {
                max_entries: 1,
                ..SearchLimits::default()
            },
            SearchLimits {
                max_files: 1,
                ..SearchLimits::default()
            },
            SearchLimits {
                max_results: 1,
                ..SearchLimits::default()
            },
            SearchLimits {
                max_total_bytes: 2,
                ..SearchLimits::default()
            },
            SearchLimits {
                max_entries: 0,
                ..SearchLimits::default()
            },
        ] {
            let result = search.search_with_limits("needle", limits).unwrap();
            assert!(result.truncated);
            assert!(result.entries_visited <= limits.max_entries);
            assert!(result.files_visited <= limits.max_files);
            assert!(result.matches.len() <= limits.max_results);
            assert!(result.bytes_read <= limits.max_total_bytes);
        }
        fs::create_dir(root.path().join("nested")).unwrap();
        fs::write(root.path().join("nested/c"), "needle").unwrap();
        let result = search
            .search_with_limits(
                "needle",
                SearchLimits {
                    max_depth: 0,
                    ..SearchLimits::default()
                },
            )
            .unwrap();
        assert!(result.truncated);
        assert!(result
            .matches
            .iter()
            .all(|hit| hit.path.components().count() == 1));
    }

    #[cfg(unix)]
    #[test]
    fn excludes_file_directory_and_ancestor_symlinks() {
        use std::os::unix::fs::symlink;
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("secret"), "needle").unwrap();
        symlink(outside.path(), root.path().join("escape")).unwrap();
        symlink(outside.path().join("secret"), root.path().join("file")).unwrap();
        symlink(root.path(), root.path().join("loop")).unwrap();
        let search = ProjectSearch::new(root.path()).unwrap();
        assert!(search.search("needle").unwrap().matches.is_empty());
        fs::create_dir(root.path().join("src")).unwrap();
        let nested = ProjectSearch::new(&root.path().join("src")).unwrap();
        fs::remove_dir(root.path().join("src")).unwrap();
        symlink(outside.path(), root.path().join("src")).unwrap();
        assert!(nested.search("needle").is_err());
    }
}
