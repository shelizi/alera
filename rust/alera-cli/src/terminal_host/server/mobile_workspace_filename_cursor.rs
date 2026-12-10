//! Connection-owned filename search sessions. The caller validates the
//! workspace and authentication before starting or advancing a cursor.
use std::collections::HashMap;
use std::path::Path;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc, Mutex, MutexGuard, OnceLock,
};
use std::time::{Duration, Instant};

use alera_core::workspace_files::{
    WorkspaceFileError, WorkspaceFileRoot, WorkspaceFilenameSearchCursor,
    WorkspaceFilenameSnapshotCache,
};
use serde_json::{json, Value};
use uuid::Uuid;

const MAX_SESSIONS: usize = 8;
const MAX_ACTIVE_PAGES: usize = 4;
const PAGE_SIZE: usize = 50;
const IDLE_TTL: Duration = Duration::from_secs(180);

#[derive(Debug)]
pub(super) enum FilenameCursorError {
    Workspace(WorkspaceFileError),
    State(&'static str),
}

type Result<T> = std::result::Result<T, FilenameCursorError>;

impl From<WorkspaceFileError> for FilenameCursorError {
    fn from(error: WorkspaceFileError) -> Self {
        Self::Workspace(error)
    }
}

struct Session {
    owner: u64,
    workspace_id: String,
    workspace_path: String,
    query: String,
    show_hidden: bool,
    fresh: bool,
    cursor: Option<WorkspaceFilenameSearchCursor>,
    next_page: u32,
    last: Option<Value>,
    done: bool,
    last_accessed: Instant,
}

#[derive(Default)]
pub(super) struct FilenameSessions {
    sessions: Mutex<HashMap<String, Session>>,
    active: AtomicUsize,
    cache: Arc<WorkspaceFilenameSnapshotCache>,
}

static SESSIONS: OnceLock<FilenameSessions> = OnceLock::new();

pub(super) fn registry() -> &'static FilenameSessions {
    SESSIONS.get_or_init(FilenameSessions::default)
}

struct ActivePage<'a>(&'a AtomicUsize);

impl Drop for ActivePage<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

impl FilenameSessions {
    pub(super) fn invalidate_path(&self, path: &Path) {
        self.cache.invalidate_path(path);
    }

    pub(super) fn invalidate_root(&self, root: &Path) {
        self.cache.invalidate_root(root);
    }

