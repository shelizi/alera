//! Connection-owned, pull-based content search. Each request advances only
//! one bounded slice. A paused cursor has no worker or admission slot.
use std::collections::HashMap;
use std::path::Path;
use std::sync::{
    Arc, Mutex, OnceLock,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};

use alera_core::workspace_files::{
    DEFAULT_QUICK_OPEN_EXCLUDED_DIRECTORIES, WorkspaceFileRoot,
    is_protected_workspace_path, nested_git_worktree_paths,
    open_workspace_text_snapshot_reader,
};
use regex::{Regex, RegexBuilder};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::terminal_host::host_error::{HostError, HostResult};
use crate::agent_session_history_scan::HistoryFileStamp;
use super::mobile_workspace_content_index::{ContentIndex, QueryFilter, is_edit_staging_path};
use super::mobile_workspace_content_options::{PathFilters, SearchOptions};

const MAX_FILE_BYTES: u64 = 512 * 1024;
const MAX_SCAN_BYTES: u64 = 256 * 1024 * 1024;
const MAX_ENTRIES: usize = 30_000;
const MAX_MATCHES: usize = 4_000;
const MAX_OMITTED_MATCHES: usize = 4_000;
const MAX_DISPLAY_MATCH_UNITS: usize = 512;
const MAX_CAPTURE_GROUPS: usize = 65;
const MAX_RESULT_BYTES: usize = 8 * 1024 * 1024;
const PAGE_MATCHES: usize = 64;
const PAGE_RESULT_BYTES: usize = 128 * 1024;
// Keep cold reads bounded as before, but let warm metadata-only scans
// advance through more paths per request instead of sending empty pages.
const PAGE_ENTRIES: usize = 1024;
const PAGE_READ_FILES: usize = 256;
const PAGE_BYTES: u64 = 8 * 1024 * 1024;
const PAGE_TIME: Duration = Duration::from_millis(300);
const IDLE_TTL: Duration = Duration::from_secs(180);
const MAX_SESSIONS: usize = 8;

enum FileStep { Hit(Value), Advanced, Omitted, Finished }

struct FileCursor {
    path: String,
    text: String,
    offset: usize,
    line: usize,
    column: usize,
    hash: Option<String>,
    line_start: usize,
    line_bounds: Option<(usize, usize)>,
}

impl FileCursor {
    fn new(path: String, text: String) -> Self {
        Self { path, text, offset: 0, line: 1, column: 1, hash: None,
            line_start: 0, line_bounds: None }
    }

    fn next_match(&mut self, regex: &Regex) -> Option<Value> {
        let text = self.text.as_str();
        let hit = regex.find_at(text, self.offset)?;
        let start = hit.start();
        let end = hit.end();
        Some(self.emit_match(start, end))
    }

    fn emit_match(&mut self, start: usize, end: usize) -> Value {
        let text = self.text.as_str();
        let gap = &text[self.offset..start];
        let newlines = gap.bytes().filter(|byte| *byte == b'\n').count();
        if newlines > 0 {
            self.line += newlines;
            self.column = 1 + gap.rsplit('\n').next().unwrap_or_default().encode_utf16().count();
        } else {
            self.column += gap.encode_utf16().count();
        }
        let matched = &text[start..end];
        let before = text[..start].chars().rev()
            .take_while(|ch| *ch != '\n').take(48).collect::<Vec<_>>()
            .into_iter().rev().collect::<String>();
        let mut after = String::new();
        let mut tail = text[end..].chars().peekable();
        for _ in 0..48 {
            let Some(ch) = tail.next() else { break };
            if ch == '\n' || (ch == '\r' && tail.peek() == Some(&'\n')) {
                break;
            }
            after.push(ch);
        }
        let sha = self.hash.get_or_insert_with(|| hex::encode(Sha256::digest(text.as_bytes())));
        let item = json!({
            "relativePath": self.path, "line": self.line, "column": self.column,
            "matched": matched, "before": before, "after": after, "textSha256": sha,
        });
        self.offset = end;
        self.column += matched.encode_utf16().count();
        item
    }

    fn advance_line(&mut self, next: usize) {
        self.line_start = next;
        self.offset = next;
        self.line += 1;
        self.column = 1;
        self.line_bounds = None;
    }

