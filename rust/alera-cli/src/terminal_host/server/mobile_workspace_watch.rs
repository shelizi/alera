//! Connection-owned invalidation subscriptions. Share a single native
//! watcher per canonical registered root, independent of Terminal Pulse.
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use notify::event::{CreateKind, ModifyKind, RemoveKind};
use notify::{Config, Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use serde_json::{json, Value};
use uuid::Uuid;

use super::super::ServerCommand;
use super::{mobile_workspace_content_index, note_workspace_content_change};
use crate::terminal_host::host_error::{HostError, HostResult};
use alera_core::workspace_files::is_protected_workspace_path;

const MAX_ROOTS: usize = 8;
const MAX_SUBSCRIPTIONS: usize = 64;
const MAX_PER_CONNECTION: usize = 8;
const MAX_PATHS: usize = 128;
const MAX_PATH_BYTES: usize = 64 * 1024;
const QUIET: Duration = Duration::from_millis(120);
const DEADLINE: Duration = Duration::from_millis(750);

#[derive(Default)]
struct DirtyBatch {
    filenames_changed: bool,
    all: bool,
    paths: HashSet<PathBuf>,
    bytes: usize,
}

impl DirtyBatch {
    fn broad(&mut self) {
        self.all = true;
        self.paths.clear();
        self.bytes = 0;
    }

    fn path(&mut self, path: &Path) {
        if self.all || self.paths.contains(path) {
            return;
        }
        let bytes = path.as_os_str().len();
        if self.paths.len() >= MAX_PATHS || self.bytes.saturating_add(bytes) > MAX_PATH_BYTES {
            self.broad();
        } else {
            self.bytes += bytes;
            self.paths.insert(path.to_path_buf());
        }
    }

    fn dirty(&self) -> bool {
        self.all || !self.paths.is_empty()
    }

    fn invalidate(self, root: &Path) {
        if self.all {
            note_workspace_content_change(root, None);
        } else {
            let mut event = Event::new(EventKind::Modify(ModifyKind::Any));
            event.paths.extend(self.paths);
            note_workspace_content_change(root, Some(&event));
        }
    }
}

/// Ignore reads and Git object/log churn. Root loss and ambiguous events
/// invalidate conservatively; no native event path is sent over the wire.
fn git_hint(relative: &Path) -> bool {
    let Some(first) = relative.components().next() else {
        return true;
    };
    first.as_os_str().to_str().is_some_and(|name| {
        matches!(
            name,
            "HEAD"
                | "index"
                | "packed-refs"
                | "config"
                | "config.worktree"
                | "MERGE_HEAD"
                | "CHERRY_PICK_HEAD"
                | "REVERT_HEAD"
                | "REBASE_HEAD"
                | "refs"
                | "info"
                | "rebase-merge"
                | "rebase-apply"
                | "sequencer"
        )
    })
}

fn nested_git_hint(relative: &Path) -> bool {
    let mut components = relative.components();
    while let Some(component) = components.next() {
        if component
            .as_os_str()
            .to_str()
            .is_some_and(|s| s.eq_ignore_ascii_case(".git"))
        {
            return git_hint(components.as_path());
        }
    }
    false
}

fn record_event(root: &Path, metadata: &[PathBuf], event: &Event, batch: &mut DirtyBatch) {
    if event.need_rescan() || event.paths.is_empty() && !matches!(event.kind, EventKind::Access(_))
    {
        batch.broad();
        return;
    }
    if matches!(event.kind, EventKind::Access(_)) {
        return;
    }
    let precise = matches!(
        event.kind,
        EventKind::Create(CreateKind::Any | CreateKind::File)
            | EventKind::Remove(RemoveKind::Any | RemoveKind::File)
            | EventKind::Modify(
                ModifyKind::Any
                    | ModifyKind::Data(_)
                    | ModifyKind::Metadata(_)
                    | ModifyKind::Name(_)
            )
    );
    for path in &event.paths {
        if metadata
            .iter()
            .any(|dir| path.strip_prefix(dir).is_ok_and(git_hint))
        {
            batch.broad();
            continue;
        }
        let Ok(relative) = path.strip_prefix(root) else {
            continue;
        };
        if mobile_workspace_content_index::is_edit_staging_path(relative) {
            continue;
        }
        if is_protected_workspace_path(relative) {
            if nested_git_hint(relative) {
                batch.broad();
            }
            continue;
        }
        if relative.as_os_str().is_empty() || !precise {
            batch.broad();
        } else {
            // Windows reports ordinary writes as Modify(Any). Structural
            // events and ignore rules must still refresh the file list.
            batch.filenames_changed |=
                !matches!(event.kind, EventKind::Modify(ModifyKind::Data(_)))
                    && !(cfg!(windows) && matches!(event.kind, EventKind::Modify(ModifyKind::Any)))
                    || relative.file_name().is_some_and(|name| {
                        matches!(
                            name.to_string_lossy().to_ascii_lowercase().as_str(),
                            ".gitignore" | ".ignore" | ".rgignore"
                        )
                    });
            batch.path(path);
        }
    }
}

#[derive(Default)]
struct Signals {
    pending: Mutex<DirtyBatch>,
    queued: AtomicBool,
    registered: AtomicBool,
    failed: AtomicBool,
    cancelled: AtomicBool,
}

struct RootWatch {
    journal: Arc<alera_core::workspace_files::QuickOpenWatchJournal>,
    generation: Uuid,
    signals: Arc<Signals>,
    wake: mpsc::SyncSender<()>,
    subscribers: HashMap<String, (u64, String)>,
}

impl Drop for RootWatch {
    fn drop(&mut self) {
        self.journal.deactivate();
        self.signals.cancelled.store(true, Ordering::Release);
        let _ = self.wake.try_send(());
    }
}

fn git_metadata(root: &Path) -> Vec<PathBuf> {
    let Ok(repo) = git2::Repository::discover(root) else {
        return Vec::new();
    };
    if repo
        .workdir()
        .and_then(|p| dunce::canonicalize(p).ok())
        .as_deref()
        != Some(root)
    {
        return Vec::new();
    }
    let mut dirs = Vec::new();
    for path in [repo.path(), repo.commondir()] {
        if let Ok(path) = dunce::canonicalize(path) {
            if !dirs.contains(&path) {
                dirs.push(path);
            }
        }
    }
    dirs
}

impl RootWatch {
    fn start(
        root: PathBuf,
        inbox: tokio::sync::mpsc::UnboundedSender<ServerCommand>,
    ) -> HostResult<Self> {
        let generation = Uuid::new_v4();
        let signals = Arc::new(Signals::default());
        let (wake, rx) = mpsc::sync_channel::<()>(1);
        let journal = alera_core::workspace_files::QuickOpenWatchJournal::new(root.clone());
        let changes = journal.clone();
        let callback = signals.clone();
        let callback_root = root.clone();
        let callback_wake = wake.clone();
        let metadata = git_metadata(&root);
        let callback_metadata = metadata.clone();
        let watch_error = |error: notify::Error| {
            HostError::state(format!("Workspace watcher unavailable: {error}"))
        };
        let mut watcher = RecommendedWatcher::new(
            move |result: notify::Result<Event>| {
                if callback.cancelled.load(Ordering::Acquire) {
                    return;
                }
                let Ok(mut batch) = callback.pending.lock() else {
                    return;
                };
                match result {
                    Ok(event) => {
                        record_event(&callback_root, &callback_metadata, &event, &mut batch);
                        if batch.all {
                            changes.invalidate();
                        } else if batch.filenames_changed
                            && !matches!(event.kind, EventKind::Access(_))
                        {
                            changes.record(&event.paths);
                        }
                    }
                    Err(_) => {
                        changes.deactivate();
                        callback.failed.store(true, Ordering::Release);
                        batch.broad();
                    }
                }
                if batch.dirty() {
                    let _ = callback_wake.try_send(());
                }
            },
            Config::default().with_follow_symlinks(false),
        )
        .map_err(watch_error)?;
        watcher
            .watch(&root, RecursiveMode::Recursive)
            .map_err(watch_error)?;
        // Linked worktrees have a private index/HEAD and shared refs outside
        // the working directory. Only watch Git-discovered admin directories.
        for dir in &metadata {
            if dir.starts_with(&root) {
                continue;
            }
            watcher
                .watch(dir, RecursiveMode::NonRecursive)
                .map_err(watch_error)?;
            for name in ["refs", "info"] {
                let child = dir.join(name);
                if child.is_dir()
                    && !std::fs::symlink_metadata(&child).is_ok_and(|m| m.file_type().is_symlink())
                {
                    watcher
                        .watch(&child, RecursiveMode::Recursive)
                        .map_err(watch_error)?;
                }
            }
        }
        let worker = signals.clone();
        thread::Builder::new()
            .name("mobile-workspace-watch".into())
            .spawn(move || {
                // The worker owns and drops native watches, never the actor.
                let _watcher = watcher;
                while rx.recv().is_ok() {
                    if worker.cancelled.load(Ordering::Acquire) {
                        break;
                    }
                    let deadline = Instant::now() + DEADLINE;
                    loop {
                        let delay = QUIET.min(deadline.saturating_duration_since(Instant::now()));
                        if delay.is_zero() || rx.recv_timeout(delay).is_err() {
                            break;
                        }
                        if worker.cancelled.load(Ordering::Acquire) {
                            return;
                        }
                    }
                    if worker.cancelled.load(Ordering::Acquire) {
                        break;
                    }
                    // At most one queued actor notice per root. Acknowledgement
                    // wakes this worker if changes accumulated in the meantime.
                    if !worker.registered.load(Ordering::Acquire)
                        || worker.queued.load(Ordering::Acquire)
                    {
                        continue;
                    }
                    let batch = match worker.pending.lock() {
                        Ok(mut pending) if pending.dirty() => std::mem::take(&mut *pending),
                        Ok(_) => continue,
                        Err(_) => break,
                    };
                    worker.queued.store(true, Ordering::Release);
                    let filenames_changed = batch.all || batch.filenames_changed;
                    batch.invalidate(&root);
                    if !root.is_dir() {
                        worker.failed.store(true, Ordering::Release);
                    }
                    if inbox
                        .send(ServerCommand::MobileWorkspaceWatchChanged {
                            root: root.clone(),
                            generation,
                            filenames_changed,
                        })
                        .is_err()
                    {
                        break;
                    }
                    if worker.failed.load(Ordering::Acquire) {
                        break;
                    }
                }
            })
            .map_err(|error| {
                HostError::state(format!("Workspace watcher worker unavailable: {error}"))
            })?;
        Ok(Self {
            journal,
            generation,
            signals,
            wake,
            subscribers: HashMap::new(),
        })
    }
}

#[derive(Default)]
pub(super) struct Registry {
    roots: HashMap<PathBuf, RootWatch>,
    pending: HashMap<(u64, String), Uuid>,
}

/// A client-provided opaque ID makes stop/disconnect safe even before a
/// start reply. The private nonce rejects a retired/reused reservation.
pub(super) struct Reservation {
    owner: u64,
    id: String,
    nonce: Uuid,
}

impl Drop for Reservation {
    fn drop(&mut self) {
        if let Ok(mut registry) = registry().lock() {
            registry.cancel_pending(self);
        }
    }
}

impl Registry {
    fn reserve(&mut self, owner: u64, id: String) -> HostResult<Reservation> {
        if Uuid::parse_str(&id)
            .ok()
            .is_none_or(|value| value.to_string() != id)
        {
            return Err(HostError::format("Invalid workspace watchId"));
        }
        let active = self
            .roots
            .values()
            .map(|watch| watch.subscribers.len())
            .sum::<usize>();
        let owned = self
            .roots
            .values()
            .flat_map(|watch| watch.subscribers.values())
            .filter(|(client, _)| *client == owner)
            .count();
        if active + self.pending.len() >= MAX_SUBSCRIPTIONS
            || owned
                + self
                    .pending
                    .keys()
                    .filter(|(client, _)| *client == owner)
                    .count()
                >= MAX_PER_CONNECTION
            || self.pending.keys().any(|(_, token)| token == &id)
            || self
                .roots
                .values()
                .any(|watch| watch.subscribers.contains_key(&id))
        {
            return Err(HostError::state("Workspace watch reservation unavailable"));
        }
        let nonce = Uuid::new_v4();
        self.pending.insert((owner, id.clone()), nonce);
        Ok(Reservation { owner, id, nonce })
    }

    fn ensure_pending(&self, reservation: &Reservation, root: &Path) -> HostResult<()> {
        if self
            .pending
            .get(&(reservation.owner, reservation.id.clone()))
            != Some(&reservation.nonce)
        {
            return Err(HostError::state("Workspace watch start was cancelled"));
        }
        self.check_capacity(reservation.owner, root)
    }

    fn cancel_pending(&mut self, reservation: &Reservation) {
        let key = (reservation.owner, reservation.id.clone());
        if self.pending.get(&key) == Some(&reservation.nonce) {
            self.pending.remove(&key);
        }
    }

    fn finish_pending(
        &mut self,
        reservation: &Reservation,
        workspace: &str,
        root: &Path,
    ) -> HostResult<Value> {
        self.ensure_pending(reservation, root)?;
        self.cancel_pending(reservation);
        self.subscribe(reservation.owner, workspace, root, reservation.id.clone())
    }

    fn check_capacity(&self, owner: u64, root: &Path) -> HostResult<()> {
        let total = self
            .roots
            .values()
            .map(|watch| watch.subscribers.len())
            .sum::<usize>();
        let owned = self
            .roots
            .values()
            .flat_map(|watch| watch.subscribers.values())
            .filter(|(client, _)| *client == owner)
            .count();
        if total >= MAX_SUBSCRIPTIONS
            || owned >= MAX_PER_CONNECTION
            || (!self.roots.contains_key(root) && self.roots.len() >= MAX_ROOTS)
        {
            return Err(HostError::state(
                "Workspace watch limit reached; close another workspace",
            ));
        }
        Ok(())
    }

    #[cfg(test)]
    fn start(
        &mut self,
        owner: u64,
        workspace: &str,
        root: PathBuf,
        inbox: tokio::sync::mpsc::UnboundedSender<ServerCommand>,
    ) -> HostResult<Value> {
        self.check_capacity(owner, &root)?;
        if !self.roots.contains_key(&root) {
            let watch = RootWatch::start(root.clone(), inbox)?;
            self.insert(root.clone(), watch);
        }
        self.subscribe(owner, workspace, &root, Uuid::new_v4().to_string())
    }

    fn insert(&mut self, root: PathBuf, watch: RootWatch) {
        watch.journal.activate();
        watch.signals.registered.store(true, Ordering::Release);
        let _ = watch.wake.try_send(());
        self.roots.insert(root, watch);
    }

    fn subscribe(
        &mut self,
        owner: u64,
        workspace: &str,
        root: &Path,
        id: String,
    ) -> HostResult<Value> {
        self.check_capacity(owner, root)?;
        let watch = self
            .roots
            .get_mut(root)
            .ok_or_else(|| HostError::state("Workspace watch unavailable"))?;
        if watch.signals.failed.load(Ordering::Acquire) {
            return Err(HostError::state("Workspace watch stopped; retry shortly"));
        }
        watch
            .subscribers
            .insert(id.clone(), (owner, workspace.to_owned()));
        Ok(json!({"watchId": id, "workspaceId": workspace}))
    }

    fn stop(&mut self, owner: u64, id: &str) {
        self.pending.remove(&(owner, id.to_owned()));
        self.roots.retain(|_, watch| {
            if watch
                .subscribers
                .get(id)
                .is_some_and(|(client, _)| *client == owner)
            {
                watch.subscribers.remove(id);
            }
            !watch.subscribers.is_empty()
        });
    }

    fn disconnect(&mut self, owner: u64) {
        self.pending.retain(|(client, _), _| *client != owner);
        self.roots.retain(|_, watch| {
            watch.subscribers.retain(|_, (client, _)| *client != owner);
            !watch.subscribers.is_empty()
        });
    }

    // Pulse duplicates native events. Explicit mutations also enqueue a
    // fallback in the same bounded batch in case the OS misses a write.
    fn covered(&self, workspace: &str, mutation: bool) -> HashSet<u64> {
        let mut owners = HashSet::new();
        for watch in self.roots.values() {
            if watch.signals.failed.load(Ordering::Acquire) {
                continue;
            }
            let mut matching = watch
                .subscribers
                .values()
                .filter(|(_, id)| id == workspace)
                .map(|(owner, _)| *owner)
                .peekable();
            if matching.peek().is_none() {
                continue;
            }
            if mutation {
                let Ok(mut pending) = watch.signals.pending.lock() else {
                    continue;
                };
                pending.broad();
                watch.journal.invalidate();
                let _ = watch.wake.try_send(());
            }
            owners.extend(matching);
        }
        owners
    }

    fn notice(&mut self, root: &Path, generation: Uuid) -> Option<(HashSet<(u64, String)>, bool)> {
        let watch = self
            .roots
            .get(root)
            .filter(|watch| watch.generation == generation)?;
        let failed = watch.signals.failed.load(Ordering::Acquire);
        let subscribers = watch.subscribers.values().cloned().collect();
        if failed {
            self.roots.remove(root);
        } else {
            watch.signals.queued.store(false, Ordering::Release);
            let _ = watch.wake.try_send(());
        }
        Some((subscribers, failed))
    }
}

static REGISTRY: OnceLock<Mutex<Registry>> = OnceLock::new();
fn registry() -> &'static Mutex<Registry> {
    REGISTRY.get_or_init(|| Mutex::new(Registry::default()))
}

