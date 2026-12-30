//! Bounded literal and regex replacement for the Native workspace search engine.
//! Preview and write share exact original bytes, not timestamps or snippets.
//! Each file is replaced atomically; multiple files are not one transaction.
use crate::project_search::{protected_replace_path, ContentMatch, ContentSearchOptions, ProjectSearch, SearchLimits, SearchPathFilters};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};

const MAX_FILE_BYTES: usize = 256 * 1024;
const MAX_REPLACEMENT_BYTES: usize = 512;
const MAX_PREVIEW_EXPANSION_BYTES: usize = 32 * 1024 * 1024;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ReplaceMatchOptions {
    pub search: ContentSearchOptions,
    pub preserve_case: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplaceSelection {
    All,
    File(usize),
    Match { file: usize, index: usize },
}

/// Explicit immutable work items, never a new search at apply time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReplaceWorkItem {
    pub file: usize,
    pub matched: Option<usize>,
}

#[derive(Debug)]
pub struct ReplacementMatch {
    pub hit: ContentMatch,
    pub before: String,
    pub after: String,
    range: Range<usize>,
    // Captured and expanded against the original full line at preview time.
    replacement: String,
}

#[derive(Debug)]
pub struct ReplacementFile {
    pub relative: PathBuf,
    pub matches: Vec<ReplacementMatch>,
    /// A truncated search might have stopped within this particular file.
    pub complete: bool,
    original: String,
}