    /// Regex and whole-word matching are scoped to logical lines, as in the
    /// desktop search. Each step makes progress (including empty matches),
    /// allowing cancellation/time slicing even in files with many lines.
    fn regex_step(&mut self, regex: &Regex, capture_mode: bool) -> FileStep {
        if self.line_start > self.text.len() {
            return FileStep::Finished;
        }
        let (end, next) = *self.line_bounds.get_or_insert_with(|| {
            let raw_end = self.text[self.line_start..].find('\n')
                .map_or(self.text.len(), |n| self.line_start + n);
            let end = if raw_end > self.line_start && self.text.as_bytes()[raw_end - 1] == b'\r' {
                raw_end - 1
            } else { raw_end };
            (end, raw_end + 1)
        });
        let source = &self.text[self.line_start..end];
        let offset = self.offset - self.line_start;
        let captures = if capture_mode && regex.captures_len() <= MAX_CAPTURE_GROUPS {
            let Some(captures) = regex.captures_at(source, offset) else {
                self.advance_line(next);
                return FileStep::Advanced;
            };
            Some(captures)
        } else {
            None
        };
        let Some(hit) = captures.as_ref().and_then(|c| c.get(0))
            .or_else(|| regex.find_at(source, offset)) else {
            self.advance_line(next);
            return FileStep::Advanced;
        };
        let start = self.line_start + hit.start();
        let finish = self.line_start + hit.end();
        if hit.is_empty() {
            // A zero-width result cannot be selected by the existing editor.
            // Move to the next scalar, or next line if at its end.
            if start == end {
                self.advance_line(next);
            } else {
                let advance = self.text[start..end].chars().next().unwrap().len_utf8();
                let target = start + advance;
                self.column += self.text[self.offset..target].encode_utf16().count();
                self.offset = target;
            }
            return FileStep::Omitted;
        }
        if hit.as_str().encode_utf16().count() > MAX_DISPLAY_MATCH_UNITS {
            self.column += self.text[self.offset..finish].encode_utf16().count();
            self.offset = finish;
            return FileStep::Omitted;
        }
        // Match-relative UTF-16 ranges, not duplicated capture strings.
        let metadata = captures.map(|captures| {
            let ranges: Vec<Option<[usize; 2]>> = (0..captures.len()).map(|index| {
                captures.get(index).map(|group| {
                    let start = source[hit.start()..group.start()].encode_utf16().count();
                    [start, start + group.as_str().encode_utf16().count()]
                })
            }).collect();
            let names: HashMap<&str, usize> = regex.capture_names().enumerate()
                .filter_map(|(index, name)| name.map(|name| (name, index))).collect();
            json!({"ranges": ranges, "names": names})
        });
        let mut item = self.emit_match(start, finish);
        if let Some(metadata) = metadata {
            item["captures"] = metadata;
        }
        FileStep::Hit(item)
    }

}

struct Scan {
    root: WorkspaceFileRoot,
    walker: ignore::Walk,
    regex: Regex,
    filter: QueryFilter,
    path_filters: PathFilters,
    line_matching: bool,
    regex_mode: bool,
    index: Option<ContentIndex>,
    file: Option<FileCursor>,
    pending: Option<Value>,
    visited: usize,
    scanned: usize,
    skipped: usize,
    bytes: u64,
    read_bytes: u64,
    index_skipped: usize,
    path_filtered: usize,
    omitted: usize,
    matches: usize,
    result_bytes: usize,
    done: bool,
    limited: bool,
}

impl Scan {
    fn new(root: WorkspaceFileRoot, query: &str, case_sensitive: bool, options: &SearchOptions) -> HostResult<Self> {
        if query.is_empty() || query.encode_utf16().count() > 256
            || query.contains(['\r', '\n', '\0'])
        {
            return Err(HostError::format("Search requires 1–256 UTF-16 units on one line"));
        }
        let pattern = if options.regex { query.to_owned() } else { regex::escape(query) };
        let pattern = if options.whole_word { format!(r"\b(?:{pattern})\b") } else { pattern };
        let regex = RegexBuilder::new(&pattern)
            .case_insensitive(!case_sensitive)
            .size_limit(2 * 1024 * 1024)
            .dfa_size_limit(2 * 1024 * 1024)
            .build().map_err(|_| HostError::conflict(
                "workspace_content_pattern_invalid",
                "Invalid or unsupported regular expression (Rust regex syntax; no look-around or backreferences)",
                json!({}),
            ))?;
        let path_filters = options.compile_paths()?;
        let base = root.canonical_path();
        let worktrees = nested_git_worktree_paths(base);
        let mut builder = ignore::WalkBuilder::new(base);
        builder.follow_links(false).hidden(false).git_ignore(true)
            .git_global(false).git_exclude(true).require_git(false)
            .filter_entry(move |entry| {
                let path = entry.path();
                if entry.depth() == 0 { return true; }
                if is_protected_workspace_path(path) || is_edit_staging_path(path) || worktrees.contains(path) {
                    return false;
                }
                !entry.file_type().is_some_and(|kind| {
                    kind.is_symlink() || (kind.is_dir() &&
                        path.file_name().and_then(|name| name.to_str()).is_some_and(|name| {
                            DEFAULT_QUICK_OPEN_EXCLUDED_DIRECTORIES.iter()
                                .any(|excluded| name.eq_ignore_ascii_case(excluded))
                        }))
                })
            });
        let walker = builder.build();
        Ok(Self { root, walker, regex, filter: QueryFilter::new(query, case_sensitive),
            path_filters, line_matching: options.regex || options.whole_word,
            regex_mode: options.regex,
            index: None, file: None, pending: None, visited: 0,
            scanned: 0, skipped: 0, bytes: 0, read_bytes: 0, index_skipped: 0, path_filtered: 0, omitted: 0,
            matches: 0, result_bytes: 0,
            done: false, limited: false })
    }

    fn enable_index(&mut self, runtime_dir: &Path, workspace_id: &str) {
        // The byte-gram negative filter is valid only for literal patterns.
        // Regex may match text containing none of its pattern's source bytes.
        if !self.regex_mode && self.filter.can_exclude() {
            self.index = ContentIndex::open(runtime_dir, workspace_id, self.root.canonical_path());
        }
    }

    fn limit(&mut self) {
        self.done = true;
        self.limited = true;
        self.file = None;
        self.pending = None;
    }

    fn page(&mut self, cancelled: &AtomicBool) -> HostResult<Value> {
        self.page_with_limits(cancelled, PAGE_ENTRIES, PAGE_TIME)
    }

