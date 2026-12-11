//! Host-owned, bounded incremental search over live retained Terminal output.
//! The durable Tab and the caller capability are checked before cache access.
use std::collections::{BTreeMap, VecDeque};

use alera_core::mcp_tab_index::{IndexedPage, SourceWindow, TabTextIndex};
use alera_core::runtime::WorkspaceStatus;
use anyhow::Result;
use serde_json::{json, Value};

use super::requests::read_terminal_text_page;
use super::ServerActor;
use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::session::Session;

const MAX_SOURCES: usize = 8;
const MAX_RETAINED_BYTES: u64 = 512 * 1024;
const STRIDE: u64 = 8 * 1024;
const OVERLAP: u64 = 2 * 1024;
const MAX_NEW_PAGES: usize = 4;
const SOURCE: &str = "terminal";

#[derive(Default)]
pub(super) struct TerminalTabSearchCache {
    sources: VecDeque<CachedSource>,
}

struct CachedSource {
    handle: String,
    window: SourceWindow,
    index: TabTextIndex,
    // Logical page start -> (requested end, actual start, actual end).
    pages: BTreeMap<u64, (u64, u64, u64)>,
}

fn plan_pages(window: SourceWindow) -> Vec<(u64, u64)> {
    let mut result = Vec::new();
    if window.base == window.end {
        return result;
    }
    let mut start = window.base;
    while start < window.end {
        let mut next = (start / STRIDE + 1).saturating_mul(STRIDE);
        // Avoid two logical starts that could align to the same UTF-8 scalar.
        if next.saturating_sub(start) < 4 {
            next = next.saturating_add(STRIDE);
        }
        let end = next.saturating_add(OVERLAP).min(window.end);
        result.push((start, end));
        start = next;
    }
    result
}

impl CachedSource {
    async fn new(handle: &str, window: SourceWindow) -> Result<Self> {
        Ok(Self {
            handle: handle.into(),
            window,
            index: TabTextIndex::open_memory().await?,
            pages: BTreeMap::new(),
        })
    }

    async fn search(
        &mut self,
        session: &mut Session,
        query: &str,
        window: SourceWindow,
        actual_base: u64,
    ) -> Result<Value> {
        self.index.sync_window(SOURCE, window).await?;
        let plan = plan_pages(window);
        let desired: BTreeMap<u64, u64> = plan.iter().copied().collect();
        // Remove old logical pages that no longer belong to the retained
        // window or whose logical start is no longer part of the plan.
        let obsolete: Vec<u64> = self
            .pages
            .iter()
            .filter(|(start, (_, actual_start, actual_end))| {
                !desired.contains_key(start)
                    || *actual_start < window.base
                    || *actual_end > window.end
            })
            .map(|(start, _)| *start)
            .collect();
        for start in obsolete {
            if let Some((_, actual_start, _)) = self.pages.remove(&start) {
                self.index.remove_page(SOURCE, window, actual_start).await?;
            }
        }
        self.window = window;
        let mut added = 0;
        for &(start, end) in plan.iter().rev() {
            if self
                .pages
                .get(&start)
                .is_some_and(|(requested_end, _, actual_end)| {
                    *requested_end == end && *actual_end >= end
                })
            {
                continue;
            }
            if added >= MAX_NEW_PAGES {
                break;
            }
            let (bytes, actual_start, actual_end) =
                read_terminal_text_page(&session.buffer, actual_base, start, end);
            if bytes.is_empty() || actual_start >= actual_end {
                continue;
            }
            let text = String::from_utf8_lossy(&bytes).into_owned();
            if let Some((_, old_start, _)) = self.pages.get(&start).copied() {
                if old_start != actual_start {
                    self.index.remove_page(SOURCE, window, old_start).await?;
                }
            }
            let page = IndexedPage {
                start: actual_start,
                end: actual_end,
                text,
            };
            self.index.put_page(SOURCE, window, &page).await?;
            self.pages.insert(start, (end, actual_start, actual_end));
            added += 1;
        }
        // A negative result is authoritative only for full retained coverage
        // with all planned overlaps present. Truncated UTF-8 tails, LRU
        // bounds, and incomplete warming must fall back to the raw pager.
        let complete = window.base == actual_base
            && plan.iter().all(|(start, end)| {
                self.pages
                    .get(start)
                    .is_some_and(|(expected, actual_start, actual_end)| {
                        *expected == *end
                            && *actual_start <= start.saturating_add(3)
                            && *actual_end >= *end
                    })
            })
            && self.index.missing_ranges(SOURCE, window).await?.is_empty();
        let hit = self.index.find(SOURCE, window, query).await?;
        Ok(
            json!({"available":true,"complete":complete,"indexedPages":added,
            "baseCursor":actual_base,"endCursor":window.end,
            "hit":hit.map(|page|json!({"cursor":page.start,"nextCursor":page.end,"text":page.text}))}),
        )
    }
}