#[derive(Debug)]
pub struct WorkspaceReplacePreview {
    root: PathBuf,
    query: String,
    replacement: String,
    // Exact scope captured when the immutable preview was produced.
    filters: Option<SearchPathFilters>,
    options: ReplaceMatchOptions,
    pub files: Vec<ReplacementFile>,
    pub truncated: bool,
    pub total_matches: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReplaceOutcome {
    pub changed: bool,
    pub matches_replaced: usize,
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

fn conflict(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::AlreadyExists, message)
}

fn plain_single_line(value: &str) -> bool {
    !value.chars().any(|ch| ch.is_control() && ch != '\t')
}

/// Match Classic's uppercase/titlecase policy. Lowercase or mixed input
/// leaves the replacement as authored, including Unicode expansion.
fn preserve_replacement_case(source: &str, replacement: &str) -> String {
    if source.chars().any(char::is_alphabetic)
        && source.chars().all(|c| !c.is_alphabetic() || c.is_uppercase())
    {
        return replacement.to_uppercase();
    }
    if source.chars().next().is_some_and(char::is_uppercase)
        && source.chars().skip(1).all(|c| !c.is_alphabetic() || c.is_lowercase())
    {
        let mut chars = replacement.chars();
        if let Some(first) = chars.next() {
            return first.to_uppercase().collect::<String>() + &chars.as_str().to_lowercase();
        }
    }
    replacement.to_owned()
}

fn bounded_capture_expansion(
    matcher: &regex::Regex, captures: &regex::Captures<'_>, template: &str,
) -> io::Result<String> {
    let mut expanded = String::new();
    let mut overflow = false;
    // Use the same interpolation engine as regex::Captures::expand, but
    // refuse huge repeated captures before allocating their contents.
    regex_automata::util::interpolate::string(
        template,
        |index, dst| {
            if let Some(group) = captures.get(index) {
                if overflow || dst.len().saturating_add(group.len()) > MAX_FILE_BYTES {
                    overflow = true;
                } else {
                    dst.push_str(group.as_str());
                }
            }
        },
        |name| matcher.capture_names().position(|n| n == Some(name)),
        &mut expanded,
    );
    if overflow || expanded.len() > MAX_FILE_BYTES {
        return Err(invalid("Expanded replacement exceeds the 256 KiB file limit"));
    }
    Ok(expanded)
}

fn replacement_for_range(
    original: &str, range: &Range<usize>, line: &str, line_start: usize,
    query: &str, replacement: &str, options: ReplaceMatchOptions,
    matcher: Option<&regex::Regex>,
) -> io::Result<String> {
    let matched = original.get(range.clone()).ok_or_else(|| invalid("Preview match offsets disagree"))?;
    let mut expanded = if let Some(matcher) = matcher {
        let start = range.start - line_start;
        let end = range.end - line_start;
        let captures = matcher.captures_at(line, start)
            .filter(|caps| caps.get(0).is_some_and(|m| m.start() == start && m.end() == end))
            .ok_or_else(|| invalid("Preview match offsets disagree"))?;
        if options.search.regex {
            bounded_capture_expansion(matcher, &captures, replacement)?
        } else {
            replacement.to_owned()
        }
    } else {
        if matched != query { return Err(invalid("Preview match offsets disagree")); }
        replacement.to_owned()
    };
    if options.preserve_case {
        expanded = preserve_replacement_case(matched, &expanded);
    }
    if expanded.len() > MAX_FILE_BYTES || !plain_single_line(&expanded) {
        return Err(invalid("Expanded replacement exceeds limits or contains control characters"));
    }
    Ok(expanded)
}

pub fn preview_workspace_replace(
    root: &Path,
    query: &str,
    replacement: &str,
) -> io::Result<WorkspaceReplacePreview> {
    preview_with_limits(root, query, replacement, SearchLimits::default())
}

fn preview_with_limits(
    root: &Path,
    query: &str,
    replacement: &str,
    limits: SearchLimits,
) -> io::Result<WorkspaceReplacePreview> {
    preview_with_scope(root, query, replacement, limits, ReplaceMatchOptions::default(), None)
}

/// Use exactly the same path/ignore walker as the right-side read-only search.
/// The apply phase still uses immutable byte snapshots and never reruns a query.
pub fn preview_workspace_replace_filtered(
    root: &Path,
    query: &str,
    replacement: &str,
    filters: &SearchPathFilters,
    cancellation: &std::sync::atomic::AtomicBool,
) -> io::Result<WorkspaceReplacePreview> {
    preview_workspace_replace_with_options(root, query, replacement, ReplaceMatchOptions::default(), filters, cancellation)
}

pub fn preview_workspace_replace_with_options(
    root: &Path, query: &str, replacement: &str, options: ReplaceMatchOptions,
    filters: &SearchPathFilters, cancellation: &std::sync::atomic::AtomicBool,
) -> io::Result<WorkspaceReplacePreview> {
    preview_with_scope(root, query, replacement, SearchLimits::default(), options, Some((filters, cancellation)))
}

fn preview_with_scope(
    root: &Path, query: &str, replacement: &str, limits: SearchLimits,
    options: ReplaceMatchOptions,
    scope: Option<(&SearchPathFilters, &std::sync::atomic::AtomicBool)>,
) -> io::Result<WorkspaceReplacePreview> {
    if query.is_empty()
        || !plain_single_line(query)
        || !plain_single_line(replacement)
        || (query == replacement && options == ReplaceMatchOptions::default())
        || replacement.len() > MAX_REPLACEMENT_BYTES
    {
        return Err(invalid(
            "Enter different single-line search and replacement text",
        ));
    }
    let search = ProjectSearch::new(root)?;
    let (results, sources) = match scope {
        Some((filters, cancellation)) => search.filtered_replacement_sources(query, limits, options.search, filters, cancellation)?,
        None => search.replacement_sources(query, limits)?,
    };
    let mut by_file = std::collections::BTreeMap::<PathBuf, Vec<ContentMatch>>::new();
    let total_matches = results.matches.len();
    for hit in results.matches {
        by_file.entry(hit.path.clone()).or_default().push(hit);
    }
    let matcher = options.search.matcher(query)?;
    let mut expanded_bytes = 0usize;
    let mut files = Vec::with_capacity(sources.len());
    for (relative, source) in sources {
        let hits = by_file
            .remove(&relative)
            .ok_or_else(|| invalid("Missing preview file matches"))?;
        if hits.len() != source.ranges.len() {
            return Err(invalid("Preview match counts disagree"));
        }
        // Match exactly the same line-based, nonempty occurrence semantics
        // as SearchRun, including truncated-file detection.
        let count: usize = source.original.lines().map(|line| match matcher.as_ref() {
            Some(regex) => regex.find_iter(line).filter(|m| !m.is_empty()).count(),
            None => line.match_indices(query).count(),
        }).sum();
        let complete = count == hits.len();
        let mut matches = Vec::with_capacity(hits.len());
        for (hit, range) in hits.into_iter().zip(source.ranges) {
            if scope.is_some_and(|(_, cancel)| cancel.load(std::sync::atomic::Ordering::Relaxed)) {
                return Err(io::Error::new(io::ErrorKind::Interrupted, "Search cancelled"));
            }
            let line_start = source.original[..range.start]
                .rfind('\n')
                .map_or(0, |index| index + 1);
            let line_end = source.original[range.end..]
                .find('\n')
                .map_or(source.original.len(), |index| range.end + index);
            let line = &source.original[line_start..line_end];
            let line = if line_end < source.original.len() { line.strip_suffix('\r').unwrap_or(line) } else { line };
            let expanded = replacement_for_range(&source.original, &range, line, line_start,
                query, replacement, options, matcher.as_ref())?;
            expanded_bytes = expanded_bytes.saturating_add(expanded.len());
            if expanded_bytes > MAX_PREVIEW_EXPANSION_BYTES {
                return Err(invalid("Expanded replacement preview exceeds 32 MiB"));
            }
            let matched = &source.original[range.clone()];
            let prefix: String = source.original[line_start..range.start]
                .chars()
                .rev()
                .take(80)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            let suffix: String = source.original[range.end..line_end]
                .trim_end_matches('\r')
                .chars()
                .take(80)
                .collect();
            let before = format!("{prefix}{matched}{suffix}");
            let after = format!("{prefix}{expanded}{suffix}");
            matches.push(ReplacementMatch {
                hit,
                before,
                after,
                range,
                replacement: expanded,
            });
        }
        files.push(ReplacementFile {
            relative,
            matches,
            complete,
            original: source.original,
        });
    }
    if !by_file.is_empty() {
        return Err(invalid("Preview did not retain all matched files"));
    }
    Ok(WorkspaceReplacePreview {
        root: search.root().to_path_buf(),
        query: query.to_owned(),
        replacement: replacement.to_owned(),
        filters: scope.map(|(filters, _)| filters.clone()),
        options,
        files,
        truncated: results.truncated,
        total_matches,
    })
}

impl WorkspaceReplacePreview {
    pub fn root(&self) -> &Path {
        &self.root
    }
    pub fn query(&self) -> &str {
        &self.query
    }
    pub fn replacement(&self) -> &str {
        &self.replacement
    }

