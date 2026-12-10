//! Coalesce opt-in initial reads only before a fresh scan starts.
//! No finished or already-running scan can serve a newly arriving caller.
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use serde_json::Value;
use tokio::sync::oneshot;
use crate::terminal_host::host_error::{HostError, HostResult};

const MAX_GROUPS: usize = 8;
const MAX_WAITERS: usize = 16;
const ADMISSION_WINDOW: Duration = Duration::from_millis(8);

pub(super) type Snapshot = (Value, String);

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Key {
    workspace: String,
    project: String,
    instance: String,
    path: String,
    roots: Vec<String>,
}

impl Key {
    pub(super) fn new(workspace: String, project: String, instance: String, path: String, mut roots: Vec<String>) -> Self {
        roots.sort_unstable();
        roots.dedup();
        Self { workspace, project, instance, path, roots }
    }
}

type Waiter = oneshot::Sender<HostResult<Arc<Snapshot>>>;

struct Group {
    key: Key,
    token: Arc<()>,
    waiters: Vec<Waiter>,
}

#[derive(Default)]
struct Batcher {
    groups: Mutex<Vec<Group>>,
}

enum Registration {
    Leader(Arc<()>),
    Joined,
    Direct,
}

impl Batcher {
    fn register(&self, key: Key, waiter: Waiter) -> Registration {
        let Ok(mut groups) = self.groups.lock() else { return Registration::Direct };
        if let Some(group) = groups.iter_mut().find(|group| group.key == key) {
            group.waiters.retain(|waiter| !waiter.is_closed());
            if group.waiters.len() >= MAX_WAITERS {
                return Registration::Direct;
            }
            group.waiters.push(waiter);
            return Registration::Joined;
        }
        if groups.len() >= MAX_GROUPS {
            return Registration::Direct;
        }
        let token = Arc::new(());
        groups.push(Group { key, token: Arc::clone(&token), waiters: vec![waiter] });
        Registration::Leader(token)
    }

    fn take(&self, token: &Arc<()>) -> Vec<Waiter> {
        let Ok(mut groups) = self.groups.lock() else { return Vec::new() };
        let Some(position) = groups.iter().position(|group| Arc::ptr_eq(&group.token, token)) else {
            return Vec::new();
        };
        groups.swap_remove(position).waiters
    }

    async fn read<F, Fut>(self: &Arc<Self>, key: Key, task: F) -> HostResult<Snapshot>
    where
        F: FnOnce() -> Fut + Send + 'static,
        Fut: std::future::Future<Output = HostResult<Snapshot>> + Send + 'static,
    {
        let (tx, rx) = oneshot::channel();
        match self.register(key, tx) {
            Registration::Direct => return task().await,
            Registration::Joined => (),
            Registration::Leader(token) => {
                let batcher = Arc::clone(self);
                tokio::spawn(async move {
                    tokio::time::sleep(ADMISSION_WINDOW).await;
                    // Seal the group before starting any filesystem observation.
                    let waiters = batcher.take(&token);
                    if waiters.iter().all(Waiter::is_closed) {
                        return;
                    }
                    let result = task().await.map(Arc::new);
                    for waiter in waiters {
                        let _ = waiter.send(result.clone());
                    }
                });
            }
        }
        let result = rx.await.map_err(|_| HostError::state("Git status batch ended before completing"))??;
        Ok(Arc::unwrap_or_clone(result))
    }
}

static BATCHER: OnceLock<Arc<Batcher>> = OnceLock::new();

