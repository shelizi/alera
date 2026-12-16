//! Memory-only bounded LRU for inactive Explorer workspaces.
use crate::explorer_visibility::ExplorerVisibilityOptions;
use crate::file_search::WorkspaceFileIndex;
use crate::workspace_tree::WorkspaceTreeWarmSnapshot;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

const MAX_WORKSPACES: usize = 8;
const MAX_TREE_RECORDS: usize = 24_000;
const MAX_INDEX_RECORDS: usize = 60_000;
const MAX_ESTIMATED_BYTES: usize = 24 * 1024 * 1024;
const TTL: Duration = Duration::from_secs(300);

/// A replacement directory must not inherit the previous directory's rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceCacheIdentity {
    root: PathBuf,
    created: Option<SystemTime>,
    #[cfg(unix)]
    device: u64,
    #[cfg(unix)]
    inode: u64,
}

impl WorkspaceCacheIdentity {
    pub fn capture(root: &Path) -> Option<Self> {
        let metadata = std::fs::symlink_metadata(root).ok()?;
        if !metadata.is_dir()
            || metadata.file_type().is_symlink()
            || dunce::canonicalize(root).ok()?.as_path() != root
        {
            return None;
        }
        let created = metadata.created().ok();
        #[cfg(not(unix))]
        if created.is_none() {
            return None;
        }
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        Some(Self {
            root: root.to_path_buf(),
            created,
            #[cfg(unix)]
            device: metadata.dev(),
            #[cfg(unix)]
            inode: metadata.ino(),
        })
    }
}

pub struct WarmExplorerState {
    pub tree: WorkspaceTreeWarmSnapshot,
    pub index: Option<Arc<WorkspaceFileIndex>>,
}

struct Entry {
    identity: WorkspaceCacheIdentity,
    branch: String,
    state: WarmExplorerState,
    inserted: Instant,
    bytes: usize,
}

#[derive(Default)]
pub struct WorkspaceWarmCache {
    entries: VecDeque<Entry>,
}

impl WorkspaceWarmCache {
    fn expire(&mut self, now: Instant) {
        self.entries
            .retain(|entry| now.saturating_duration_since(entry.inserted) < TTL);
    }

    /// Identity is captured at activation and verified again at departure.
    pub fn remember(
        &mut self,
        identity: Option<&WorkspaceCacheIdentity>,
        branch: &str,
        mut state: WarmExplorerState,
        now: Instant,
    ) {
        self.expire(now);
        let root = state.tree.root();
        self.entries.retain(|entry| entry.identity.root != root);
        let Some(identity) = identity.filter(|id| {
            id.root == root && WorkspaceCacheIdentity::capture(root).as_ref() == Some(*id)
        }) else {
            return;
        };
        let fixed_bytes = state.tree.estimated_bytes()
            + identity.root.capacity()
            + branch.len()
            + std::mem::size_of::<Entry>();
        if state.tree.records() > MAX_TREE_RECORDS || fixed_bytes > MAX_ESTIMATED_BYTES {
            return;
        }
        if state.index.as_ref().is_some_and(|index| {
            index.root() != root
                || index.cache_records() > MAX_INDEX_RECORDS
                || fixed_bytes.saturating_add(index.estimated_cache_bytes()) > MAX_ESTIMATED_BYTES
        }) {
            state.index = None;
        }
        if let Some(index) = &state.index {
            index.clear_query_memos();
        }
        let bytes = fixed_bytes
            + state
                .index
                .as_ref()
                .map_or(0, |index| index.estimated_cache_bytes());
        self.entries.push_back(Entry {
            identity: identity.clone(),
            branch: branch.to_owned(),
            state,
            inserted: now,
            bytes,
        });
        while self.entries.len() > MAX_WORKSPACES
            || self
                .entries
                .iter()
                .map(|entry| entry.state.tree.records())
                .sum::<usize>()
                > MAX_TREE_RECORDS
            || self
                .entries
                .iter()
                .map(|entry| {
                    entry
                        .state
                        .index
                        .as_ref()
                        .map_or(0, |index| index.cache_records())
                })
                .sum::<usize>()
                > MAX_INDEX_RECORDS
            || self.entries.iter().map(|entry| entry.bytes).sum::<usize>() > MAX_ESTIMATED_BYTES
        {
            self.entries.pop_front();
        }
    }

    /// Move the snapshot into the active workspace. The next departure is MRU.
    pub fn take(
        &mut self,
        identity: Option<&WorkspaceCacheIdentity>,
        branch: &str,
        options: ExplorerVisibilityOptions,
        now: Instant,
    ) -> Option<WarmExplorerState> {
        self.expire(now);
        let identity = identity?;
        let index = self
            .entries
            .iter()
            .position(|entry| entry.identity.root == identity.root)?;
        let entry = self.entries.remove(index)?;
        (entry.identity == *identity
            && entry.branch == branch
            && entry.state.tree.options() == options)
            .then_some(entry.state)
    }

