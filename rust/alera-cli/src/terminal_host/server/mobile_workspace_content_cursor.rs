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
    read_workspace_text_snapshot_from_root,
};
use regex::{Regex, RegexBuilder};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::terminal_host::host_error::{HostError, HostResult};

const MAX_FILE_BYTES: u64 = 512 * 1024;
const MAX_SCAN_BYTES: u64 = 256 * 1024 * 1024;
const MAX_ENTRIES: usize = 30_000;
const MAX_MATCHES: usize = 4_000;
const MAX_RESULT_BYTES: usize = 8 * 1024 * 1024;
const PAGE_MATCHES: usize = 64;
const PAGE_RESULT_BYTES: usize = 128 * 1024;
const PAGE_ENTRIES: usize = 256;
const PAGE_BYTES: u64 = 8 * 1024 * 1024;
const PAGE_TIME: Duration = Duration::from_millis(300);
const IDLE_TTL: Duration = Duration::from_secs(180);
const MAX_SESSIONS: usize = 8;

struct FileCursor {
    path: String,
    text: String,
    offset: usize,
    line: usize,
    column: usize,
    hash: Option<String>,
}

impl FileCursor {
    fn new(path: String, text: String) -> Self {
        Self { path, text, offset: 0, line: 1, column: 1, hash: None }
    }

    fn next_match(&mut self, regex: &Regex) -> Option<Value> {
        let text = self.text.as_str();
        let hit = regex.find_at(text, self.offset)?;
        let gap = &text[self.offset..hit.start()];
        let newlines = gap.bytes().filter(|byte| *byte == b'\n').count();
        if newlines > 0 {
            self.line += newlines;
            self.column = 1 + gap.rsplit('\n').next()?.encode_utf16().count();
        } else {
            self.column += gap.encode_utf16().count();
        }
        let matched = hit.as_str();
        let before = text[..hit.start()].chars().rev()
            .take_while(|ch| *ch != '\n').take(48).collect::<Vec<_>>()
            .into_iter().rev().collect::<String>();
        let mut after = String::new();
        let mut tail = text[hit.end()..].chars().peekable();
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
        self.offset = hit.end();
        self.column += matched.encode_utf16().count();
        Some(item)
    }
}

struct Scan {
    root: WorkspaceFileRoot,
    walker: ignore::Walk,
    regex: Regex,
    file: Option<FileCursor>,
    pending: Option<Value>,
    visited: usize,
    scanned: usize,
    skipped: usize,
    bytes: u64,
    matches: usize,
    result_bytes: usize,
    done: bool,
    limited: bool,
}

impl Scan {
    fn new(root: WorkspaceFileRoot, query: &str, case_sensitive: bool) -> HostResult<Self> {
        if query.is_empty() || query.encode_utf16().count() > 256
            || query.contains(['\r', '\n', '\0'])
        {
            return Err(HostError::format("Search requires 1–256 UTF-16 units on one line"));
        }
        let regex = RegexBuilder::new(&regex::escape(query))
            .case_insensitive(!case_sensitive)
            .build().map_err(|_| HostError::format("Invalid search text"))?;
        let base = root.canonical_path();
        let worktrees = nested_git_worktree_paths(base);
        let mut builder = ignore::WalkBuilder::new(base);
        builder.follow_links(false).hidden(false).git_ignore(true)
            .git_global(false).git_exclude(true).require_git(false)
            .filter_entry(move |entry| {
                let path = entry.path();
                if entry.depth() == 0 { return true; }
                if is_protected_workspace_path(path) || worktrees.contains(path) {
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
        Ok(Self { root, walker, regex, file: None, pending: None, visited: 0,
            scanned: 0, skipped: 0, bytes: 0, matches: 0, result_bytes: 0,
            done: false, limited: false })
    }

    fn limit(&mut self) {
        self.done = true;
        self.limited = true;
        self.file = None;
        self.pending = None;
    }

    fn page(&mut self, cancelled: &AtomicBool) -> HostResult<Value> {
        let start = Instant::now();
        let initial_entries = self.visited;
        let initial_bytes = self.bytes;
        let mut items = Vec::new();
        let mut page_bytes = 0;
        let mut progressed = false;
        while !self.done {
            if cancelled.load(Ordering::Acquire) {
                return Err(HostError::state("Workspace search cancelled"));
            }
            if progressed && (items.len() >= PAGE_MATCHES
                || self.visited - initial_entries >= PAGE_ENTRIES
                || self.bytes - initial_bytes >= PAGE_BYTES
                || start.elapsed() >= PAGE_TIME)
            {
                break;
            }
            progressed = true;
            let hit = self.pending.take().or_else(|| {
                self.file.as_mut().and_then(|file| file.next_match(&self.regex))
            });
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
            let Ok(Some(mut text)) = read_workspace_text_snapshot_from_root(
                &self.root, &relative, MAX_FILE_BYTES
            ) else { self.skipped += 1; continue; };
            if text.len() as u64 != size {
                self.skipped += 1;
                continue;
            }
            if text.starts_with('\u{feff}') { text.drain(..3); }
            self.scanned += 1;
            self.file = Some(FileCursor::new(relative, text));
        }
        if cancelled.load(Ordering::Acquire) {
            return Err(HostError::state("Workspace search cancelled"));
        }
        Ok(json!({
            "items": items, "scannedFiles": self.scanned,
            "skippedFiles": self.skipped, "limited": self.limited,
            "done": self.done, "totalMatches": self.matches,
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
) -> HostResult<Value> {
    let scan = Scan::new(root, query, case_sensitive)?;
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
        "query": query, "caseSensitive": case_sensitive}))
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

    #[test]
    fn content_cursor_pages_replay_exact_dense_file_and_owner_scope() {
        let dir = tempfile::tempdir().unwrap();
        let root_path = dir.path().to_string_lossy().to_string();
        fs::write(dir.path().join("dense.txt"), "😀needle needle\r\n".repeat(100)).unwrap();
        let root = open_workspace_file_root(&root_path).unwrap();
        let id = start(101, "workspace".into(), root_path.clone(), root, "needle", true)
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
        let mut scan = Scan::new(root, "match", true).unwrap();
        let cancelled = AtomicBool::new(true);
        assert!(scan.page(&cancelled).is_err());
        assert_eq!(scan.visited, 0);
        let root = open_workspace_file_root(&path).unwrap();
        let id = start(201, "workspace".into(), path.clone(), root, "match", true)
            .unwrap()["sessionId"].as_str().unwrap().to_owned();
        disconnect(201);
        assert!(next(201, "workspace", &path, &id, 0).is_err());
        let root = open_workspace_file_root(&path).unwrap();
        assert!(start(201, "workspace".into(), path, root, "match", true).is_ok());
        disconnect(201);
    }
}