pub(super) fn reserve(owner: u64, id: String) -> HostResult<Reservation> {
    registry()
        .lock()
        .map_err(|_| HostError::state("Workspace watch registry unavailable"))?
        .reserve(owner, id)
}

pub(super) fn start(
    reservation: &Reservation,
    workspace: &str,
    root: PathBuf,
    inbox: tokio::sync::mpsc::UnboundedSender<ServerCommand>,
) -> HostResult<Value> {
    fn lock() -> HostResult<std::sync::MutexGuard<'static, Registry>> {
        registry()
            .lock()
            .map_err(|_| HostError::state("Workspace watch registry unavailable"))
    }
    {
        let mut current = lock()?;
        current.ensure_pending(reservation, &root)?;
        if current.roots.contains_key(&root) {
            return current.finish_pending(reservation, workspace, &root);
        }
    }
    // Native recursive registration may be slow. Never hold the registry
    // lock (also used by the server actor) across it. Serialize cold starts
    // on the already bounded blocking request lane.
    static START_GATE: Mutex<()> = Mutex::new(());
    let _start = START_GATE
        .lock()
        .map_err(|_| HostError::state("Workspace watch setup unavailable"))?;
    {
        let mut current = lock()?;
        current.ensure_pending(reservation, &root)?;
        if current.roots.contains_key(&root) {
            return current.finish_pending(reservation, workspace, &root);
        }
    }
    let watch = RootWatch::start(root.clone(), inbox)?;
    let mut current = lock()?;
    current.ensure_pending(reservation, &root)?;
    if watch.signals.failed.load(Ordering::Acquire) {
        return Err(HostError::state("Workspace watch stopped during setup"));
    }
    current.insert(root.clone(), watch);
    current.finish_pending(reservation, workspace, &root)
}