    pub fn path_filters(&self) -> Option<&SearchPathFilters> {
        self.filters.as_ref()
    }

    pub fn match_options(&self) -> ReplaceMatchOptions {
        self.options
    }

    pub fn selection(&self, selection: ReplaceSelection) -> io::Result<Vec<ReplaceWorkItem>> {
        let items = match selection {
            ReplaceSelection::All if !self.truncated => (0..self.files.len())
                .map(|file| ReplaceWorkItem {
                    file,
                    matched: None,
                })
                .collect(),
            ReplaceSelection::File(file)
                if self.files.get(file).is_some_and(|file| file.complete) =>
            {
                vec![ReplaceWorkItem {
                    file,
                    matched: None,
                }]
            }
            ReplaceSelection::Match { file, index }
                if self
                    .files
                    .get(file)
                    .is_some_and(|file| index < file.matches.len()) =>
            {
                vec![ReplaceWorkItem {
                    file,
                    matched: Some(index),
                }]
            }
            _ => return Err(invalid("Replacement selection is incomplete or stale")),
        };
        if items.is_empty() {
            return Err(invalid("No previewed matches"));
        }
        Ok(items)
    }

    pub fn path_for(&self, item: ReplaceWorkItem) -> Option<PathBuf> {
        Some(self.root.join(&self.files.get(item.file)?.relative))
    }

    pub fn match_count(&self, item: ReplaceWorkItem) -> usize {
        self.files.get(item.file).map_or(0, |file| {
            if item.matched.is_some() {
                1
            } else {
                file.matches.len()
            }
        })
    }

