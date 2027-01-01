//! How long one task waited to begin its write transactions, so that a slow
//! request can tell waiting for another writer from its own work. A single
//! statement outside a transaction waits inside SQLite, where it cannot be
//! told apart, and is not counted.

use std::cell::Cell;
use std::future::Future;
use std::time::Duration;

tokio::task_local! {
    static WAITED: Cell<Duration>;
}

/// Runs `work` and says how much of it went into waiting for a connection and
/// the write lock. Of nested calls only the innermost counts a wait.
pub async fn with_write_wait<F: Future>(work: F) -> (F::Output, Duration) {
    WAITED
        .scope(Cell::new(Duration::ZERO), async {
            let output = work.await;
            (output, WAITED.with(Cell::get))
        })
        .await
}

pub(super) fn add_write_wait(waited: Duration) {
    // Outside `with_write_wait` nobody asks.
    let _ = WAITED.try_with(|total| total.set(total.get() + waited));
}

#[cfg(test)]
mod tests {
    use super::super::RuntimeStore;
    use super::*;

    #[tokio::test]
    async fn waiting_for_another_writer_is_counted_apart() {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        let held = store.begin_write().await.unwrap();
        let release = async {
            tokio::time::sleep(Duration::from_millis(200)).await;
            held.rollback().await.unwrap();
        };
        let wait = with_write_wait(async {
            store.begin_write().await.unwrap().rollback().await.unwrap();
        });
        let ((), ((), waited)) = tokio::join!(release, wait);
        assert!(waited >= Duration::from_millis(100), "{waited:?}");

        let ((), free) = with_write_wait(async {
            tokio::time::sleep(Duration::from_millis(50)).await;
        })
        .await;
        assert_eq!(free, Duration::ZERO);
    }
}