    fn page_with_limits(&mut self, cancelled: &AtomicBool, entry_limit: usize, time_limit: Duration) -> HostResult<Value> {
        let start = Instant::now();
        let initial_entries = self.visited;
        let initial_read_bytes = self.read_bytes;
        let mut read_files = 0;
        let mut items = Vec::new();
        let mut page_bytes = 0;
        let mut progressed = false;
        while !self.done {
            if cancelled.load(Ordering::Acquire) {
                return Err(HostError::state("Workspace search cancelled"));
            }
            if progressed && (items.len() >= PAGE_MATCHES
                || self.visited - initial_entries >= entry_limit
                || read_files >= PAGE_READ_FILES
                || self.read_bytes - initial_read_bytes >= PAGE_BYTES
                || start.elapsed() >= time_limit)
            {
                break;
            }
            progressed = true;
            let step = if let Some(hit) = self.pending.take() {
                FileStep::Hit(hit)
            } else if let Some(file) = self.file.as_mut() {
                if self.line_matching {
                    file.regex_step(&self.regex, self.regex_mode)
                } else {
                    file.next_match(&self.regex).map_or(FileStep::Finished, FileStep::Hit)
                }
            } else { FileStep::Finished };
            let hit = match step {
                FileStep::Hit(hit) => Some(hit),
                FileStep::Advanced => continue,
                FileStep::Omitted => {
                    self.omitted += 1;
                    if self.omitted >= MAX_OMITTED_MATCHES {
                        self.limit();
                    }
                    continue;
                }
                FileStep::Finished => None,
            };
            if let Some(hit) = hit {
                let size = hit.to_string().len() + 1;
                if self.matches >= MAX_MATCHES || self.result_bytes + size > MAX_RESULT_BYTES {
                    self.limit();
                    break;
                }
                if !items.is_empty() && page_bytes + size > PAGE_RESULT_BYTES {
                    self.pending = Some(hit);
                    break;
                }
                page_bytes += size;
                self.matches += 1;
                self.result_bytes += size;
                items.push(hit);
                continue;
            }
            self.file = None;
            if self.visited >= MAX_ENTRIES {
                self.limit();
                break;
            }
            let Some(entry) = self.walker.next() else {
                self.done = true;
                break;
            };
            self.visited += 1;
            let Ok(entry) = entry else { self.skipped += 1; continue; };
            if !entry.file_type().is_some_and(|kind| kind.is_file()) { continue; }
            let Some(relative) = entry.path().strip_prefix(self.root.canonical_path())
                .ok().and_then(Path::to_str) else { self.skipped += 1; continue; };
            #[cfg(windows)]
            let relative = relative.replace('\\', "/");
            #[cfg(not(windows))]
            let relative = relative.to_owned();
            if relative.len() > 4096 || relative.contains(['\\', ':']) {
                self.skipped += 1;
                continue;
            }
            if !self.path_filters.allows(&relative) {
                self.path_filtered += 1;
                continue;
            }
            let Ok(metadata) = entry.metadata() else { self.skipped += 1; continue; };
            let size = metadata.len();
            if size > MAX_FILE_BYTES {
                self.skipped += 1;
                continue;
            }
            if self.bytes + size > MAX_SCAN_BYTES {
                self.limit();
                break;
            }
            self.bytes += size;
            let Ok(Some(mut reader)) = open_workspace_text_snapshot_reader(
                &self.root, &relative, MAX_FILE_BYTES
            ) else { self.skipped += 1; continue; };
            if reader.size_bytes() != size {
                self.skipped += 1;
                continue;
            }
            let stamp = self.index.as_ref().and_then(|_| HistoryFileStamp::read(reader.file()));
            if let (Some(index), Some(stamp)) = (&mut self.index, &stamp) {
                if index.excludes(&relative, stamp, &self.filter) {
                    self.scanned += 1;
                    self.index_skipped += 1;
                    continue;
                }
            }
            read_files += 1;
            self.read_bytes += size;
            let Ok(Some(mut text)) = reader.read_text() else { self.skipped += 1; continue; };
            if text.len() as u64 != size {
                self.skipped += 1;
                continue;
            }
            if let (Some(index), Some(stamp)) = (&mut self.index, stamp) {
                if HistoryFileStamp::read(reader.file()).as_ref() == Some(&stamp) {
                    index.remember(&relative, &stamp, &text);
                }
            }
            if text.starts_with('\u{feff}') { text.drain(..3); }
            self.scanned += 1;
            self.file = Some(FileCursor::new(relative, text));
        }
        if cancelled.load(Ordering::Acquire) {
            return Err(HostError::state("Workspace search cancelled"));
        }
        if let Some(index) = &mut self.index {
            index.flush();
        }
        if cancelled.load(Ordering::Acquire) {
            return Err(HostError::state("Workspace search cancelled"));
        }
        Ok(json!({
            "items": items, "scannedFiles": self.scanned,
            "skippedFiles": self.skipped, "limited": self.limited || (self.done && self.omitted > 0),
            "omittedMatches": self.omitted, "pathFilteredFiles": self.path_filtered,
            "done": self.done, "totalMatches": self.matches,
            "readBytes": self.read_bytes, "indexSkippedFiles": self.index_skipped,
        }))
    }
}