pub(super) async fn read<F, Fut>(key: Key, task: F) -> HostResult<Snapshot>
where
    F: FnOnce() -> Fut + Send + 'static,
    Fut: std::future::Future<Output = HostResult<Snapshot>> + Send + 'static,
{
    BATCHER.get_or_init(|| Arc::new(Batcher::default())).read(key, task).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use serde_json::json;

    fn key(workspace: &str) -> Key {
        Key::new(workspace.into(), "project".into(), "instance".into(), "path".into(), vec!["path".into()])
    }

    #[tokio::test]
    async fn mobile_git_status_batch_simultaneous_requests_share_one_fresh_scan() {
        let batcher = Arc::new(Batcher::default());
        let calls = Arc::new(AtomicUsize::new(0));
        let requests = (0..12).map(|_| {
            let calls = Arc::clone(&calls);
            batcher.read(key("one"), move || async move {
                let number = calls.fetch_add(1, Ordering::SeqCst) + 1;
                Ok((json!({"scan": number}), "scope".into()))
            })
        });
        let results = futures_util::future::join_all(requests).await;
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert!(results.into_iter().all(|result| result.unwrap().0["scan"] == 1));
        let calls2 = Arc::clone(&calls);
        let later = batcher.read(key("one"), move || async move {
            let number = calls2.fetch_add(1, Ordering::SeqCst) + 1;
            Ok((json!({"scan": number}), "scope".into()))
        }).await.unwrap();
        assert_eq!(later.0["scan"], 2);
    }

    #[tokio::test]
    async fn mobile_git_status_batch_never_joins_started_scan_or_different_scope() {
        let batcher = Arc::new(Batcher::default());
        let (started_tx, started_rx) = oneshot::channel();
        let (release_tx, release_rx) = oneshot::channel();
        let first_batcher = Arc::clone(&batcher);
        let first = tokio::spawn(async move {
            first_batcher.read(key("one"), move || async move {
                let _ = started_tx.send(());
                let _ = release_rx.await;
                Ok((json!(1), "old".into()))
            }).await
        });
        started_rx.await.unwrap();
        let (same, other) = tokio::join!(
            batcher.read(key("one"), || async { Ok((json!(2), "new".into())) }),
            batcher.read(key("two"), || async { Ok((json!(3), "other".into())) })
        );
        assert_eq!(same.unwrap().0, json!(2));
        assert_eq!(other.unwrap().0, json!(3));
        release_tx.send(()).unwrap();
        assert_eq!(first.await.unwrap().unwrap().0, json!(1));
    }

    #[tokio::test]
    async fn mobile_git_status_batch_propagates_failure_without_reusing_it() {
        let batcher = Arc::new(Batcher::default());
        let calls = Arc::new(AtomicUsize::new(0));
        let requests = (0..4).map(|_| {
            let calls = Arc::clone(&calls);
            batcher.read(key("one"), move || async move {
                calls.fetch_add(1, Ordering::SeqCst);
                Err(HostError::state("scan failed"))
            })
        });
        let results = futures_util::future::join_all(requests).await;
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert!(results.into_iter().all(|result| result.unwrap_err().wire_message() == "scan failed"));
        assert!(batcher.read(key("one"), || async { Ok((json!(true), "scope".into())) }).await.is_ok());
    }

    #[test]
    fn mobile_git_status_batch_bounds_pending_groups_and_reclaims_cancelled_waiters() {
        let batcher = Batcher::default();
        let (tx, first_rx) = oneshot::channel();
        let Registration::Leader(token) = batcher.register(key("one"), tx) else {
            panic!("first request must create a group");
        };
        let mut receivers = vec![first_rx];
        for _ in 1..MAX_WAITERS {
            let (tx, rx) = oneshot::channel();
            assert!(matches!(batcher.register(key("one"), tx), Registration::Joined));
            receivers.push(rx);
        }
        let (tx, _rx) = oneshot::channel();
        assert!(matches!(batcher.register(key("one"), tx), Registration::Direct));
        drop(receivers.pop());
        let (tx, rx) = oneshot::channel();
        assert!(matches!(batcher.register(key("one"), tx), Registration::Joined));
        receivers.push(rx);
        let mut other_receivers = Vec::new();
        for i in 1..MAX_GROUPS {
            let (tx, rx) = oneshot::channel();
            assert!(matches!(batcher.register(key(&i.to_string()), tx), Registration::Leader(_)));
            other_receivers.push(rx);
        }
        let (tx, _rx) = oneshot::channel();
        assert!(matches!(batcher.register(key("overflow"), tx), Registration::Direct));
        assert_eq!(batcher.groups.lock().unwrap().len(), MAX_GROUPS);
        assert_eq!(batcher.take(&token).len(), MAX_WAITERS);
        let (tx, _rx) = oneshot::channel();
        assert!(matches!(batcher.register(key("overflow"), tx), Registration::Leader(_)));
    }

    #[tokio::test]
    async fn mobile_git_status_batch_cancelled_group_skips_scan_and_later_read_works() {
        let batcher = Arc::new(Batcher::default());
        let calls = Arc::new(AtomicUsize::new(0));
        let calls2 = Arc::clone(&calls);
        let mut pending = Box::pin(batcher.read(key("cancelled"), move || async move {
            calls2.fetch_add(1, Ordering::SeqCst);
            Ok((json!(true), "cancelled".into()))
        }));
        std::future::poll_fn(|cx| {
            assert!(std::future::Future::poll(pending.as_mut(), cx).is_pending());
            std::task::Poll::Ready(())
        }).await;
        drop(pending);
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                if batcher.groups.lock().unwrap().is_empty() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        }).await.unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert!(batcher.read(key("cancelled"), || async {
            Ok((json!(true), "fresh".into()))
        }).await.is_ok());
    }

    #[tokio::test]
    async fn mobile_git_status_batch_real_repository_burst() {
        use std::path::PathBuf;
        use std::time::Instant;
        const TRACKED: usize = 2048;
        const UNTRACKED: usize = 1024;
        const BURST: usize = 12;
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().to_path_buf();
        {
            let repo = git2::Repository::init(&root).unwrap();
            let mut index = repo.index().unwrap();
            for i in 0..TRACKED {
                let relative = PathBuf::from(format!("src/{:02}/{:04}.txt", i / 64, i));
                let path = root.join(&relative);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(path, "original\n").unwrap();
                index.add_path(&relative).unwrap();
            }
            index.write().unwrap();
            let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
            let signature = git2::Signature::now("Test", "test@example.invalid").unwrap();
            repo.commit(Some("HEAD"), &signature, &signature, "initial", &tree, &[]).unwrap();
            for i in 0..32 {
                std::fs::write(root.join(format!("src/{:02}/{:04}.txt", i / 64, i)), "worktree change\n").unwrap();
            }
            for i in 0..16 {
                index.add_path(&PathBuf::from(format!("src/{:02}/{:04}.txt", i / 64, i))).unwrap();
            }
            index.write().unwrap();
            for i in 0..UNTRACKED {
                let path = root.join(format!("zz-untracked/{:02}/{:04}.txt", i / 64, i));
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(path, "untracked\n").unwrap();
            }
        }
        let expected = super::super::workspace_git_status(&root).unwrap();
        assert_eq!(expected["truncated"], true);
        assert_eq!(expected["items"].as_array().unwrap().len(), 200);
        assert!(expected["items"].as_array().unwrap().iter().any(|row| row["staged"] == true));
        assert!(expected["items"].as_array().unwrap().iter().any(|row| row["untracked"] == true));
        let batcher = Arc::new(Batcher::default());
        let calls = Arc::new(AtomicUsize::new(0));
        let root_key = Key::new("real".into(), "project".into(), "instance".into(),
            root.to_string_lossy().into_owned(), vec![root.to_string_lossy().into_owned()]);
        let mut direct_samples = Vec::new();
        let mut batched_samples = Vec::new();
        for round in 0..3 {
            for coalesce in [round % 2 != 0, round % 2 == 0] {
                calls.store(0, Ordering::SeqCst);
                let start = Instant::now();
                let requests = (0..BURST).map(|_| {
                    let root = root.clone();
                    let calls = Arc::clone(&calls);
                    let batcher = Arc::clone(&batcher);
                    let key = root_key.clone();
                    async move {
                        let task = move || async move {
                            tokio::task::spawn_blocking(move || {
                                calls.fetch_add(1, Ordering::SeqCst);
                                super::super::workspace_git_status(&root).map(|value| (value, "scope".into()))
                            }).await.unwrap()
                        };
                        if coalesce {
                            batcher.read(key, task).await
                        } else {
                            task().await
                        }
                    }
                });
                let results = futures_util::future::join_all(requests).await;
                let elapsed = start.elapsed();
                assert!(results.into_iter().all(|result| result.unwrap().0 == expected));
                let scans = calls.load(Ordering::SeqCst);
                assert_eq!(scans, if coalesce { 1 } else { BURST });
                eprintln!("Git status real burst: round {}, coalesce {}, {} scans, elapsed {:?}",
                    round + 1, coalesce, scans, elapsed);
                if coalesce {
                    batched_samples.push(elapsed);
                } else {
                    direct_samples.push(elapsed);
                }
            }
        }
        direct_samples.sort_unstable();
        batched_samples.sort_unstable();
        eprintln!("Git status burst median ({} tracked, {} untracked, {} callers): direct {:?}, batched {:?}",
            TRACKED, UNTRACKED, BURST, direct_samples[1], batched_samples[1]);
        std::fs::write(root.join("000-new.txt"), "new external change\n").unwrap();
        let changed = batcher.read(root_key, move || async move {
            tokio::task::spawn_blocking(move || {
                super::super::workspace_git_status(&root).map(|value| (value, "scope".into()))
            }).await.unwrap()
        }).await.unwrap();
        assert!(changed.0["items"].as_array().unwrap().iter()
            .any(|row| row["relativePath"] == "000-new.txt" && row["untracked"] == true));
    }
}