    fn file_and_next(
        &self,
        item: ReplaceWorkItem,
    ) -> io::Result<(&ReplacementFile, String, usize)> {
        let file = self
            .files
            .get(item.file)
            .ok_or_else(|| invalid("Preview file is unavailable"))?;
        let matches: &[ReplacementMatch] = match item.matched {
            Some(index) => std::slice::from_ref(
                file.matches
                    .get(index)
                    .ok_or_else(|| invalid("Preview match is unavailable"))?,
            ),
            None if file.complete => &file.matches,
            None => return Err(invalid("File preview is incomplete")),
        };
        let mut next = String::with_capacity(file.original.len());
        let mut cursor = 0;
        for matched in matches {
            if matched.range.start < cursor
                || file.original.get(matched.range.clone()).is_none()
                || matched.range.is_empty()
            {
                return Err(invalid("Preview match range changed"));
            }
            next.push_str(&file.original[cursor..matched.range.start]);
            next.push_str(&matched.replacement);
            cursor = matched.range.end;
            if next.len() > MAX_FILE_BYTES {
                return Err(invalid("Replacement exceeds the 256 KiB file limit"));
            }
        }
        next.push_str(&file.original[cursor..]);
        if next.len() > MAX_FILE_BYTES {
            return Err(invalid("Replacement exceeds the 256 KiB file limit"));
        }
        Ok((file, next, matches.len()))
    }

    /// Preflight uses the same exact byte comparison as apply. Refuse a
    /// preview made before even an unrelated edit to one of its files.
    pub fn validate_file(&self, item: ReplaceWorkItem) -> io::Result<()> {
        let (file, _, _) = self.file_and_next(item)?;
        let path = self.root.join(&file.relative);
        checked_original(&self.root, &path, &file.original)?;
        Ok(())
    }

