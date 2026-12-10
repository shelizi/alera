//! Incremental acceleration for verified native Agent conversation searches.
//! Native files remain authoritative. Only visible parsed message text enters
//! the private FTS cache; every candidate is re-read from the verified source.
use std::collections::VecDeque;
use std::fs::{self, File, Metadata};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use alera_core::mcp_tab_index::{IndexedPage, SourceWindow, TabTextIndex};
use anyhow::{ensure, Result};
use serde_json::{json, Value};

use super::agent_history_transcript::{parse_message, Message, MAX_LINE_BYTES};
use super::ServerActor;
use crate::terminal_host::host_error::{HostError, HostResult};

const MAX_SOURCES: usize = 4;
const MAX_TAIL_BYTES: u64 = 512 * 1024;
const MAX_BATCH_BYTES: u64 = 256 * 1024;
const MAX_BATCH_MESSAGES: usize = 64;
const SOURCE: &str = "agentHistory";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct NativeHistorySource {
    pub path: PathBuf,
    pub provider: String,
    pub native_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FileStamp {
    len: u64,
    modified: SystemTime,
    created: Option<SystemTime>,
}

impl FileStamp {
    fn from_metadata(meta: Metadata) -> Result<Self> {
        ensure!(meta.is_file(), "not a native transcript");
        Ok(Self {
            len: meta.len(),
            modified: meta.modified()?,
            created: meta.created().ok(),
        })
    }

    fn from_path(path: &Path) -> Result<Self> {
        Self::from_metadata(fs::metadata(path)?)
    }

    fn verify(&self, file: &File, path: &Path) -> Result<()> {
        ensure!(
            *self == Self::from_metadata(file.metadata()?)? && *self == Self::from_path(path)?,
            "native transcript changed"
        );
        Ok(())
    }

    fn may_extend(&self, next: &Self) -> bool {
        self == next || (next.len > self.len && next.created == self.created)
    }

    fn window(&self) -> SourceWindow {
        SourceWindow {
            generation: 1,
            base: self.len.saturating_sub(MAX_TAIL_BYTES),
            end: self.len,
        }
    }
}

struct Batch {
    next: u64,
    pages: Vec<IndexedPage>,
    read_bytes: u64,
}

/// A bounded read of complete JSONL records. A cut/oversized record is
/// discarded; an incomplete final record is retried only after file change.
fn read_batch(source: &NativeHistorySource, stamp: &FileStamp, start: u64) -> Result<Batch> {
    ensure!(
        start <= stamp.len && start >= stamp.window().base,
        "invalid native scan cursor"
    );
    let mut file = File::open(&source.path)?;
    stamp.verify(&file, &source.path)?;
    let mut at_boundary = start == 0;
    if start > 0 {
        file.seek(SeekFrom::Start(start - 1))?;
        let mut previous = [0; 1];
        file.read_exact(&mut previous)?;
        at_boundary = previous[0] == b'\n';
    }
    let count = (stamp.len - start).min(MAX_BATCH_BYTES);
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = vec![0; count as usize];
    file.read_exact(&mut bytes)?;
    let mut pos = if at_boundary {
        0
    } else {
        bytes
            .iter()
            .position(|byte| *byte == b'\n')
            .map_or(bytes.len(), |i| i + 1)
    };
    let mut pages = Vec::new();
    while pos < bytes.len() && pages.len() < MAX_BATCH_MESSAGES {
        let Some(relative_end) = bytes[pos..].iter().position(|byte| *byte == b'\n') else {
            if bytes.len() - pos > MAX_LINE_BYTES {
                // The next batch sees that its first byte is inside a record.
                pos = bytes.len();
            }
            break;
        };
        let end = pos + relative_end + 1;
        if end - pos <= MAX_LINE_BYTES {
            if let Ok(line) = std::str::from_utf8(&bytes[pos..end]) {
                if let Some(message) =
                    parse_message(&source.provider, line.trim(), &source.native_id)
                {
                    pages.push(IndexedPage {
                        start: start + pos as u64,
                        end: start + end as u64,
                        text: message.text,
                    });
                }
            }
        }
        pos = end;
    }
    stamp.verify(&file, &source.path)?;
    Ok(Batch {
        next: start + pos as u64,
        pages,
        read_bytes: count,
    })
}

/// Never trust a stale FTS row after an in-place edit, replacement or append.
/// Verify the exact record boundary and parse the current original again.
fn verify_candidate(
    source: &NativeHistorySource,
    stamp: &FileStamp,
    page: &IndexedPage,
) -> Result<Option<Message>> {
    ensure!(
        page.start < page.end
            && page.end <= stamp.len
            && page.end - page.start <= MAX_LINE_BYTES as u64,
        "invalid cached native record"
    );
    let mut file = File::open(&source.path)?;
    stamp.verify(&file, &source.path)?;
    if page.start > 0 {
        file.seek(SeekFrom::Start(page.start - 1))?;
        let mut previous = [0; 1];
        file.read_exact(&mut previous)?;
        if previous[0] != b'\n' {
            return Ok(None);
        }
    }
    file.seek(SeekFrom::Start(page.start))?;
    let mut bytes = vec![0; (page.end - page.start) as usize];
    file.read_exact(&mut bytes)?;
    stamp.verify(&file, &source.path)?;
    if bytes.last() != Some(&b'\n') || bytes[..bytes.len() - 1].contains(&b'\n') {
        return Ok(None);
    }
    let message = std::str::from_utf8(&bytes)
        .ok()
        .and_then(|line| parse_message(&source.provider, line.trim(), &source.native_id));
    Ok(message.filter(|message| message.text == page.text))
}

#[derive(Default)]
pub(super) struct NativeHistorySearchCache {
    sources: VecDeque<CachedSource>,
}

struct CachedSource {
    owner: Vec<String>,
    source: NativeHistorySource,
    stamp: FileStamp,
    index: TabTextIndex,
    next: u64,
    stalled: bool,
}

impl CachedSource {
    async fn new(
        owner: Vec<String>,
        source: NativeHistorySource,
        stamp: FileStamp,
    ) -> Result<Self> {
        let next = stamp.window().base;
        Ok(Self {
            owner,
            source,
            stamp,
            index: TabTextIndex::open_memory().await?,
            next,
            stalled: false,
        })
    }

    async fn search(&mut self, stamp: FileStamp, query: &str) -> Result<Value> {
        let window = stamp.window();
        self.index.sync_window(SOURCE, window).await?;
        if self.stamp != stamp {
            self.stalled = false;
        }
        self.stamp = stamp.clone();
        self.next = self.next.max(window.base);
        let mut indexed = 0;
        let mut read_bytes = 0;
        if !self.stalled && self.next < window.end {
            let source = self.source.clone();
            let revision = stamp.clone();
            let cursor = self.next;
            let batch = tokio::task::spawn_blocking(move || read_batch(&source, &revision, cursor))
                .await??;
            read_bytes = batch.read_bytes;
            indexed = batch.pages.len();
            for page in batch.pages {
                self.index.put_page(SOURCE, window, &page).await?;
            }
            self.stalled = batch.next == self.next;
            self.next = batch.next;
        }
        let mut hit = None;
        let mut verified_bytes = 0;
        if let Some(page) = self.index.find(SOURCE, window, query).await? {
            let source = self.source.clone();
            let revision = stamp.clone();
            let end = page.end;
            verified_bytes = page.end - page.start;
            let current =
                tokio::task::spawn_blocking(move || verify_candidate(&source, &revision, &page))
                    .await??;
            let mut message =
                current.ok_or_else(|| anyhow::anyhow!("stale native history candidate"))?;
            message.timestamp = message.timestamp.filter(|value| value.len() <= 64);
            hit = Some(json!({"message":message,"before":end}));
        }
        // Native logs are mutable, unlike the Host's retained PTY stream.
        // A cache miss never suppresses the authoritative backward reader.
        Ok(
            json!({"available":true,"indexedMessages":indexed,"readBytes":read_bytes,
            "verifiedBytes":verified_bytes,"hit":hit}),
        )
    }
}

impl NativeHistorySearchCache {
    pub(super) fn remove_handle(&mut self, handle: &str) {
        self.sources
            .retain(|entry| entry.owner.get(2).is_none_or(|id| id != handle));
    }

    pub(super) async fn search(
        &mut self,
        owner: Vec<String>,
        source: NativeHistorySource,
        query: &str,
    ) -> Value {
        // The current exact owner replaces any retired conversation for this
        // workspace/Tab, even if its Terminal handle changed.
        self.sources
            .retain(|entry| entry.owner == owner || entry.owner.get(..2) != owner.get(..2));
        let path = source.path.clone();
        let stamp = match tokio::task::spawn_blocking(move || FileStamp::from_path(&path)).await {
            Ok(Ok(stamp)) => stamp,
            _ => return json!({"available":false}),
        };
        let previous = self
            .sources
            .iter()
            .position(|entry| entry.owner == owner)
            .and_then(|position| self.sources.remove(position));
        let mut cache = if let Some(old) =
            previous.filter(|old| old.source == source && old.stamp.may_extend(&stamp))
        {
            old
        } else {
            match CachedSource::new(owner, source, stamp.clone()).await {
                Ok(cache) => cache,
                Err(_) => return json!({"available":false}),
            }
        };
        match cache.search(stamp, query).await {
            Ok(result) => {
                self.sources.push_front(cache);
                self.sources.truncate(MAX_SOURCES);
                result
            }
            Err(_) => json!({"available":false}),
        }
    }
}

impl ServerActor {
    /// Only called after the existing local CLI live capability gate.
    pub(super) async fn search_mcp_tab_agent_history(
        &mut self,
        payload: &Value,
    ) -> HostResult<Value> {
        let required = |key: &str, max: usize| -> HostResult<String> {
            payload[key]
                .as_str()
                .filter(|s| {
                    !s.trim().is_empty() && s.len() <= max && !s.chars().any(char::is_control)
                })
                .map(str::to_owned)
                .ok_or_else(|| HostError::format(format!("Invalid {key}.")))
        };
        let workspace = required("targetWorkspaceId", 256)?;
        let tab = required("tabId", 256)?;
        let session = required("targetSessionId", 256)?;
        let conversation = required("conversationId", 256)?;
        let query = required("query", 512)?;
        // Construct the exact same owner proof as the existing history reader.
        // Caller-supplied provider paths, accounts or roots are never accepted.
        let owner_request = json!({"workspaceId":workspace,"tabId":tab,"sessionId":session,
            "conversationId":conversation,"consentToReadMessages":true});
        let source = self
            .resolve_exact_agent_history_source(&owner_request)
            .await?;
        let mut result = self
            .mcp_ui
            .history_search_cache
            .search(
                vec![workspace.clone(), tab.clone(), session, conversation],
                source,
                &query,
            )
            .await;
        result["tabId"] = json!(tab);
        result["workspaceId"] = json!(workspace);
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const NATIVE: &str = "550e8400-e29b-41d4-a716-446655440065";
    fn source(dir: &tempfile::TempDir, provider: &str) -> NativeHistorySource {
        NativeHistorySource {
            path: dir.path().join("native.jsonl"),
            provider: provider.into(),
            native_id: NATIVE.into(),
        }
    }
    fn owner() -> Vec<String> {
        vec![
            "ws".into(),
            "tab".into(),
            "session".into(),
            "conversation".into(),
        ]
    }
    fn append(path: &Path, event: Value) {
        let mut file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .unwrap();
        writeln!(file, "{}", event).unwrap();
    }
    fn claude(text: &str) -> Value {
        json!({"type":"user","sessionId":NATIVE,"message":{"role":"user","content":text}})
    }

    #[tokio::test]
    async fn native_history_warm_hits_read_only_candidate_and_append_is_incremental() {
        let dir = tempfile::tempdir().unwrap();
        let source = source(&dir, "claude");
        append(&source.path, claude("old 編譯錯誤"));
        append(
            &source.path,
            json!({"type":"assistant","sessionId":NATIVE,"message":{"role":"assistant","content":[{"type":"thinking","thinking":"private reasoning"},{"type":"tool_use","input":{"secret":"private tool"}},{"type":"text","text":"visible reply"}]}}),
        );
        let mut cache = NativeHistorySearchCache::default();
        let first = cache.search(owner(), source.clone(), "編譯錯誤").await;
        assert_eq!(first["available"], true);
        assert_eq!(first["indexedMessages"], 2);
        assert_eq!(first["hit"]["message"]["role"], "user");
        assert!(first["hit"]["message"]["text"]
            .as_str()
            .unwrap()
            .contains("編譯錯誤"));
        let warm = cache.search(owner(), source.clone(), "visible reply").await;
        assert_eq!(warm["indexedMessages"], 0);
        assert_eq!(warm["readBytes"], 0);
        assert!(warm["verifiedBytes"].as_u64().unwrap() > 0);
        assert_eq!(warm["hit"]["message"]["role"], "assistant");
        assert!(cache.search(owner(), source.clone(), "private tool").await["hit"].is_null());
        assert!(cache
            .search(owner(), source.clone(), "private reasoning")
            .await["hit"]
            .is_null());
        let old_len = fs::metadata(&source.path).unwrap().len();
        append(&source.path, claude("new 修正完成"));
        let fresh = cache.search(owner(), source.clone(), "修正完成").await;
        assert_eq!(fresh["indexedMessages"], 1);
        assert_eq!(
            fresh["readBytes"],
            fs::metadata(&source.path).unwrap().len() - old_len
        );
        assert_eq!(fresh["hit"]["message"]["text"], "new 修正完成");
    }

    #[tokio::test]
    async fn native_history_rewrite_growing_file_never_returns_stale_hit() {
        let dir = tempfile::tempdir().unwrap();
        let source = source(&dir, "codex");
        let old = json!({"type":"event_msg","payload":{"type":"user_message","message":"old unique needle"}});
        append(&source.path, old);
        let mut cache = NativeHistorySearchCache::default();
        assert!(cache.search(owner(), source.clone(), "old unique").await["hit"].is_object());
        let replacement = json!({"type":"event_msg","payload":{"type":"user_message","message":"new unique needle"}});
        fs::write(&source.path, format!("{}\n", replacement)).unwrap();
        append(
            &source.path,
            json!({"type":"event_msg","payload":{"type":"agent_message","message":"more current text"}}),
        );
        let stale = cache.search(owner(), source.clone(), "old unique").await;
        assert!(stale["hit"].is_null());
        let current = cache.search(owner(), source.clone(), "new unique").await;
        assert_eq!(current["hit"]["message"]["text"], "new unique needle");
        assert_eq!(current["hit"]["message"]["role"], "user");
    }

    #[tokio::test]
    async fn native_history_partial_tail_is_retried_on_append_and_never_indexes_tool_messages() {
        let dir = tempfile::tempdir().unwrap();
        let source = source(&dir, "codex");
        let record=json!({"type":"event_msg","payload":{"type":"agent_message","message":"partial tail complete"}}).to_string();
        fs::write(&source.path, record.as_bytes()).unwrap();
        let mut cache = NativeHistorySearchCache::default();
        assert!(cache.search(owner(), source.clone(), "partial tail").await["hit"].is_null());
        let warm = cache.search(owner(), source.clone(), "partial tail").await;
        assert_eq!(warm["readBytes"], 0);
        fs::OpenOptions::new()
            .append(true)
            .open(&source.path)
            .unwrap()
            .write_all(b"\n")
            .unwrap();
        let complete = cache.search(owner(), source.clone(), "partial tail").await;
        assert_eq!(complete["indexedMessages"], 1);
        assert!(complete["hit"].is_object());
        append(
            &source.path,
            json!({"type":"response_item","payload":{"type":"function_call_output","output":"hidden tool value"}}),
        );
        assert!(cache
            .search(owner(), source.clone(), "hidden tool value")
            .await["hit"]
            .is_null());
    }

    #[tokio::test]
    async fn native_history_large_tail_and_lru_stay_bounded() {
        let dir = tempfile::tempdir().unwrap();
        let source = source(&dir, "claude");
        append(&source.path, claude("outside cached tail marker"));
        let padding = "x".repeat(4096);
        for _ in 0..160 {
            append(&source.path, claude(&padding));
        }
        append(&source.path, claude("recent needle"));
        let mut cache = NativeHistorySearchCache::default();
        let mut found = false;
        for _ in 0..8 {
            let result = cache.search(owner(), source.clone(), "recent needle").await;
            assert_eq!(result["available"], true);
            assert!(result["readBytes"].as_u64().unwrap() <= MAX_BATCH_BYTES);
            assert!(result["indexedMessages"].as_u64().unwrap() <= MAX_BATCH_MESSAGES as u64);
            found |= result["hit"].is_object();
        }
        assert!(found);
        let warm = cache.search(owner(), source.clone(), "recent needle").await;
        assert_eq!(warm["readBytes"], 0);
        assert!(warm["hit"].is_object());
        assert!(cache
            .search(owner(), source.clone(), "outside cached tail marker")
            .await["hit"]
            .is_null());
        for i in 0..MAX_SOURCES {
            let mut other = owner();
            other[1] = format!("tab-{i}");
            let result = cache.search(other, source.clone(), "recent needle").await;
            assert_eq!(result["available"], true);
        }
        assert_eq!(cache.sources.len(), MAX_SOURCES);
        assert!(cache.sources.iter().all(|entry| entry.owner != owner()));
        cache.remove_handle("session");
        assert!(cache.sources.is_empty());
    }

    #[tokio::test]
    async fn native_history_new_conversation_drops_previous_owner_cache() {
        let dir = tempfile::tempdir().unwrap();
        let source = source(&dir, "claude");
        append(&source.path, claude("first conversation needle"));
        let mut cache = NativeHistorySearchCache::default();
        assert!(cache
            .search(owner(), source.clone(), "first conversation")
            .await["hit"]
            .is_object());
        let mut next_owner = owner();
        next_owner[3] = "new-conversation".into();
        let next_source = NativeHistorySource {
            path: dir.path().join("next.jsonl"),
            ..source
        };
        append(&next_source.path, claude("second conversation"));
        assert!(cache
            .search(
                next_owner.clone(),
                next_source.clone(),
                "second conversation"
            )
            .await["hit"]
            .is_object());
        assert_eq!(cache.sources.len(), 1);
        assert_eq!(cache.sources[0].owner, next_owner);
        assert!(cache
            .search(next_owner, next_source, "first conversation")
            .await["hit"]
            .is_null());
    }
}