struct Session {
    owner: u64,
    workspace_id: String,
    workspace_path: String,
    cancel: Arc<AtomicBool>,
    scan: Option<Scan>,
    // One-page replay makes a transport retry safe, without retaining all hits.
    next_page: u32,
    last: Option<Value>,
    last_accessed: Instant,
}

type Registry = HashMap<String, Session>;
static SESSIONS: OnceLock<Mutex<Registry>> = OnceLock::new();

fn registry() -> HostResult<std::sync::MutexGuard<'static, Registry>> {
    SESSIONS.get_or_init(|| Mutex::new(HashMap::new())).lock()
        .map_err(|_| HostError::state("Workspace search registry unavailable"))
}

fn prune(sessions: &mut Registry) {
    sessions.retain(|_, session| {
        if session.last_accessed.elapsed() >= IDLE_TTL {
            session.cancel.store(true, Ordering::Release);
            false
        } else { true }
    });
}

pub(super) fn start(
    owner: u64, workspace_id: String, workspace_path: String,
    root: WorkspaceFileRoot, query: &str, case_sensitive: bool,
    runtime_dir: Option<&Path>, options: &SearchOptions,
) -> HostResult<Value> {
    let mut scan = Scan::new(root, query, case_sensitive, options)?;
    if let Some(runtime_dir) = runtime_dir {
        scan.enable_index(runtime_dir, &workspace_id);
    }
    let mut sessions = registry()?;
    prune(&mut sessions);
    if sessions.len() >= MAX_SESSIONS || sessions.values().any(|s| s.owner == owner) {
        return Err(HostError::state("Close an existing workspace search before starting another"));
    }
    let id = Uuid::new_v4().to_string();
    sessions.insert(id.clone(), Session {
        owner, workspace_id: workspace_id.clone(), workspace_path,
        cancel: Arc::new(AtomicBool::new(false)), scan: Some(scan),
        next_page: 0, last: None, last_accessed: Instant::now(),
    });
    Ok(json!({"sessionId": id, "workspaceId": workspace_id,
        "query": query, "caseSensitive": case_sensitive, "options": options.echo()}))
}

pub(super) fn next(
    owner: u64, workspace_id: &str, workspace_path: &str, id: &str, page: u32,
) -> HostResult<Value> {
    // Never hold the registry lock across disk IO or a regex scan.
    let (mut scan, cancel) = {
        let mut sessions = registry()?;
        prune(&mut sessions);
        let session = sessions.get_mut(id)
            .filter(|s| s.owner == owner && s.workspace_id == workspace_id
                && s.workspace_path == workspace_path)
            .ok_or_else(|| HostError::state("Workspace search session expired or unavailable"))?;
        session.last_accessed = Instant::now();
        if page.checked_add(1) == Some(session.next_page) {
            return session.last.clone()
                .ok_or_else(|| HostError::state("Search page unavailable"));
        }
        if page != session.next_page {
            return Err(HostError::state("Unexpected workspace search page"));
        }
        let scan = session.scan.take()
            .ok_or_else(|| HostError::state("Workspace search page busy or complete"))?;
        (scan, Arc::clone(&session.cancel))
    };
    let result = scan.page(&cancel);
    let mut sessions = registry()?;
    let session = sessions.get_mut(id)
        .filter(|s| s.owner == owner && Arc::ptr_eq(&s.cancel, &cancel))
        .ok_or_else(|| HostError::state("Workspace search cancelled"))?;
    let mut response = match result {
        Ok(value) => value,
        Err(error) => {
            sessions.remove(id);
            return Err(error);
        }
    };
    response["sessionId"] = json!(id);
    response["workspaceId"] = json!(workspace_id);
    response["page"] = json!(page);
    session.next_page += 1;
    session.last_accessed = Instant::now();
    if !scan.done { session.scan = Some(scan); }
    session.last = Some(response.clone());
    Ok(response)
}

pub(super) fn cancel(owner: u64, id: &str) -> HostResult<Value> {
    let mut sessions = registry()?;
    if let Some(session) = sessions.get(id) {
        if session.owner != owner {
            return Err(HostError::state("Workspace search session unavailable"));
        }
        session.cancel.store(true, Ordering::Release);
        sessions.remove(id);
    }
    Ok(json!({"sessionId": id, "cancelled": true}))
}

