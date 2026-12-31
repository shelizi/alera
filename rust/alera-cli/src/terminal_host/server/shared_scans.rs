//! One scan for all who ask the same while it runs. Nothing is kept once it
//! ended, so nobody is shown an older result. The scan has a task of its own
//! and goes on when the one who began it stops waiting.

use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard};
use tokio::sync::watch;

type Running<K, V> = Arc<Mutex<Vec<(K, watch::Receiver<Option<V>>)>>>;

pub(super) struct SharedScans<K, V> {
    running: Running<K, V>,
}

impl<K, V> Default for SharedScans<K, V> {
    fn default() -> Self {
        Self {
            running: Arc::default(),
        }
    }
}

impl<K, V> Clone for SharedScans<K, V> {
    fn clone(&self) -> Self {
        Self {
            running: self.running.clone(),
        }
    }
}

fn locked<T>(list: &Mutex<T>) -> MutexGuard<'_, T> {
    list.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Takes the scan off the list, also when it panics.
struct Ended<K: PartialEq, V> {
    running: Running<K, V>,
    key: K,
}

impl<K: PartialEq, V> Drop for Ended<K, V> {
    fn drop(&mut self) {
        locked(&self.running).retain(|(key, _)| *key != self.key);
    }
}

impl<K, V> SharedScans<K, V>
where
    K: Clone + PartialEq + Send + 'static,
    V: Clone + Send + Sync + 'static,
{
    /// Joins the running scan of this key, or begins `scan` on a thread. The
    /// answer is `None` when the scan failed to end. Whether the caller may see
    /// the result has to be checked before this.
    pub(super) fn join(
        &self,
        key: K,
        scan: impl FnOnce() -> V + Send + 'static,
    ) -> impl Future<Output = Option<V>> + Send + 'static {
        let mut result = {
            let mut running = locked(&self.running);
            match running.iter().find(|(known, _)| *known == key) {
                Some((_, result)) => result.clone(),
                None => {
                    let (told, result) = watch::channel(None);
                    running.push((key.clone(), result.clone()));
                    let ended = Ended {
                        running: self.running.clone(),
                        key,
                    };
                    tokio::task::spawn_blocking(move || {
                        let value = scan();
                        // Off the list first: who asks from now on looks again.
                        drop(ended);
                        let _ = told.send(Some(value));
                    });
                    result
                }
            }
        };
        async move {
            let found = result.wait_for(Option::is_some).await;
            found.ok().and_then(|value| value.clone())
        }
    }
}

#[cfg(test)]
#[path = "shared_scans_tests.rs"]
mod tests;
