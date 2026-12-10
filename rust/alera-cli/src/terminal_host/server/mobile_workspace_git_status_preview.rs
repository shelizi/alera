//! Short-lived presentation snapshots, never authoritative Git status.
//! Notifications are dirty hints, not proof that a working tree is unchanged.
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use notify::{Event, EventKind};
use serde_json::Value;

const MAX_ENTRIES: usize = 8;
const MAX_SNAPSHOT_BYTES: usize = 128 * 1024;
const MAX_AGE: Duration = Duration::from_secs(15);

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Key {
    root: PathBuf,
    // Includes workspace, project and instance identity.
    scope: String,
}

impl Key {
    pub(super) fn new(root: &Path, scope: String) -> Self {
        Self { root: root.to_owned(), scope }
    }
}

#[derive(Clone, Copy)]
pub(super) struct ScanToken {
    generation: u64,
    started: Instant,
}

struct Entry {
    key: Key,
    started: Instant,
    snapshot: Arc<Value>,
}

#[derive(Default)]
struct Cache {
    generation: u64,
    writes: usize,
    entries: Vec<Entry>,
}

impl Cache {
    fn begin(&self, now: Instant) -> Option<ScanToken> {
        (self.writes == 0).then_some(ScanToken {
            generation: self.generation,
            started: now,
        })
    }

    fn prune(&mut self, now: Instant) {
        self.entries.retain(|entry| now.saturating_duration_since(entry.started) <= MAX_AGE);
    }

    fn remember(&mut self, key: Key, token: ScanToken, snapshot: Arc<Value>, now: Instant) {
        if self.writes != 0 || token.generation != self.generation ||
            now.saturating_duration_since(token.started) > MAX_AGE {
            return;
        }
        self.prune(now);
        // Do not let an older overlapping scan replace a newer observation.
        if self.entries.iter().any(|entry| entry.key == key && entry.started > token.started) {
            return;
        }
        self.entries.retain(|entry| entry.key != key);
        self.entries.push(Entry { key, started: token.started, snapshot });
        if self.entries.len() > MAX_ENTRIES {
            self.entries.remove(0);
        }
    }

    fn lookup(&mut self, key: &Key, now: Instant) -> Option<Arc<Value>> {
        if self.writes != 0 {
            return None;
        }
        self.prune(now);
        let position = self.entries.iter().position(|entry| &entry.key == key)?;
        let entry = self.entries.remove(position);
        let result = Arc::clone(&entry.snapshot);
        self.entries.push(entry);
        Some(result)
    }

    fn invalidate(&mut self, root: Option<&Path>) {
        self.generation = self.generation.wrapping_add(1);
        self.entries.retain(|entry| root.is_some_and(|root| entry.key.root != root));
    }

    fn note_event(&mut self, root: &Path, event: Option<&Event>) {
        // Metadata outside this worktree may affect other linked worktrees.
        // Overflow, errors and ambiguous paths invalidate all snapshots.
        match event {
            Some(event) if !event.need_rescan() && matches!(event.kind, EventKind::Access(_)) => (),
            Some(event) if !event.need_rescan() && !event.paths.is_empty()
                && event.paths.iter().all(|path| path.strip_prefix(root).is_ok_and(|relative|
                    !relative.as_os_str().is_empty() &&
                    relative.components().next().is_some_and(|component| component.as_os_str() != ".git"))) =>
            {
                self.invalidate(Some(root));
            }
            _ => self.invalidate(None),
        }
    }

    fn begin_write(&mut self) {
        self.writes += 1;
        self.invalidate(None);
    }

    fn end_write(&mut self) {
        self.writes = self.writes.saturating_sub(1);
        self.invalidate(None);
    }
}

static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();

fn cache() -> &'static Mutex<Cache> {
    CACHE.get_or_init(|| Mutex::new(Cache::default()))
}

pub(super) fn begin_scan() -> Option<ScanToken> {
    cache().lock().ok()?.begin(Instant::now())
}

pub(super) fn remember(key: Key, token: Option<ScanToken>, snapshot: &Value) {
    let Some(token) = token else { return };
    // Bound memory even for very long file names; serialization is outside
    // the lock. A cache failure must never fail the authoritative read.
    if !serde_json::to_vec(snapshot).is_ok_and(|bytes| bytes.len() <= MAX_SNAPSHOT_BYTES) {
        return;
    }
    let snapshot = Arc::new(snapshot.clone());
    if let Ok(mut cache) = cache().lock() {
        cache.remember(key, token, snapshot, Instant::now());
    }
}

pub(super) fn lookup(key: &Key) -> Option<Value> {
    let snapshot = cache().lock().ok()?.lookup(key, Instant::now())?;
    Some((*snapshot).clone())
}

pub(super) fn invalidate_root(root: &Path) {
    if let Ok(mut cache) = cache().lock() {
        cache.invalidate(Some(root));
    }
}

pub(super) fn note_event(root: &Path, event: Option<&Event>) {
    if let Ok(mut cache) = cache().lock() {
        cache.note_event(root, event);
    }
}