    pub fn forget(&mut self, root: &Path) {
        self.entries
            .retain(|entry| !entry.identity.root.starts_with(root));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace_tree::WorkspaceTree;
    use std::fs;

    fn state(root: &Path, options: ExplorerVisibilityOptions, index: bool) -> WarmExplorerState {
        WarmExplorerState {
            tree: WorkspaceTree::new_with_options(root, options)
                .unwrap()
                .into_warm_snapshot(),
            index: index
                .then(|| Arc::new(WorkspaceFileIndex::scan_with_options(root, options).unwrap())),
        }
    }

    #[test]
    fn warm_switch_retains_rows_without_enumeration_and_reconciles_deleted_files() {
        let dir = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        fs::write(root.join("old.txt"), "old").unwrap();
        let identity = WorkspaceCacheIdentity::capture(&root).unwrap();
        let options = ExplorerVisibilityOptions::default();
        let now = Instant::now();
        let mut cache = WorkspaceWarmCache::default();
        let old = state(&root, options, true);
        let index = old.index.as_ref().unwrap().clone();
        cache.remember(Some(&identity), "main", old, now);
        fs::remove_file(root.join("old.txt")).unwrap();
        fs::write(root.join("new.txt"), "new").unwrap();
        let warm = cache.take(Some(&identity), "main", options, now).unwrap();
        assert!(Arc::ptr_eq(&index, warm.index.as_ref().unwrap()));
        let mut tree = warm.tree.restore(None);
        assert_eq!(tree.rows()[0].relative_path, Path::new("old.txt"));
        let fresh = tree.prepare_refresh().load().unwrap();
        assert!(tree.apply_refresh(fresh));
        assert_eq!(tree.rows()[0].relative_path, Path::new("new.txt"));
        assert!(cache.entries.is_empty());
    }

    #[test]
    fn isolates_root_branch_visibility_and_expiration() {
        let dir = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        let identity = WorkspaceCacheIdentity::capture(&root).unwrap();
        let options = ExplorerVisibilityOptions::default();
        let now = Instant::now();
        let mut cache = WorkspaceWarmCache::default();
        for (branch, visibility, time) in [
            ("other", options, now),
            (
                "main",
                ExplorerVisibilityOptions {
                    show_hidden: !options.show_hidden,
                    ..options
                },
                now,
            ),
            ("main", options, now + TTL),
        ] {
            cache.remember(Some(&identity), "main", state(&root, options, false), now);
            assert!(cache
                .take(Some(&identity), branch, visibility, time)
                .is_none());
        }
        cache.remember(Some(&identity), "main", state(&root, options, false), now);
        let other = tempfile::tempdir().unwrap();
        let other_id =
            WorkspaceCacheIdentity::capture(&dunce::canonicalize(other.path()).unwrap()).unwrap();
        assert!(cache.take(Some(&other_id), "main", options, now).is_none());
        cache.forget(&root);
        assert!(cache.entries.is_empty());
    }

    #[test]
    fn cache_is_bounded_and_a_revisited_workspace_becomes_mru() {
        let dir = tempfile::tempdir().unwrap();
        let options = ExplorerVisibilityOptions::default();
        let now = Instant::now();
        let mut cache = WorkspaceWarmCache::default();
        let roots = (0..=MAX_WORKSPACES)
            .map(|i| {
                let root = dir.path().join(i.to_string());
                fs::create_dir(&root).unwrap();
                let root = dunce::canonicalize(root).unwrap();
                WorkspaceCacheIdentity::capture(&root).unwrap()
            })
            .collect::<Vec<_>>();
        for id in &roots[..MAX_WORKSPACES] {
            cache.remember(Some(id), "main", state(&id.root, options, false), now);
        }
        let old = cache.take(Some(&roots[0]), "main", options, now).unwrap();
        cache.remember(Some(&roots[0]), "main", old, now);
        let last = &roots[MAX_WORKSPACES];
        cache.remember(Some(last), "main", state(&last.root, options, false), now);
        assert_eq!(cache.entries.len(), MAX_WORKSPACES);
        assert!(cache.take(Some(&roots[1]), "main", options, now).is_none());
        assert!(cache.take(Some(&roots[0]), "main", options, now).is_some());
    }

    #[test]
    fn refuses_mismatched_activation_identity_and_wrong_root_index() {
        let dir = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        let options = ExplorerVisibilityOptions::default();
        let mut cache = WorkspaceWarmCache::default();
        let now = Instant::now();
        let identity = WorkspaceCacheIdentity::capture(&root).unwrap();
        let other = tempfile::tempdir().unwrap();
        let other_root = dunce::canonicalize(other.path()).unwrap();
        cache.remember(
            Some(&identity),
            "main",
            state(&other_root, options, false),
            now,
        );
        assert!(cache.entries.is_empty());
        let mut wrong = state(&root, options, false);
        wrong.index = Some(Arc::new(WorkspaceFileIndex::scan(&other_root).unwrap()));
        cache.remember(Some(&identity), "main", wrong, now);
        assert!(cache
            .take(Some(&identity), "main", options, now)
            .unwrap()
            .index
            .is_none());
    }
}