pub(super) fn stop(owner: u64, id: &str) {
    if let Ok(mut registry) = registry().lock() {
        registry.stop(owner, id);
    }
}

pub(super) fn disconnect(owner: u64) {
    if let Ok(mut registry) = registry().lock() {
        registry.disconnect(owner);
    }
}

pub(in crate::terminal_host::server) fn covered(workspace: &str, mutation: bool) -> HashSet<u64> {
    registry()
        .lock()
        .map(|r| r.covered(workspace, mutation))
        .unwrap_or_default()
}

pub(super) fn notice(root: &Path, generation: Uuid) -> Option<(HashSet<(u64, String)>, bool)> {
    registry().lock().ok()?.notice(root, generation)
}

#[cfg(test)]
mod tests {
    use super::*;
    use notify::event::{AccessKind, AccessMode};

    #[test]
    fn content_changes_keep_names_until_a_structural_event() {
        let root = PathBuf::from("workspace");
        let mut batch = DirtyBatch::default();
        let write = Event::new(EventKind::Modify(ModifyKind::Data(
            notify::event::DataChange::Content,
        )));
        record_event(
            &root,
            &[],
            &write.clone().add_path(root.join("a")),
            &mut batch,
        );
        assert!(batch.dirty() && !batch.filenames_changed);
        record_event(
            &root,
            &[],
            &Event::new(EventKind::Create(CreateKind::File)).add_path(root.join("a")),
            &mut batch,
        );
        assert!(batch.filenames_changed);
        let mut batch = DirtyBatch::default();
        record_event(
            &root,
            &[],
            &write.add_path(root.join(".gitignore")),
            &mut batch,
        );
        assert!(batch.filenames_changed);
    }