/// Invalidate before and after every mobile Git write, including failures.
pub(super) struct WriteGuard;

impl WriteGuard {
    pub(super) fn new() -> Self {
        if let Ok(mut cache) = cache().lock() {
            cache.begin_write();
        }
        Self
    }
}

impl Drop for WriteGuard {
    fn drop(&mut self) {
        if let Ok(mut cache) = cache().lock() {
            cache.end_write();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn key(root: &str, scope: &str) -> Key {
        Key::new(Path::new(root), scope.into())
    }

    fn snapshot(n: u32) -> Arc<Value> {
        Arc::new(json!({"items": [{"relativePath": format!("{n}.txt")}]}))
    }

    #[test]
    fn mobile_git_status_preview_reuses_bounded_snapshot_and_isolates_scope() {
        let mut cache = Cache::default();
        let now = Instant::now();
        let original = key("root", "workspace-a");
        let token = cache.begin(now).unwrap();
        cache.remember(original.clone(), token, snapshot(1), now);
        for _ in 0..100 {
            assert_eq!(cache.lookup(&original, now).unwrap(), snapshot(1));
        }
        assert!(cache.lookup(&key("root", "workspace-b"), now).is_none());
        assert!(cache.lookup(&key("other", "workspace-a"), now).is_none());
        for i in 0..MAX_ENTRIES {
            cache.remember(key("other", &i.to_string()), token, snapshot(i as u32), now);
        }
        assert_eq!(cache.entries.len(), MAX_ENTRIES);
        assert!(cache.lookup(&original, now).is_none());
        assert!(cache.lookup(&key("other", "0"), now + MAX_AGE + Duration::from_millis(1)).is_none());
        assert!(cache.entries.is_empty());
    }

    #[test]
    fn mobile_git_status_preview_watcher_hints_and_overflow() {
        use notify::event::{AccessKind, ModifyKind, Flag};
        let mut cache = Cache::default();
        let now = Instant::now();
        let a = key("a", "one");
        let b = key("b", "two");
        for event in [
            Some(Event::new(EventKind::Modify(ModifyKind::Any)).add_path(PathBuf::from("a/.git/index"))),
            Some(Event::new(EventKind::Modify(ModifyKind::Any)).add_path(PathBuf::from("shared/refs/heads/main"))),
            Some(Event::new(EventKind::Access(AccessKind::Read)).set_flag(Flag::Rescan)),
            None,
        ] {
            let token = cache.begin(now).unwrap();
            cache.remember(a.clone(), token, snapshot(1), now);
            cache.remember(b.clone(), token, snapshot(2), now);
            cache.note_event(Path::new("a"), event.as_ref());
            assert!(cache.lookup(&a, now).is_none());
            assert!(cache.lookup(&b, now).is_none());
            cache.remember(a.clone(), token, snapshot(3), now);
            assert!(cache.lookup(&a, now).is_none());
        }
        let token = cache.begin(now).unwrap();
        cache.remember(a.clone(), token, snapshot(1), now);
        cache.remember(b.clone(), token, snapshot(2), now);
        cache.note_event(Path::new("a"), Some(&Event::new(EventKind::Access(AccessKind::Read))));
        assert!(cache.lookup(&a, now).is_some());
        cache.note_event(Path::new("a"), Some(&Event::new(EventKind::Modify(ModifyKind::Any)).add_path(PathBuf::from("a/src/main.rs"))));
        assert!(cache.lookup(&a, now).is_none());
        assert!(cache.lookup(&b, now).is_some());
    }

    #[test]
    fn mobile_git_status_preview_invalidation_rejects_late_scans_and_writes() {
        let mut cache = Cache::default();
        let now = Instant::now();
        let a = key("a", "one");
        let b = key("b", "two");
        let old = cache.begin(now).unwrap();
        cache.remember(a.clone(), old, snapshot(1), now);
        cache.remember(b.clone(), old, snapshot(2), now);
        cache.invalidate(Some(Path::new("a")));
        assert!(cache.lookup(&a, now).is_none());
        assert!(cache.lookup(&b, now).is_some());
        cache.remember(a.clone(), old, snapshot(3), now);
        assert!(cache.lookup(&a, now).is_none());
        let next = cache.begin(now).unwrap();
        cache.begin_write();
        assert!(cache.begin(now).is_none());
        assert!(cache.lookup(&b, now).is_none());
        cache.remember(a.clone(), next, snapshot(4), now);
        cache.end_write();
        cache.remember(a.clone(), next, snapshot(5), now);
        assert!(cache.lookup(&a, now).is_none());
        let newer = now + Duration::from_millis(2);
        let recent = cache.begin(newer).unwrap();
        let earlier = cache.begin(now).unwrap();
        cache.remember(a.clone(), recent, snapshot(6), newer);
        cache.remember(a.clone(), earlier, snapshot(7), newer);
        assert_eq!(cache.lookup(&a, newer).unwrap(), snapshot(6));
        cache.invalidate(None);
        assert!(cache.lookup(&a, newer).is_none());
    }
}
