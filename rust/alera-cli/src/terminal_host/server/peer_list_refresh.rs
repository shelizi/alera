//! One look at a time at each computer. Who asks while it runs waits for the
//! same answer instead of starting a wait of its own.
use std::collections::HashMap;
use std::future::Future;
use std::sync::{Mutex, OnceLock};

use tokio::sync::watch;

type Answer = watch::Receiver<Option<String>>;

fn running() -> &'static Mutex<HashMap<String, Answer>> {
    static ALL: OnceLock<Mutex<HashMap<String, Answer>>> = OnceLock::new();
    ALL.get_or_init(Mutex::default)
}

/// Takes the key off also when the look ends without an answer.
struct Running(String);

impl Drop for Running {
    fn drop(&mut self) {
        let mut all = running().lock().unwrap_or_else(|p| p.into_inner());
        all.remove(&self.0);
    }
}

/// The state that `look` finds, or that of the look already under way for
/// `key`, in which case `look` is dropped unused.
pub(super) fn shared_look(
    key: String,
    look: impl Future<Output = String> + Send + 'static,
) -> impl Future<Output = String> + Send + 'static {
    let mut answer = {
        let mut all = running().lock().unwrap_or_else(|p| p.into_inner());
        match all.get(&key) {
            Some(answer) => answer.clone(),
            None => {
                let (tell, answer) = watch::channel(None);
                all.insert(key.clone(), answer.clone());
                tokio::spawn(async move {
                    let running = Running(key);
                    let state = look.await;
                    drop(running);
                    let _ = tell.send(Some(state));
                });
                answer
            }
        }
    };
    async move {
        let found = answer.wait_for(Option::is_some).await;
        found
            .ok()
            .and_then(|state| state.clone())
            .unwrap_or_else(|| "offline".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    #[tokio::test]
    async fn callers_at_once_share_one_look() {
        let looks = Arc::new(AtomicUsize::new(0));
        let look = |state: &'static str| {
            let looks = looks.clone();
            async move {
                looks.fetch_add(1, Ordering::SeqCst);
                tokio::task::yield_now().await;
                state.to_owned()
            }
        };
        let first = shared_look("shared-look-test".into(), look("allowed"));
        let second = shared_look("shared-look-test".into(), look("offline"));
        assert_eq!(
            tokio::join!(first, second),
            ("allowed".into(), "allowed".into())
        );
        assert_eq!(looks.load(Ordering::SeqCst), 1);
        let later = shared_look("shared-look-test".into(), look("new"));
        assert_eq!(later.await, "new");
    }
}