    #[test]
    fn hints_are_bounded_and_skip_read_and_git_object_churn() {
        let root = PathBuf::from("workspace");
        let mut batch = DirtyBatch::default();
        record_event(
            &root,
            &[],
            &Event::new(EventKind::Access(AccessKind::Close(AccessMode::Read)))
                .add_path(root.join("a")),
            &mut batch,
        );
        record_event(
            &root,
            &[],
            &Event::new(EventKind::Create(CreateKind::File))
                .add_path(root.join(".git/objects/aa/123")),
            &mut batch,
        );
        assert!(!batch.dirty());
        record_event(
            &root,
            &[],
            &Event::new(EventKind::Create(CreateKind::File)).add_path(root.join("ignored/new")),
            &mut batch,
        );
        assert_eq!(batch.paths.len(), 1);
        for i in 0..1000 {
            batch.path(&root.join(format!("file-{i}")));
        }
        assert!(batch.all);
        assert!(batch.paths.is_empty());
        let mut batch = DirtyBatch::default();
        record_event(
            &root,
            &[],
            &Event::new(EventKind::Modify(ModifyKind::Any)).add_path(root.join(".git/index")),
            &mut batch,
        );
        assert!(batch.all);
    }

    #[test]
    fn watched_mobile_refresh_uses_scoped_deltas_and_mutation_fallback() {
        use alera_core::workspace_files::{
            refresh_workspace_quick_open_session_without_symlinks as build,
            stop_workspace_quick_open_session,
        };
        let directory = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(directory.path()).unwrap();
        std::fs::create_dir(root.join("src")).unwrap();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut registry = Registry::default();
        registry.start(1, "a", root.clone(), tx).unwrap();
        assert_eq!(registry.covered("a", false), HashSet::from([1]));
        assert!(registry.covered("other", false).is_empty());
        let scan = |previous| build(root.to_string_lossy().into_owned(), vec![], previous).unwrap();
        let (old, first_delta) = scan(None);
        assert!(!first_delta);
        std::fs::write(root.join("src/new.txt"), "new").unwrap();
        let mut receive = || {
            let until = Instant::now() + Duration::from_secs(5);
            loop {
                if let Ok(ServerCommand::MobileWorkspaceWatchChanged { generation, .. }) =
                    rx.try_recv()
                {
                    return generation;
                }
                assert!(Instant::now() < until);
                thread::sleep(Duration::from_millis(20));
            }
        };
        let generation = receive();
        registry.notice(&root, generation).unwrap();
        let (next, delta) = scan(Some(old.id.clone()));
        assert!(delta);
        assert_eq!(next.indexed_file_count, old.indexed_file_count + 1);
        for _ in 0..10 {
            assert_eq!(registry.covered("a", true), HashSet::from([1]));
        }
        assert_eq!(receive(), generation);
        registry.notice(&root, generation).unwrap();
        let (full, delta) = scan(Some(next.id.clone()));
        assert!(!delta);
        assert_eq!(full.indexed_file_count, next.indexed_file_count);
        registry.disconnect(1);
        assert!(registry.covered("a", false).is_empty());
        for session in [old, next, full] {
            let _ = stop_workspace_quick_open_session(session);
        }
    }