impl TerminalTabSearchCache {
    pub(super) async fn search(&mut self, session: &mut Session, query: &str) -> Value {
        let (base, end) = session.output_stream_range();
        let window = SourceWindow {
            generation: session.instance_id(),
            base: base.max(end.saturating_sub(MAX_RETAINED_BYTES)),
            end,
        };
        let mut cached = if let Some(position) = self
            .sources
            .iter()
            .position(|entry| entry.handle == session.id)
        {
            self.sources.remove(position).unwrap()
        } else {
            match CachedSource::new(&session.id, window).await {
                Ok(entry) => entry,
                Err(_) => return json!({"available":false}),
            }
        };
        if cached.window.generation != window.generation
            || cached.window.base > window.base
            || cached.window.end > window.end
        {
            cached = match CachedSource::new(&session.id, window).await {
                Ok(entry) => entry,
                Err(_) => return json!({"available":false}),
            };
        }
        match cached.search(session, query, window, base).await {
            Ok(result) => {
                self.sources.push_front(cached);
                self.sources.truncate(MAX_SOURCES);
                result
            }
            Err(_) => json!({"available":false}),
        }
    }

    pub(super) fn remove_handle(&mut self, handle: &str) {
        self.sources.retain(|source| source.handle != handle);
    }

    pub(super) fn prune(&mut self, live: &std::collections::HashMap<String, Session>) {
        self.sources.retain(|source| {
            live.get(&source.handle)
                .is_some_and(|session| session.instance_id() == source.window.generation)
        });
    }
}

