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
}