    #[test]
    fn plain_folder_watch_is_shared_owned_and_retired() {
        let directory = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(directory.path()).unwrap();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut registry = Registry::default();
        let a = registry.start(1, "a", root.clone(), tx.clone()).unwrap();
        let b = registry.start(1, "a", root.clone(), tx.clone()).unwrap();
        let c = registry.start(2, "b", root.clone(), tx.clone()).unwrap();
        assert_eq!(registry.roots.len(), 1);
        let generation = registry.roots[&root].generation;
        registry.stop(2, a["watchId"].as_str().unwrap());
        assert_eq!(registry.roots[&root].subscribers.len(), 3);
        std::fs::write(root.join("new.txt"), "new").unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        let notice = loop {
            if let Ok(ServerCommand::MobileWorkspaceWatchChanged {
                root, generation, ..
            }) = rx.try_recv()
            {
                break (root, generation);
            }
            assert!(
                Instant::now() < deadline,
                "native file watch did not deliver"
            );
            thread::sleep(Duration::from_millis(20));
        };
        assert_eq!(notice, (root.clone(), generation));
        let (subscribers, failed) = registry.notice(&root, generation).unwrap();
        assert!(!failed);
        assert_eq!(
            subscribers,
            HashSet::from([(1, "a".into()), (2, "b".into())])
        );
        registry.stop(1, a["watchId"].as_str().unwrap());
        registry.stop(1, b["watchId"].as_str().unwrap());
        assert_eq!(registry.roots[&root].subscribers.len(), 1);
        registry.disconnect(2);
        assert!(registry.roots.is_empty());
        assert!(registry.notice(&root, generation).is_none());
        let next = registry.start(2, "b", root.clone(), tx).unwrap();
        assert_ne!(next["watchId"], c["watchId"]);
        assert_ne!(registry.roots[&root].generation, generation);
        assert!(registry.notice(&root, generation).is_none());
    }