    pub fn apply_file(&self, item: ReplaceWorkItem) -> io::Result<ReplaceOutcome> {
        let (file, next, count) = self.file_and_next(item)?;
        let path = self.root.join(&file.relative);
        let metadata = checked_original(&self.root, &path, &file.original)?;
        if next == file.original {
            return Ok(ReplaceOutcome {
                changed: false,
                matches_replaced: 0,
            });
        }
        let parent = path
            .parent()
            .ok_or_else(|| invalid("Replacement file has no parent"))?;
        let temporary = parent.join(format!(".alera-gpui-replace-{}.tmp", uuid::Uuid::new_v4()));
        let mut staged = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&temporary)?;
        let result = (|| -> io::Result<()> {
            staged.write_all(next.as_bytes())?;
            staged.set_permissions(metadata.permissions())?;
            staged.sync_all()?;
            drop(staged);
            // Revalidate the complete original, every ancestor and permissions
            // after staging. This is not an OS-wide lock against hostile races.
            let current = checked_original(&self.root, &path, &file.original)?;
            if current.permissions() != metadata.permissions() {
                return Err(conflict("File permissions changed after preview"));
            }
            fs::rename(&temporary, &path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        result?;
        Ok(ReplaceOutcome {
            changed: true,
            matches_replaced: count,
        })
    }
}

fn checked_original(root: &Path, path: &Path, original: &str) -> io::Result<fs::Metadata> {
    let search = ProjectSearch::new(root)?;
    if search.root() != root || protected_replace_path(root, path) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Protected or changed workspace path",
        ));
    }
    let metadata = search.checked_metadata(path)?;
    if !metadata.is_file() || metadata.permissions().readonly() {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Replacement requires a writable regular file",
        ));
    }
    if metadata.len() > MAX_FILE_BYTES as u64 || metadata.len() != original.len() as u64 {
        return Err(conflict("File changed after preview"));
    }
    let file = File::open(path)?;
    let mut bytes = Vec::with_capacity(original.len());
    file.take((MAX_FILE_BYTES + 1) as u64)
        .read_to_end(&mut bytes)?;
    let current = search.checked_metadata(path)?;
    if !current.is_file()
        || current.permissions().readonly()
        || current.len() != original.len() as u64
        || bytes != original.as_bytes()
    {
        return Err(conflict("File changed after preview"));
    }
    Ok(current)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn advanced_regex_preview_uses_full_line_captures_and_exact_ranges() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("capture.rs");
        let original = "\u{feff}甲\r\ncat_12 CAT_34\r\ncat_7 cat_8x\r\nend\r\n";
        fs::write(&path, original).unwrap();
        let options = ReplaceMatchOptions {
            search: ContentSearchOptions { case_sensitive: false, whole_word: true, regex: true },
            preserve_case: false,
        };
        let filters = SearchPathFilters { include: "*.rs".into(), ..Default::default() };
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let pattern = r"(?P<kind>cat)_(\d+)";
        let plan = preview_workspace_replace_with_options(root.path(), pattern, "${kind}[$2] $$", options, &filters, &cancel).unwrap();
        let hits = ProjectSearch::new(root.path()).unwrap().search_with_filters(
            pattern, SearchLimits::default(), options.search, &filters, &cancel).unwrap();
        assert_eq!(plan.match_options(), options);
        assert_eq!(plan.total_matches, 3);
        assert_eq!(plan.files[0].matches.iter().map(|m| &m.hit).collect::<Vec<_>>(), hits.matches.iter().collect::<Vec<_>>());
        assert!(plan.files[0].matches[1].after.contains("CAT[34] $"));
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
        let selected = plan.selection(ReplaceSelection::Match { file: 0, index: 1 }).unwrap()[0];
        assert_eq!(plan.apply_file(selected).unwrap().matches_replaced, 1);
        assert_eq!(fs::read_to_string(&path).unwrap(), "\u{feff}甲\r\ncat_12 CAT[34] $\r\ncat_7 cat_8x\r\nend\r\n");
        let stale = plan.selection(ReplaceSelection::All).unwrap()[0];
        assert!(plan.apply_file(stale).is_err());
        let plan = preview_workspace_replace_with_options(root.path(), pattern, "${kind}[$2] $$", options, &filters, &cancel).unwrap();
        assert_eq!(plan.total_matches, 2);
        plan.apply_file(plan.selection(ReplaceSelection::All).unwrap()[0]).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "\u{feff}甲\r\ncat[12] $ CAT[34] $\r\ncat[7] $ cat_8x\r\nend\r\n");
    }

    #[test]
    fn advanced_literal_case_and_word_rules_match_classic() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("case.txt");
        fs::write(&path, "old OLD Old oLd older _old\r\n").unwrap();
        let mut options = ReplaceMatchOptions {
            search: ContentSearchOptions { case_sensitive: false, whole_word: true, regex: false },
            preserve_case: true,
        };
        let filters = SearchPathFilters::default();
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let plan = preview_workspace_replace_with_options(root.path(), "old", "new$1", options, &filters, &cancel).unwrap();
        assert_eq!(plan.total_matches, 4);
        plan.apply_file(plan.selection(ReplaceSelection::All).unwrap()[0]).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "new$1 NEW$1 New$1 new$1 older _old\r\n");
        fs::write(&path, "old OLD Old oLd\r\n").unwrap();
        options.preserve_case = false;
        let plan = preview_workspace_replace_with_options(root.path(), "old", "old", options, &filters, &cancel).unwrap();
        plan.apply_file(plan.selection(ReplaceSelection::All).unwrap()[0]).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "old old old old\r\n");
    }

    #[test]
    fn regex_anchors_optional_groups_and_zero_width_are_consistent() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("anchors.txt");
        fs::write(&path, "aaa\r\nb\r\nccc\r\n").unwrap();
        let options = ReplaceMatchOptions {
            search: ContentSearchOptions { regex: true, ..Default::default() },
            preserve_case: false,
        };
        let filters = SearchPathFilters::default();
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let plan = preview_workspace_replace_with_options(root.path(), r"^(a+)(z)?$", "<$1${2}$$>", options, &filters, &cancel).unwrap();
        assert_eq!(plan.total_matches, 1);
        plan.apply_file(plan.selection(ReplaceSelection::All).unwrap()[0]).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "<aaa$>\r\nb\r\nccc\r\n");
        let plan = preview_workspace_replace_with_options(root.path(), "^", "prefix", options, &filters, &cancel).unwrap();
        assert_eq!(plan.total_matches, 0);
        assert!(plan.selection(ReplaceSelection::All).is_err());
        assert!(preview_workspace_replace_with_options(root.path(), "(", "bad", options, &filters, &cancel).is_err());
    }

    #[test]
    fn regex_expansion_limit_rejects_huge_output_before_writing() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("large.txt");
        let original = "x".repeat(96 * 1024);
        fs::write(&path, &original).unwrap();
        let options = ReplaceMatchOptions {
            search: ContentSearchOptions { regex: true, ..Default::default() },
            preserve_case: false,
        };
        let filters = SearchPathFilters::default();
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let error = preview_workspace_replace_with_options(root.path(), "(x+)", "$1$1$1$1", options, &filters, &cancel).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
    }

    #[test]
    fn filtered_preview_and_apply_share_exact_literal_search_scope() {
        use std::sync::atomic::AtomicBool;
        let root = tempfile::tempdir().unwrap();
        git2::Repository::init(root.path()).unwrap();
        fs::create_dir_all(root.path().join("src")).unwrap();
        fs::create_dir_all(root.path().join("nested")).unwrap();
        fs::write(root.path().join(".gitignore"), "ignored.rs\n").unwrap();
        // A nested checkout must remain protected even with include_ignored.
        fs::write(root.path().join("nested/.git"), "gitdir: missing").unwrap();
        for path in ["src/a.rs", "src/omit.rs", "ignored.rs", "plain.txt", "nested/b.rs"] {
            fs::write(root.path().join(path), "甲 old old\r\nOLD\r\n").unwrap();
        }
        let cancel = AtomicBool::new(false);
        let mut filters = SearchPathFilters {
            include: "*.rs".into(), exclude: "**/omit.rs".into(), include_ignored: false,
        };
        let plan = preview_workspace_replace_filtered(root.path(), "old", "新", &filters, &cancel).unwrap();
        assert_eq!(plan.path_filters(), Some(&filters));
        assert_eq!(plan.files.len(), 1);
        assert_eq!(plan.files[0].relative, Path::new("src/a.rs"));
        assert_eq!(plan.total_matches, 2);
        assert_eq!(fs::read_to_string(root.path().join("src/a.rs")).unwrap(), "甲 old old\r\nOLD\r\n");
        let item = plan.selection(ReplaceSelection::All).unwrap()[0];
        // Newly discovered matches after preview cannot enter the write set.
        fs::write(root.path().join("src/new.rs"), "old").unwrap();
        assert_eq!(plan.apply_file(item).unwrap().matches_replaced, 2);
        assert_eq!(fs::read_to_string(root.path().join("src/a.rs")).unwrap(), "甲 新 新\r\nOLD\r\n");
        for path in ["src/omit.rs", "ignored.rs", "plain.txt", "nested/b.rs"] {
            assert_eq!(fs::read_to_string(root.path().join(path)).unwrap(), "甲 old old\r\nOLD\r\n");
        }
        assert_eq!(fs::read_to_string(root.path().join("src/new.rs")).unwrap(), "old");
        filters.include_ignored = true;
        let plan = preview_workspace_replace_filtered(root.path(), "old", "new", &filters, &cancel).unwrap();
        assert_eq!(plan.files.iter().map(|f| f.relative.to_string_lossy().replace('\\', "/")).collect::<Vec<_>>(), ["ignored.rs", "src/new.rs"]);
        for item in plan.selection(ReplaceSelection::All).unwrap() {
            plan.validate_file(item).unwrap();
            plan.apply_file(item).unwrap();
        }
        assert_eq!(fs::read_to_string(root.path().join("ignored.rs")).unwrap(), "甲 new new\r\nOLD\r\n");
        assert_eq!(fs::read_to_string(root.path().join("nested/b.rs")).unwrap(), "甲 old old\r\nOLD\r\n");
        assert_eq!(fs::read_to_string(root.path().join("src/omit.rs")).unwrap(), "甲 old old\r\nOLD\r\n");
    }

    #[test]
    fn filtered_preview_rejects_invalid_globs_and_cancelled_scans() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join("a.txt"), "old").unwrap();
        let cancel = AtomicBool::new(false);
        let mut filters = SearchPathFilters { include: "[".into(), ..Default::default() };
        assert_eq!(preview_workspace_replace_filtered(root.path(), "old", "new", &filters, &cancel).unwrap_err().kind(), io::ErrorKind::InvalidInput);
        filters.include = "*.txt".into();
        cancel.store(true, Ordering::Relaxed);
        assert_eq!(preview_workspace_replace_filtered(root.path(), "old", "new", &filters, &cancel).unwrap_err().kind(), io::ErrorKind::Interrupted);
        assert_eq!(fs::read_to_string(root.path().join("a.txt")).unwrap(), "old");
    }

    #[test]
    fn selected_occurrence_preserves_unicode_bom_crlf_and_other_matches() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("中文.txt");
        let original = "\u{feff}甲搜尋 搜尋\r\n搜尋\r\nlast";
        fs::write(&path, original).unwrap();
        let plan = preview_workspace_replace(root.path(), "搜尋", "$1").unwrap();
        assert_eq!(plan.total_matches, 3);
        assert_eq!(plan.files[0].matches[1].hit.column, 6);
        assert!(plan.files[0].matches[1].after.contains("$1"));
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
        let item = plan
            .selection(ReplaceSelection::Match { file: 0, index: 1 })
            .unwrap()[0];
        assert_eq!(
            plan.apply_file(item).unwrap(),
            ReplaceOutcome {
                changed: true,
                matches_replaced: 1
            }
        );
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "\u{feff}甲搜尋 $1\r\n搜尋\r\nlast"
        );
        assert!(plan.apply_file(item).is_err());
    }

    #[test]
    fn same_size_external_edit_and_new_match_files_are_never_written() {
        let root = tempfile::tempdir().unwrap();
        let a = root.path().join("a.txt");
        let b = root.path().join("b.txt");
        fs::write(&a, "old 123").unwrap();
        fs::write(&b, "old 456").unwrap();
        let plan = preview_workspace_replace(root.path(), "old", "new").unwrap();
        let items = plan.selection(ReplaceSelection::All).unwrap();
        fs::write(&a, "old 999").unwrap();
        fs::write(root.path().join("new.txt"), "old").unwrap();
        assert!(plan.validate_file(items[0]).is_err());
        assert!(plan.apply_file(items[0]).is_err());
        assert_eq!(plan.apply_file(items[1]).unwrap().matches_replaced, 1);
        assert_eq!(fs::read_to_string(&a).unwrap(), "old 999");
        assert_eq!(fs::read_to_string(&b).unwrap(), "new 456");
        assert_eq!(
            fs::read_to_string(root.path().join("new.txt")).unwrap(),
            "old"
        );
    }

    #[test]
    fn incomplete_file_and_global_preview_cannot_replace_all() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("a.txt");
        fs::write(&path, "x x x").unwrap();
        let plan = preview_with_limits(
            root.path(),
            "x",
            "",
            SearchLimits {
                max_results: 2,
                ..SearchLimits::default()
            },
        )
        .unwrap();
        assert!(plan.truncated);
        assert!(!plan.files[0].complete);
        assert!(plan.selection(ReplaceSelection::All).is_err());
        assert!(plan.selection(ReplaceSelection::File(0)).is_err());
        assert!(plan
            .selection(ReplaceSelection::Match { file: 0, index: 2 })
            .is_err());
        let item = plan
            .selection(ReplaceSelection::Match { file: 0, index: 0 })
            .unwrap()[0];
        assert_eq!(plan.apply_file(item).unwrap().matches_replaced, 1);
        assert_eq!(fs::read_to_string(path).unwrap(), " x x");
    }

    #[test]
    fn metadata_nested_worktrees_generated_and_binary_are_excluded() {
        let root = tempfile::tempdir().unwrap();
        for name in [
            ".git",
            ".HG",
            ".svn",
            "nested/.git",
            "nested/source.txt",
            "node_modules/skip.txt",
            "ok.txt",
            "binary.txt",
        ] {
            let path = root.path().join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(
                &path,
                if name == "binary.txt" {
                    b"old\0".as_slice()
                } else {
                    b"old"
                },
            )
            .unwrap();
        }
        let plan = preview_workspace_replace(root.path(), "old", "new").unwrap();
        assert_eq!(plan.files.len(), 1);
        assert_eq!(plan.files[0].relative, Path::new("ok.txt"));
        let item = plan.selection(ReplaceSelection::All).unwrap()[0];
        assert_eq!(plan.apply_file(item).unwrap().matches_replaced, 1);
        assert_eq!(fs::read_to_string(root.path().join(".git")).unwrap(), "old");
        assert_eq!(
            fs::read_to_string(root.path().join("nested/source.txt")).unwrap(),
            "old"
        );
    }

    #[test]
    fn read_only_missing_replaced_directory_and_oversized_output_refuse_without_writes() {
        let root = tempfile::tempdir().unwrap();
        let a = root.path().join("a.txt");
        fs::write(&a, "old").unwrap();
        let plan = preview_workspace_replace(root.path(), "old", "new").unwrap();
        let item = plan.selection(ReplaceSelection::All).unwrap()[0];
        let mut permission = fs::metadata(&a).unwrap().permissions();
        permission.set_readonly(true);
        fs::set_permissions(&a, permission).unwrap();
        assert!(plan.apply_file(item).is_err());
        let mut permission = fs::metadata(&a).unwrap().permissions();
        permission.set_readonly(false);
        fs::set_permissions(&a, permission).unwrap();
        fs::remove_file(&a).unwrap();
        assert!(plan.apply_file(item).is_err());
        fs::create_dir(&a).unwrap();
        assert!(plan.apply_file(item).is_err());
        fs::remove_dir(&a).unwrap();
        fs::write(&a, "x".repeat(1000)).unwrap();
        let plan = preview_workspace_replace(root.path(), "x", &"y".repeat(512)).unwrap();
        let file = plan.selection(ReplaceSelection::File(0)).unwrap()[0];
        assert!(plan.apply_file(file).is_err());
        assert_eq!(fs::read_to_string(&a).unwrap(), "x".repeat(1000));
    }

    #[test]
    fn path_replaced_with_nested_checkout_after_preview_is_rejected() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("nested");
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("a.txt"), "old").unwrap();
        let plan = preview_workspace_replace(root.path(), "old", "new").unwrap();
        let item = plan.selection(ReplaceSelection::All).unwrap()[0];
        fs::write(dir.join(".git"), "gitdir: elsewhere").unwrap();
        assert!(plan.apply_file(item).is_err());
        assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "old");
    }

    #[cfg(windows)]
    #[test]
    fn replaced_windows_junction_cannot_redirect_a_previewed_write() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let dir = root.path().join("folder");
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("a.txt"), "old").unwrap();
        fs::write(outside.path().join("a.txt"), "old").unwrap();
        let plan = preview_workspace_replace(root.path(), "old", "new").unwrap();
        let item = plan.selection(ReplaceSelection::All).unwrap()[0];
        fs::remove_file(dir.join("a.txt")).unwrap();
        fs::remove_dir(&dir).unwrap();
        let result = alera_core::child_process::windowless_command("cmd.exe")
            .args(["/D", "/C", "mklink", "/J"])
            .arg(&dir)
            .arg(outside.path())
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "junction setup failed: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        let validation = plan.validate_file(item);
        let application = plan.apply_file(item);
        // Remove the junction itself before dropping either temporary root.
        fs::remove_dir(&dir).unwrap();
        assert!(validation.is_err());
        assert!(application.is_err());
        assert_eq!(
            fs::read_to_string(outside.path().join("a.txt")).unwrap(),
            "old"
        );
    }

    #[cfg(unix)]
    #[test]
    fn replaced_symlink_and_ancestor_symlink_never_follow_targets() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let dir = root.path().join("folder");
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("a.txt"), "old").unwrap();
        fs::write(outside.path().join("a.txt"), "old").unwrap();
        let plan = preview_workspace_replace(root.path(), "old", "new").unwrap();
        let item = plan.selection(ReplaceSelection::All).unwrap()[0];
        fs::remove_file(dir.join("a.txt")).unwrap();
        std::os::unix::fs::symlink(outside.path().join("a.txt"), dir.join("a.txt")).unwrap();
        assert!(plan.apply_file(item).is_err());
        fs::remove_file(dir.join("a.txt")).unwrap();
        fs::remove_dir(&dir).unwrap();
        std::os::unix::fs::symlink(outside.path(), &dir).unwrap();
        assert!(plan.apply_file(item).is_err());
        assert_eq!(
            fs::read_to_string(outside.path().join("a.txt")).unwrap(),
            "old"
        );
    }
}