    fn lock(&self) -> Result<MutexGuard<'_, HashMap<String, Session>>> {
        self.sessions
            .lock()
            .map_err(|_| FilenameCursorError::State("Filename search registry unavailable"))
    }

    fn prune(sessions: &mut HashMap<String, Session>) {
        sessions.retain(|_, session| session.last_accessed.elapsed() < IDLE_TTL);
    }

    fn permit(&self) -> Result<ActivePage<'_>> {
        self.active
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |count| {
                (count < MAX_ACTIVE_PAGES).then_some(count + 1)
            })
            .map_err(|_| FilenameCursorError::State("Filename search pages busy; retry shortly"))?;
        Ok(ActivePage(&self.active))
    }

    /// A start returns page zero so cold searches avoid a separate round trip.
    /// A completed session may be replaced; active sessions must be cancelled.
    pub(super) fn start(
        &self,
        owner: u64,
        workspace_id: String,
        workspace_path: String,
        root: WorkspaceFileRoot,
        query: &str,
        show_hidden: bool,
    ) -> Result<Value> {
        self.start_with_policy(
            owner,
            workspace_id,
            workspace_path,
            root,
            query,
            show_hidden,
            false,
        )
    }

    pub(super) fn start_with_policy(
        &self,
        owner: u64,
        workspace_id: String,
        workspace_path: String,
        root: WorkspaceFileRoot,
        query: &str,
        show_hidden: bool,
        fresh: bool,
    ) -> Result<Value> {
        let canonical = root.canonical_path().to_owned();
        let cursor = WorkspaceFilenameSearchCursor::new(root, query, show_hidden)?;
        let cursor = if fresh {
            cursor.with_fresh_snapshot_cache(Arc::clone(&self.cache))
        } else {
            cursor.with_snapshot_cache(Arc::clone(&self.cache))
        };
        let id = Uuid::new_v4().to_string();
        {
            let mut sessions = self.lock()?;
            Self::prune(&mut sessions);
            sessions.retain(|_, session| session.owner != owner || !session.done);
            if sessions.len() >= MAX_SESSIONS
                || sessions.values().any(|session| session.owner == owner)
            {
                return Err(FilenameCursorError::State(
                    "Close an existing filename search before starting another",
                ));
            }
            if fresh {
                self.cache.invalidate_root(&canonical);
            }
            sessions.insert(
                id.clone(),
                Session {
                    owner,
                    workspace_id: workspace_id.clone(),
                    workspace_path: workspace_path.clone(),
                    query: query.to_owned(),
                    show_hidden,
                    fresh,
                    cursor: Some(cursor),
                    next_page: 0,
                    last: None,
                    done: false,
                    last_accessed: Instant::now(),
                },
            );
        }
        match self.next(owner, &workspace_id, &workspace_path, &id, 0) {
            Ok(response) => Ok(response),
            Err(error) => {
                let _ = self.cancel(owner, &id);
                Err(error)
            }
        }
    }

    /// Exactly one page may be in flight per session. Only the most recent
    /// completed page is replayable, and only to its authenticated owner.
    pub(super) fn next(
        &self,
        owner: u64,
        workspace_id: &str,
        workspace_path: &str,
        id: &str,
        page: u32,
    ) -> Result<Value> {
        let (mut cursor, _permit) = {
            let mut sessions = self.lock()?;
            Self::prune(&mut sessions);
            let session = sessions
                .get_mut(id)
                .filter(|s| {
                    s.owner == owner
                        && s.workspace_id == workspace_id
                        && s.workspace_path == workspace_path
                })
                .ok_or(FilenameCursorError::State(
                    "Filename search unavailable or expired",
                ))?;
            session.last_accessed = Instant::now();
            if page.checked_add(1) == Some(session.next_page) {
                return session.last.clone().ok_or(FilenameCursorError::State(
                    "Filename search page unavailable",
                ));
            }
            if page != session.next_page || page == u32::MAX {
                return Err(FilenameCursorError::State(
                    "Unexpected filename search page",
                ));
            }
            let permit = self.permit()?;
            let cursor = session.cursor.take().ok_or(FilenameCursorError::State(
                "Filename search page busy or complete",
            ))?;
            (cursor, permit)
        };

        // The registry lock is deliberately released before filesystem work.
        let result = cursor.next_page(PAGE_SIZE);
        let mut sessions = self.lock()?;
        let session = sessions
            .get_mut(id)
            .filter(|s| s.owner == owner)
            .ok_or(FilenameCursorError::State("Filename search cancelled"))?;
        let result = match result {
            Ok(result) => result,
            Err(error) => {
                sessions.remove(id);
                return Err(error.into());
            }
        };
        let response = json!({
            "sessionId": id,
            "workspaceId": workspace_id,
            "query": session.query,
            "showHidden": session.show_hidden,
            "fresh": session.fresh,
            "page": page,
            "hasMore": result.has_more,
            "scannedDirectories": result.scanned_directories,
            "scannedEntries": result.scanned_entries,
            "cachedDirectories": result.cached_directories,
            "filesystemDirectories": result.scanned_directories - result.cached_directories,
            "items": result.entries.into_iter().map(|entry| json!({
                "name": entry.name,
                "relativePath": entry.relative_path,
                "isDirectory": entry.is_directory,
                "sizeBytes": entry.size_bytes,
                "modifiedAtMs": entry.modified_at_ms,
            })).collect::<Vec<_>>(),
        });
        session.next_page = page + 1;
        session.done = !result.has_more;
        session.last_accessed = Instant::now();
        session.last = Some(response.clone());
        if result.has_more {
            session.cursor = Some(cursor);
        }
        Ok(response)
    }

    pub(super) fn cancel(&self, owner: u64, id: &str) -> Result<Value> {
        let mut sessions = self.lock()?;
        if sessions
            .get(id)
            .is_some_and(|session| session.owner != owner)
        {
            return Err(FilenameCursorError::State("Filename search unavailable"));
        }
        sessions.remove(id);
        Ok(json!({"sessionId": id, "cancelled": true}))
    }

    pub(super) fn disconnect(&self, owner: u64) {
        if let Ok(mut sessions) = self.lock() {
            sessions.retain(|_, session| session.owner != owner);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alera_core::workspace_files::open_workspace_file_root;
    use std::fs;

    fn fixture() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for i in 0..55 {
            fs::write(dir.path().join(format!("needle-{i:03}.txt")), b"abc").unwrap();
        }
        dir
    }

    fn start(sessions: &FilenameSessions, owner: u64, dir: &tempfile::TempDir) -> Value {
        let path = dir.path().to_str().unwrap().to_owned();
        sessions
            .start(
                owner,
                "workspace".into(),
                path.clone(),
                open_workspace_file_root(&path).unwrap(),
                "needle",
                false,
            )
            .unwrap()
    }

    #[test]
    fn filename_sessions_share_cache_and_receive_guarded_write_invalidation() {
        let dir = tempfile::tempdir().unwrap();
        let root = open_workspace_file_root(dir.path().to_str().unwrap()).unwrap();
        let canonical = root.canonical_path().to_owned();
        fs::write(dir.path().join("alpha.txt"), b"a").unwrap();
        fs::write(dir.path().join("beta.txt"), b"b").unwrap();
        let sessions = registry();
        let owner = 987654321;
        let search = |query: &str| {
            let path = dir.path().to_str().unwrap().to_owned();
            sessions
                .start(
                    owner,
                    "filename-cache-fixture".into(),
                    path.clone(),
                    open_workspace_file_root(&path).unwrap(),
                    query,
                    false,
                )
                .unwrap()
        };
        let cold = search("alpha");
        assert_eq!(cold["filesystemDirectories"], 1);
        let warm = search("beta");
        assert_eq!(warm["cachedDirectories"], 1);
        assert_eq!(warm["filesystemDirectories"], 0);
        let path = dir.path().to_str().unwrap().to_owned();
        let fresh = sessions
            .start_with_policy(
                owner,
                "filename-cache-fixture".into(),
                path.clone(),
                open_workspace_file_root(&path).unwrap(),
                "beta",
                false,
                true,
            )
            .unwrap();
        assert_eq!(fresh["fresh"], true);
        assert_eq!(fresh["cachedDirectories"], 0);
        assert_eq!(fresh["filesystemDirectories"], 1);
        assert_eq!(search("alpha")["cachedDirectories"], 1);
        fs::write(dir.path().join("beta-new.txt"), b"new").unwrap();
        super::super::mobile_workspace_content_index::note_written_path(&canonical, "beta-new.txt");
        let changed = search("beta");
        assert_eq!(changed["filesystemDirectories"], 1);
        assert_eq!(changed["items"].as_array().unwrap().len(), 2);
        sessions.disconnect(owner);
        sessions.invalidate_root(&canonical);
    }

    #[test]
    fn filename_sessions_first_page_and_retry_are_exact() {
        let sessions = FilenameSessions::default();
        let dir = fixture();
        let path = dir.path().to_str().unwrap();
        let first = start(&sessions, 1, &dir);
        let id = first["sessionId"].as_str().unwrap();
        assert_eq!(first["page"], 0);
        assert_eq!(first["query"], "needle");
        assert_eq!(first["showHidden"], false);
        assert_eq!(first["items"].as_array().unwrap().len(), 50);
        assert_eq!(first["hasMore"], true);
        let replay = sessions.next(1, "workspace", path, id, 0).unwrap();
        assert_eq!(first, replay);
        assert_eq!(first["items"], replay["items"]);
        assert_eq!(first["scannedDirectories"], replay["scannedDirectories"]);
        let second = sessions.next(1, "workspace", path, id, 1).unwrap();
        assert_eq!(second["items"].as_array().unwrap().len(), 5);
        assert_eq!(second["hasMore"], false);
        assert_eq!(second["scannedDirectories"], 1);
        assert_eq!(sessions.next(1, "workspace", path, id, 1).unwrap(), second);
        assert!(sessions.next(1, "workspace", path, id, 0).is_err());
        assert!(sessions.next(1, "workspace", path, id, 2).is_err());
        assert_ne!(start(&sessions, 1, &dir)["sessionId"], first["sessionId"]);
    }

    #[test]
    fn filename_sessions_isolate_owner_workspace_and_path() {
        let sessions = FilenameSessions::default();
        let dir = fixture();
        let path = dir.path().to_str().unwrap();
        let first = start(&sessions, 1, &dir);
        let id = first["sessionId"].as_str().unwrap();
        assert!(sessions.next(2, "workspace", path, id, 0).is_err());
        assert!(sessions.next(1, "other", path, id, 0).is_err());
        assert!(sessions.next(1, "workspace", "other", id, 0).is_err());
        assert!(sessions.next(1, "workspace", path, id, 3).is_err());
        assert!(sessions.cancel(2, id).is_err());
        let second = start(&sessions, 2, &dir);
        let second_id = second["sessionId"].as_str().unwrap();
        sessions.disconnect(1);
        assert!(sessions.next(1, "workspace", path, id, 1).is_err());
        assert!(sessions.next(2, "workspace", path, second_id, 1).is_ok());
        assert!(sessions.cancel(1, id).is_ok());
    }

    #[test]
    fn filename_sessions_bound_and_expire_state() {
        let sessions = FilenameSessions::default();
        let dir = fixture();
        let path = dir.path().to_str().unwrap();
        let first = start(&sessions, 1, &dir);
        let id = first["sessionId"].as_str().unwrap();
        let attempt = |owner| {
            sessions.start(
                owner,
                "workspace".into(),
                path.into(),
                open_workspace_file_root(path).unwrap(),
                "needle",
                false,
            )
        };
        assert!(attempt(1).is_err());
        for owner in 2..=MAX_SESSIONS as u64 {
            assert!(attempt(owner).is_ok());
        }
        assert!(attempt(99).is_err());
        sessions.lock().unwrap().get_mut(id).unwrap().last_accessed = Instant::now() - IDLE_TTL;
        assert!(attempt(99).is_ok());
        assert!(sessions.next(1, "workspace", path, id, 1).is_err());
        assert_eq!(sessions.lock().unwrap().len(), MAX_SESSIONS);
        let permits: Vec<_> = (0..MAX_ACTIVE_PAGES)
            .map(|_| sessions.permit().unwrap())
            .collect();
        assert!(sessions.permit().is_err());
        drop(permits);
        assert!(sessions.permit().is_ok());
    }

    #[test]
    fn filename_sessions_cancel_releases_slot_and_failed_scan_is_not_replayable() {
        let sessions = FilenameSessions::default();
        let dir = fixture();
        let path = dir.path().to_str().unwrap();
        let first = start(&sessions, 1, &dir);
        let id = first["sessionId"].as_str().unwrap();
        assert_eq!(sessions.cancel(1, id).unwrap()["cancelled"], true);
        assert!(sessions.next(1, "workspace", path, id, 0).is_err());
        let other = tempfile::tempdir().unwrap();
        let other_path = other.path().to_str().unwrap();
        fs::create_dir(other.path().join("gone")).unwrap();
        fs::write(other.path().join("needle.txt"), b"abc").unwrap();
        let response = sessions
            .start(
                1,
                "workspace".into(),
                other_path.into(),
                open_workspace_file_root(other_path).unwrap(),
                "needle",
                false,
            )
            .unwrap();
        let second_id = response["sessionId"].as_str().unwrap();
        assert_eq!(response["hasMore"], true);
        fs::remove_dir(other.path().join("gone")).unwrap();
        assert!(matches!(
            sessions.next(1, "workspace", other_path, second_id, 1),
            Err(FilenameCursorError::Workspace(_))
        ));
        assert!(sessions
            .next(1, "workspace", other_path, second_id, 0)
            .is_err());
    }
}