    #[test]
    fn cancellation_before_setup_and_id_reuse_reject_old_reservations() {
        let mut registry = Registry::default();
        let root = PathBuf::from("root");
        let id = Uuid::new_v4().to_string();
        let old = registry.reserve(1, id.clone()).unwrap();
        registry.stop(2, &id);
        assert!(registry.ensure_pending(&old, &root).is_ok());
        registry.stop(1, &id);
        assert!(registry.ensure_pending(&old, &root).is_err());
        let new = registry.reserve(1, id).unwrap();
        registry.cancel_pending(&old);
        assert!(registry.ensure_pending(&new, &root).is_ok());
        registry.disconnect(1);
        assert!(registry.ensure_pending(&new, &root).is_err());
    }

    #[test]
    fn one_connection_cannot_exhaust_all_subscriptions() {
        let directory = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(directory.path()).unwrap();
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let mut registry = Registry::default();
        for _ in 0..MAX_PER_CONNECTION {
            registry.start(1, "a", root.clone(), tx.clone()).unwrap();
        }
        assert!(registry.start(1, "a", root.clone(), tx.clone()).is_err());
        assert!(registry.start(2, "a", root, tx).is_ok());
        registry.disconnect(1);
        assert_eq!(registry.roots.len(), 1);
        registry.disconnect(2);
        assert!(registry.roots.is_empty());
    }
}
