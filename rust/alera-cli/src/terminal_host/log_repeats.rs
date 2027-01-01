//! Keeps a cause that repeats within a short time from filling the log.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

const WINDOW: Duration = Duration::from_secs(10);

type Key = (&'static str, &'static str);

#[derive(Default)]
struct Repeats(HashMap<Key, (Instant, u64)>);

impl Repeats {
    fn admit(&mut self, key: Key, now: Instant, window: Duration) -> Option<u64> {
        match self.0.get_mut(&key) {
            Some((written, suppressed)) if now.duration_since(*written) < window => {
                *suppressed += 1;
                None
            }
            Some(entry) => {
                let suppressed = entry.1;
                *entry = (now, 0);
                Some(suppressed)
            }
            None => {
                self.0.insert(key, (now, 0));
                Some(0)
            }
        }
    }
}

/// `Some` when a line should be written, with how many like it were left out
/// since the last one. Both parts of the key are fixed words, never data.
pub(crate) fn admit(event: &'static str, cause: &'static str) -> Option<u64> {
    static REPEATS: LazyLock<Mutex<Repeats>> = LazyLock::new(Default::default);
    // A retry every half minute of a long outage is one story.
    let window = if event == "relay_retry" {
        WINDOW * 30
    } else {
        WINDOW
    };
    REPEATS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .admit((event, cause), Instant::now(), window)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeats_within_the_window_are_counted_and_not_written() {
        let mut repeats = Repeats::default();
        let start = Instant::now();
        let key = ("event", "cause");
        assert_eq!(repeats.admit(key, start, WINDOW), Some(0));
        assert_eq!(repeats.admit(key, start, WINDOW), None);
        assert_eq!(repeats.admit(key, start + WINDOW / 2, WINDOW), None);
        assert_eq!(repeats.admit(("event", "other"), start, WINDOW), Some(0));
        assert_eq!(repeats.admit(key, start + WINDOW, WINDOW), Some(2));
    }
}