pub(super) fn disconnect(owner: u64) {
    if let Ok(mut sessions) = registry() {
        sessions.retain(|_, session| {
            if session.owner == owner {
                session.cancel.store(true, Ordering::Release);
                false
            } else { true }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alera_core::workspace_files::open_workspace_file_root;
    use std::fs;

    fn advanced_options(regex: bool, whole_word: bool, include: &str, exclude: &str) -> SearchOptions {
        SearchOptions::from_payload(&json!({"options":{
            "regex": regex, "wholeWord": whole_word, "include": include, "exclude": exclude
        }})).unwrap()
    }

    fn collect(scan: &mut Scan) -> (Vec<Value>, Value) {
        let mut rows = Vec::new();
        let cancelled = AtomicBool::new(false);
        for _ in 0..1000 {
            let page = scan.page(&cancelled).unwrap();
            rows.extend(page["items"].as_array().unwrap().iter().cloned());
            if page["done"] == true { return (rows, page); }
        }
        panic!("advanced search did not complete");
    }

    #[test]
    fn content_cursor_regex_whole_word_and_paths_preserve_exact_positions() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path();
        let root = || open_workspace_file_root(&path.to_string_lossy()).unwrap();
        fs::create_dir(path.join("src")).unwrap();
        fs::create_dir(path.join("generated")).unwrap();
        fs::create_dir(path.join("node_modules")).unwrap();
        fs::write(path.join(".gitignore"), "ignored.rs\n").unwrap();
        let sample = "😀 token12 TOKEN34\r\ntoken56x token78\nToken90\n";
        fs::write(path.join("src/a.rs"), sample.repeat(90)).unwrap();
        fs::write(path.join("src/b.txt"), sample).unwrap();
        fs::write(path.join("generated/hidden.rs"), sample).unwrap();
        fs::write(path.join("node_modules/dependency.rs"), sample).unwrap();
        fs::write(path.join("ignored.rs"), sample).unwrap();
        let options = advanced_options(true, true, "*.rs", "generated/**");
        let mut scan = Scan::new(root(), r"token\d+", false, &options).unwrap();
        scan.enable_index(path, "unused-regex-cache");
        assert!(scan.index.is_none());
        let (rows, stats) = collect(&mut scan);
        assert_eq!(rows.len(), 360);
        assert_eq!(rows[0]["column"], 4);
        assert_eq!(rows[1]["column"], 12);
        assert_eq!(rows[2]["line"], 2);
        assert_eq!(rows[2]["matched"], "token78");
        assert_eq!(rows[3]["line"], 3);
        assert!(rows.iter().all(|hit| hit["relativePath"] == "src/a.rs"));
        assert_eq!(stats["pathFilteredFiles"], 3);
        assert_eq!(stats["indexSkippedFiles"], 0);
        assert_eq!(stats["limited"], false);

        let whole_word = advanced_options(false, true, "src/a.rs", "");
        let (literal, _) = collect(&mut Scan::new(root(), "token12", true, &whole_word).unwrap());
        assert_eq!(literal.len(), 90);
        let anchors = advanced_options(true, false, "src/a.rs", "");
        let (anchored, _) = collect(&mut Scan::new(root(), r"^Token90$", true, &anchors).unwrap());
        assert_eq!(anchored.len(), 90);
        assert_eq!(anchored[0]["line"], 3);
        assert_eq!(anchored[0]["column"], 1);
        let (cross_line, _) = collect(&mut Scan::new(root(), r"TOKEN34\s+token56", false, &anchors).unwrap());
        assert!(cross_line.is_empty());
        assert!(Scan::new(root(), "(?=a)", true, &anchors).is_err());
        assert!(Scan::new(root(), "[", true, &anchors).is_err());
    }

    #[test]
    fn content_cursor_regex_captures_use_match_relative_utf16_ranges() {
        let dir = tempfile::tempdir().unwrap();
        let root = || open_workspace_file_root(&dir.path().to_string_lossy()).unwrap();
        fs::write(dir.path().join("a.txt"), "prefix 😀猫12 😀猫\r\n").unwrap();
        let options = advanced_options(true, false, "", "");
        let (rows, _) = collect(&mut Scan::new(root(), r"(😀)(?P<word>猫)(\d+)?", true, &options).unwrap());
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["captures"], json!({"ranges":[[0,5],[0,2],[2,3],[3,5]], "names":{"word":2}}));
        assert_eq!(rows[1]["captures"], json!({"ranges":[[0,3],[0,2],[2,3],null], "names":{"word":2}}));
        let (literal, _) = collect(&mut Scan::new(root(), "猫", true, &SearchOptions::default()).unwrap());
        assert!(literal.iter().all(|hit| hit.get("captures").is_none()));
        let over_limit = format!("{}猫", "()".repeat(MAX_CAPTURE_GROUPS));
        let (rows, _) = collect(&mut Scan::new(root(), &over_limit, true, &options).unwrap());
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|hit| hit.get("captures").is_none()));
    }

    #[test]
    fn content_cursor_regex_omitted_ranges_do_not_hide_later_hits_or_loop() {
        let dir = tempfile::tempdir().unwrap();
        let root = || open_workspace_file_root(&dir.path().to_string_lossy()).unwrap();
        fs::write(dir.path().join("file.txt"), format!("{}\r\nneedle", "😀".repeat(300))).unwrap();
        let options = advanced_options(true, false, "", "");
        let (rows, stats) = collect(&mut Scan::new(root(), r"^.+$", true, &options).unwrap());
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["matched"], "needle");
        assert_eq!(rows[0]["line"], 2);
        assert_eq!(stats["omittedMatches"], 1);
        assert_eq!(stats["limited"], true);
        let (rows, stats) = collect(&mut Scan::new(root(), r"^", true, &options).unwrap());
        assert!(rows.is_empty());
        assert_eq!(stats["omittedMatches"], 2);
        assert_eq!(stats["limited"], true);
    }


    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn content_cursor_warm_pages_reduce_round_trips_and_preserve_cold_budget() {
        let workspace = tempfile::tempdir().unwrap();
        let runtime = tempfile::tempdir().unwrap();
        let root_path = workspace.path().to_owned();
        let runtime_path = runtime.path().to_owned();
        let filler = "ordinary alphabet and punctuation\n".repeat(4);
        const FILES: usize = 1200;
        for n in 0..FILES {
            fs::write(root_path.join(format!("file-{n:04}.txt")), &filler).unwrap();
        }
        tokio::task::spawn_blocking(move || {
            let build_scan = |indexed: bool, query: &str, case_sensitive: bool| {
                let root = open_workspace_file_root(root_path.to_str().unwrap()).unwrap();
                let mut scan = Scan::new(root, query, case_sensitive, &SearchOptions::default()).unwrap();
                if indexed {
                    scan.enable_index(&runtime_path, "large-workspace");
                }
                scan
            };
            let collect_pages = |mut scan: Scan, entry_limit: usize, time_limit: Duration| {
                let cancelled = AtomicBool::new(false);
                let mut pages = 0;
                loop {
                    let before_visited = scan.visited;
                    let before_scanned = scan.scanned;
                    let before_skipped = scan.index_skipped;
                    let page = scan.page_with_limits(&cancelled, entry_limit, time_limit).unwrap();
                    pages += 1;
                    assert!(page["items"].as_array().unwrap().is_empty());
                    assert!(scan.visited - before_visited <= entry_limit);
                    assert!((scan.scanned - before_scanned) - (scan.index_skipped - before_skipped) <= PAGE_READ_FILES);
                    if page["done"] == true {
                        assert_eq!(page["limited"], false);
                        assert_eq!(page["scannedFiles"], FILES);
                        return (pages, page);
                    }
                    assert!(pages < 100);
                }
            };
            // Isolate page-size effects from wall-clock scheduling; both
            // compared scans use the same extended time budget and corpus.
            let stable_time = Duration::from_secs(30);
            let (cold_pages, cold) = collect_pages(build_scan(true, "UNIQUE_MARKER", true), PAGE_ENTRIES, stable_time);
            assert_eq!(cold["readBytes"], (FILES * filler.len()) as u64);
            assert_eq!(cold_pages, 5);
            let (legacy_pages, legacy) = collect_pages(build_scan(true, "UNIQUE_MARKER", true), 256, stable_time);
            let (warm_pages, warm) = collect_pages(build_scan(true, "UNIQUE_MARKER", true), PAGE_ENTRIES, stable_time);
            assert_eq!(warm, legacy);
            assert_eq!(warm["readBytes"], 0);
            assert_eq!(warm["indexSkippedFiles"], FILES);
            assert_eq!(legacy_pages, 5);
            assert_eq!(warm_pages, 2);
            // Exercise the actual production slice without making elapsed
            // time a flaky assertion on a busy CI machine.
            let (actual_pages, actual) = collect_pages(build_scan(true, "UNIQUE_MARKER", true), PAGE_ENTRIES, PAGE_TIME);
            assert_eq!(actual, warm);
            println!("large content search: files={FILES}, cold pages={cold_pages}, old warm pages={legacy_pages}, new warm pages={warm_pages}, production time slice pages={actual_pages}, warm bytes={}", warm["readBytes"]);
            for (query, case_sensitive) in [("xyz", true), ("猫猫", false), ("Kelvin", false)] {
                let mut scan = build_scan(true, query, case_sensitive);
                assert!(scan.index.is_none(), "unusable query must not load the index");
                let (rows, stats) = collect(&mut scan);
                assert!(rows.is_empty());
                assert_eq!(stats["indexSkippedFiles"], 0);
            }
            assert!(build_scan(true, "猫猫", true).index.is_some());
        }).await.unwrap();
    }

    /// Compare every emitted hit against the original full scan, not just
    /// counts. Reopen SQLite between queries to exercise actual persistence.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn content_cursor_persistent_index_reduces_reads_and_revalidates_changes() {
        let workspace = tempfile::tempdir().unwrap();
        let runtime = tempfile::tempdir().unwrap();
        let root_path = workspace.path().to_owned();
        let runtime_path = runtime.path().to_owned();
        let root = open_workspace_file_root(root_path.to_str().unwrap()).unwrap();
        let filler = "ordinary alphabet and punctuation\n".repeat(128);
        for i in 0..96 {
            fs::write(root_path.join(format!("file-{i:03}.txt")), &filler).unwrap();
        }
        fs::write(root_path.join("hit.txt"), "start\r\nneedle UNIQUE_MARKER\n").unwrap();
        fs::write(root_path.join("unicode.txt"), "😀 UNIQUE_MARKER 中文\n").unwrap();
        let report = tokio::task::spawn_blocking(move || {
            fn scan(root: &Path, runtime: Option<&Path>, query: &str, case: bool) -> (Vec<Value>, Value, Duration) {
                let started = Instant::now();
                let root = open_workspace_file_root(root.to_str().unwrap()).unwrap();
                let mut scan = Scan::new(root, query, case, &SearchOptions::default()).unwrap();
                if let Some(runtime) = runtime {
                    scan.enable_index(runtime, "test-workspace");
                    assert_eq!(scan.index.is_some(), scan.filter.can_exclude());
                }
                let mut items = Vec::new();
                let cancelled = AtomicBool::new(false);
                for _ in 0..1000 {
                    let page = scan.page(&cancelled).unwrap();
                    items.extend(page["items"].as_array().unwrap().iter().cloned());
                    if page["done"] == true {
                        assert_eq!(page["limited"], false);
                        items.sort_by_key(Value::to_string);
                        return (items, page, started.elapsed());
                    }
                }
                panic!("search did not finish");
            }
            let (baseline, baseline_stats, baseline_time) = scan(&root_path, None, "unique_marker", false);
            let (cold, cold_stats, cold_time) = scan(&root_path, Some(&runtime_path), "unique_marker", false);
            let (warm, warm_stats, warm_time) = scan(&root_path, Some(&runtime_path), "unique_marker", false);
            assert_eq!(baseline.len(), 2);
            assert_eq!(cold, baseline);
            assert_eq!(warm, baseline);
            assert_eq!(cold_stats["readBytes"], baseline_stats["readBytes"]);
            assert_eq!(warm_stats["indexSkippedFiles"], 96);
            assert!(warm_stats["readBytes"].as_u64().unwrap() < cold_stats["readBytes"].as_u64().unwrap() / 10);
            println!("content index baseline: bytes={}, elapsed={:?}; cold: bytes={}, elapsed={:?}; warm: bytes={}, skipped={}, elapsed={:?}",
                baseline_stats["readBytes"], baseline_time, cold_stats["readBytes"], cold_time,
                warm_stats["readBytes"], warm_stats["indexSkippedFiles"], warm_time);
            // Same-length rewrite: the change-time stamp must invalidate the
            // old negative even if the file remains the same size.
            let mut changed = filler.clone();
            changed.replace_range(..13, "UNIQUE_MARKER");
            assert_eq!(changed.len(), filler.len());
            fs::write(root_path.join("file-000.txt"), changed).unwrap();
            fs::rename(root_path.join("hit.txt"), root_path.join("renamed.txt")).unwrap();
            fs::remove_file(root_path.join("file-001.txt")).unwrap();
            fs::write(root_path.join(".gitignore"), "unicode.txt\n").unwrap();
            let (expected, _, _) = scan(&root_path, None, "unique_marker", false);
            let (actual, stats, _) = scan(&root_path, Some(&runtime_path), "unique_marker", false);
            assert_eq!(actual, expected);
            assert_eq!(actual.len(), 2);
            assert!(actual.iter().any(|hit| hit["relativePath"] == "file-000.txt"));
            assert!(actual.iter().any(|hit| hit["relativePath"] == "renamed.txt"));
            assert!(stats["indexSkippedFiles"].as_u64().unwrap() >= 90);
            // Unicode simple case folding and short queries must retain the
            // exact regex semantics, even when the filter cannot help.
            fs::write(root_path.join("fold.txt"), "Kelvin ſignal").unwrap();
            for (query, case) in [("kelvin", false), ("si", false), ("UNIQUE_MARKER", true)] {
                let (expected, _, _) = scan(&root_path, None, query, case);
                let (actual, _, _) = scan(&root_path, Some(&runtime_path), query, case);
                assert_eq!(actual, expected, "query: {query}");
            }
            drop(root);
        }).await;
        report.unwrap();
    }

    /// A real guarded write/undo changes file identity. Simulate the
    /// notifications produced by atomic rename on both watcher backends
    /// while an earlier cursor holds a warm persistent index.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn content_cursor_incremental_batch_apply_and_undo_preserves_warm_index() {
        use alera_core::workspace_files::write_workspace_text_from_root;
        use notify::{Event, EventKind};
        use notify::event::{CreateKind, ModifyKind, RenameMode, RemoveKind};
        use super::super::mobile_workspace_content_index::{note_change, note_written_path};

        let workspace = tempfile::tempdir().unwrap();
        let runtime = tempfile::tempdir().unwrap();
        let root_path = workspace.path().to_owned();
        let runtime_path = runtime.path().to_owned();
        tokio::task::spawn_blocking(move || {
            let root = open_workspace_file_root(root_path.to_str().unwrap()).unwrap();
            let root_path = root.canonical_path().to_owned();
            let filler = "ordinary alphabet and punctuation\n".repeat(128);
            let new_text = filler.replacen("ordinary", "UNIQUE_MARKER", 1);
            for n in 0..96 {
                fs::write(root_path.join(format!("file-{n:03}.txt")), &filler).unwrap();
            }
            // Simulate a staging file still present while another client scans.
            let staging = root_path.join(".alera-mobile-edit-01234567-89ab-cdef-0123-456789abcdef.tmp");
            fs::write(&staging, "UNIQUE_MARKER").unwrap();
            let scan = |indexed: bool| {
                let mut scan = Scan::new(
                    open_workspace_file_root(root_path.to_str().unwrap()).unwrap(),
                    "UNIQUE_MARKER", true, &SearchOptions::default(),
                ).unwrap();
                if indexed {
                    scan.enable_index(&runtime_path, "incremental-write");
                    assert!(scan.index.is_some());
                }
                let (mut rows, stats) = collect(&mut scan);
                rows.sort_by_key(Value::to_string);
                assert_eq!(stats["limited"], false);
                (rows, stats, scan)
            };
            let (cold_rows, cold, _) = scan(true);
            assert!(cold_rows.is_empty(), "staging content must never match");
            let (_, warm, mut old_cursor) = scan(true);
            assert_eq!(warm["indexSkippedFiles"], 96);
            assert_eq!(warm["readBytes"], 0);

            let original_hash = hex::encode(Sha256::digest(filler.as_bytes()));
            let replacement_hash = hex::encode(Sha256::digest(new_text.as_bytes()));
            let paths = ["file-000.txt", "file-001.txt", "file-002.txt"];
            let notify_write = |relative: &str| {
                let target = root_path.join(relative);
                for event in [
                    Event::new(EventKind::Create(CreateKind::Any)).add_path(staging.clone()),
                    Event::new(EventKind::Modify(ModifyKind::Name(RenameMode::From))).add_path(staging.clone()),
                    Event::new(EventKind::Modify(ModifyKind::Name(RenameMode::To))).add_path(target.clone()),
                    Event::new(EventKind::Modify(ModifyKind::Name(RenameMode::Both)))
                        .add_path(staging.clone()).add_path(target.clone()),
                    Event::new(EventKind::Remove(RemoveKind::Any)).add_path(target),
                ] {
                    note_change(&root_path, Some(&event));
                }
                note_written_path(&root_path, relative);
            };
            for relative in paths {
                let result = write_workspace_text_from_root(&root, relative, &original_hash, &new_text).unwrap();
                assert_eq!(result.sha256, replacement_hash);
                notify_write(relative);
            }
            // A paused/older cursor may flush its invalidation hints after the
            // batch. It must not discard the other 93 persistent signatures.
            old_cursor.index.as_mut().unwrap().flush();
            let (baseline, _, _) = scan(false);
            let (applied, apply_stats, mut applied_cursor) = scan(true);
            assert_eq!(applied, baseline);
            assert_eq!(applied.len(), paths.len());
            assert_eq!(apply_stats["indexSkippedFiles"], 93);
            assert_eq!(apply_stats["readBytes"], new_text.len() as u64 * 3);

            for relative in paths {
                write_workspace_text_from_root(&root, relative, &replacement_hash, &filler).unwrap();
                notify_write(relative);
            }
            applied_cursor.index.as_mut().unwrap().flush();
            let (baseline, _, _) = scan(false);
            let (restored, undo_stats, _) = scan(true);
            assert_eq!(restored, baseline);
            assert!(restored.is_empty());
            assert_eq!(undo_stats["indexSkippedFiles"], 93);
            assert_eq!(undo_stats["readBytes"], filler.len() as u64 * 3);
            println!("incremental apply/undo: cold={} B, apply={} B, undo={} B, unchanged cached={}/96",
                cold["readBytes"], apply_stats["readBytes"], undo_stats["readBytes"], undo_stats["indexSkippedFiles"]);
            let (_, rewarmed, _) = scan(true);
            assert_eq!(rewarmed["readBytes"], 0);
            assert_eq!(rewarmed["indexSkippedFiles"], 96);

            // Legacy and paged searches must both exclude the staging path.
            let legacy = super::super::mobile_workspace_content_search::search(&root, "UNIQUE_MARKER", true).unwrap();
            assert!(legacy["items"].as_array().unwrap().is_empty());
        }).await.unwrap();
    }

    #[test]
    fn content_cursor_pages_replay_exact_dense_file_and_owner_scope() {
        let dir = tempfile::tempdir().unwrap();
        let root_path = dir.path().to_string_lossy().to_string();
        fs::write(dir.path().join("dense.txt"), "😀needle needle\r\n".repeat(100)).unwrap();
        let root = open_workspace_file_root(&root_path).unwrap();
        let id = start(101, "workspace".into(), root_path.clone(), root, "needle", true, None, &SearchOptions::default())
            .unwrap()["sessionId"].as_str().unwrap().to_owned();
        assert!(next(102, "workspace", &root_path, &id, 0).is_err());
        assert!(next(101, "other", &root_path, &id, 0).is_err());
        assert!(cancel(102, &id).is_err());
        assert!(next(101, "workspace", &root_path, &id, 1).is_err());
        let mut items = Vec::new();
        for page in 0..20 {
            let result = next(101, "workspace", &root_path, &id, page).unwrap();
            assert_eq!(result, next(101, "workspace", &root_path, &id, page).unwrap());
            let rows = result["items"].as_array().unwrap();
            assert!(rows.len() <= PAGE_MATCHES);
            items.extend(rows.iter().cloned());
            if result["done"] == true { break; }
        }
        assert_eq!(items.len(), 200);
        for (i, hit) in items.iter().enumerate() {
            assert_eq!(hit["line"], i / 2 + 1);
            assert_eq!(hit["column"], if i % 2 == 0 { 3 } else { 10 });
        }
        assert_eq!(cancel(101, &id).unwrap()["cancelled"], true);
        assert!(next(101, "workspace", &root_path, &id, 0).is_err());
    }

    #[test]
    fn content_cursor_cancel_and_disconnect_release_state() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_string_lossy().to_string();
        fs::write(dir.path().join("sample.txt"), "match").unwrap();
        let root = open_workspace_file_root(&path).unwrap();
        let mut scan = Scan::new(root, "match", true, &SearchOptions::default()).unwrap();
        let cancelled = AtomicBool::new(true);
        assert!(scan.page(&cancelled).is_err());
        assert_eq!(scan.visited, 0);
        let root = open_workspace_file_root(&path).unwrap();
        let id = start(201, "workspace".into(), path.clone(), root, "match", true, None, &SearchOptions::default())
            .unwrap()["sessionId"].as_str().unwrap().to_owned();
        disconnect(201);
        assert!(next(201, "workspace", &path, &id, 0).is_err());
        let root = open_workspace_file_root(&path).unwrap();
        assert!(start(201, "workspace".into(), path, root, "match", true, None, &SearchOptions::default()).is_ok());
        disconnect(201);
    }
}