impl ServerActor {
    /// Invoked only after handle_mcp_agent_request authenticates the local
    /// CLI and verifies its live per-PTY capability.
    pub(super) async fn search_mcp_tab_terminal(&mut self, payload: &Value) -> HostResult<Value> {
        let short = |key: &str, max: usize| -> HostResult<String> {
            payload[key]
                .as_str()
                .filter(|s| !s.trim().is_empty() && s.len() <= max)
                .map(str::to_owned)
                .ok_or_else(|| HostError::format(format!("Invalid {key}.")))
        };
        let tab_id = short("tabId", 128)?;
        let workspace_id = short("targetWorkspaceId", 128)?;
        let query = short("query", 512)?;
        let tab = self
            .runtime_store
            .find_workspace_tab(&tab_id)
            .await
            .map_err(|_| HostError::state("Unable to verify Terminal Tab."))?
            .filter(|tab| tab.workspace_id == workspace_id && tab.kind == "terminal")
            .ok_or_else(|| HostError::unauthorized("Terminal Tab is unavailable."))?;
        let workspace = self
            .runtime_store
            .find_workspace(&workspace_id)
            .await
            .map_err(|_| HostError::state("Unable to verify Terminal workspace."))?
            .filter(|workspace| {
                workspace.status == WorkspaceStatus::Active && workspace.archived_at.is_none()
            })
            .ok_or_else(|| HostError::unauthorized("Terminal workspace is unavailable."))?;
        let handle = tab.payload["terminalSessionId"]
            .as_str()
            .ok_or_else(|| HostError::state("Terminal Tab has no session."))?;
        self.mcp_ui.terminal_search_cache.prune(&self.sessions);
        let session = self
            .sessions
            .get_mut(handle)
            .filter(|s| s.tab_id == tab_id && s.workspace_id == workspace.id)
            .ok_or_else(|| {
                HostError::unauthorized("Terminal Tab no longer matches its session.")
            })?;
        let mut result = self
            .mcp_ui
            .terminal_search_cache
            .search(session, &query)
            .await;
        result["tabId"] = json!(tab_id);
        result["workspaceId"] = json!(workspace_id);
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_plan_covers_window_and_has_fixed_overlap() {
        let w = SourceWindow {
            generation: 1,
            base: STRIDE - 2,
            end: STRIDE * 4 + 1,
        };
        let p = plan_pages(w);
        assert_eq!(p.first().unwrap().0, w.base);
        assert_eq!(p.last().unwrap().1, w.end);
        for pair in p.windows(2) {
            assert!(pair[0].1 >= pair[1].0 + OVERLAP || pair[0].1 == w.end);
            assert!(pair[1].0 - pair[0].0 >= 4);
        }
    }

    #[tokio::test]
    async fn cached_terminal_search_reuses_pages_and_finds_appended_boundary() {
        let mut s = Session::driver_test_stub("cached", 80, 24);
        s.set_max_bytes((STRIDE * 3) as usize);
        s.append_output(&vec![b'x'; (STRIDE - 2) as usize]);
        s.append_output("編譯".as_bytes());
        let mut cache = TerminalTabSearchCache::default();
        let first = cache.search(&mut s, "不存在").await;
        assert_eq!(first["available"], true);
        assert!(first["indexedPages"].as_u64().unwrap() > 0);
        let again = cache.search(&mut s, "不存在").await;
        assert_eq!(again["indexedPages"], 0);
        assert_eq!(again["complete"], true);
        s.append_output("錯誤".as_bytes());
        let hit = cache.search(&mut s, "編譯錯誤").await;
        assert!(hit["indexedPages"].as_u64().unwrap() > 0);
        assert!(hit["hit"]["text"].as_str().unwrap().contains("編譯錯誤"));
        let warm = cache.search(&mut s, "編譯錯誤").await;
        assert_eq!(warm["indexedPages"], 0);
        assert!(warm["hit"].is_object());
    }

    #[tokio::test]
    async fn replaced_source_cannot_return_cached_old_text() {
        let mut a = Session::driver_test_stub("same", 80, 24);
        a.append_output(b"old unique needle");
        let mut cache = TerminalTabSearchCache::default();
        assert!(cache.search(&mut a, "old unique").await["hit"].is_object());
        let mut b = Session::driver_test_stub("same", 80, 24);
        b.append_output(b"new unique needle");
        assert_ne!(a.instance_id(), b.instance_id());
        assert!(cache.search(&mut b, "old unique").await["hit"].is_null());
        assert!(cache.search(&mut b, "new unique").await["hit"].is_object());
        cache.prune(&std::collections::HashMap::new());
        assert!(cache.sources.is_empty());
    }

    #[tokio::test]
    async fn mcp_terminal_large_history_is_bounded_and_eviction_removes_old_hits() {
        let mut s = Session::driver_test_stub("long", 80, 24);
        s.set_max_bytes((MAX_RETAINED_BYTES * 2) as usize);
        s.append_output(b"outside cached tail marker\n");
        s.append_output(&vec![b'x'; MAX_RETAINED_BYTES as usize]);
        s.append_output(b"\nrecent needle");
        let mut cache = TerminalTabSearchCache::default();
        let result = cache.search(&mut s, "recent needle").await;
        assert_eq!(result["available"], true);
        assert!(result["hit"].is_object());
        assert!(result["indexedPages"].as_u64().unwrap() <= MAX_NEW_PAGES as u64);
        let old = cache.search(&mut s, "outside cached tail marker").await;
        assert!(old["hit"].is_null());
        assert_eq!(
            old["complete"], false,
            "a tail-only miss must use raw fallback"
        );
        s.set_max_bytes(64);
        let retained = cache.search(&mut s, "recent needle").await;
        assert!(retained["hit"].is_object());
        s.append_output(&vec![b'z'; 128]);
        let evicted = cache.search(&mut s, "recent needle").await;
        assert_eq!(evicted["available"], true);
        assert!(evicted["hit"].is_null());
    }

    #[tokio::test]
    async fn mcp_terminal_cache_lru_and_revocation_drop_source() {
        let mut cache = TerminalTabSearchCache::default();
        for i in 0..=MAX_SOURCES {
            let mut s = Session::driver_test_stub(&format!("session-{i}"), 80, 24);
            s.append_output(b"needle");
            assert!(cache.search(&mut s, "needle").await["hit"].is_object());
        }
        assert_eq!(cache.sources.len(), MAX_SOURCES);
        assert!(cache
            .sources
            .iter()
            .all(|source| source.handle != "session-0"));
        cache.remove_handle("session-1");
        assert_eq!(cache.sources.len(), MAX_SOURCES - 1);
    }
}
