//! When a diagram that could not be drawn for a passing reason is tried again.

use std::time::{Duration, Instant};

pub const RETRY_AFTER: Duration = Duration::from_secs(30);
/// Tries in a row before the long pause.
const TRIES: u32 = 3;
const REST: Duration = Duration::from_secs(10 * 60);

#[derive(Clone, Copy, Debug)]
pub struct Retries {
    count: u32,
    at: Instant,
}

impl Retries {
    /// What is known after one more try failed at `now`.
    pub fn after(before: Option<Self>, now: Instant) -> Self {
        Self {
            count: before.map_or(0, |before| before.count) + 1,
            at: now,
        }
    }

    pub fn due(self, now: Instant) -> bool {
        now.saturating_duration_since(self.at) >= self.pause()
    }

    /// Whether the next try comes soon enough to wait for it.
    pub fn soon(self) -> bool {
        self.pause() == RETRY_AFTER
    }

    fn pause(self) -> Duration {
        if self.count.is_multiple_of(TRIES) {
            REST
        } else {
            RETRY_AFTER
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_quick_tries_are_followed_by_a_long_pause() {
        let start = Instant::now();
        let once = Retries::after(None, start);
        assert!(once.soon() && !once.due(start) && once.due(start + RETRY_AFTER));
        let twice = Retries::after(Some(once), start);
        let thrice = Retries::after(Some(twice), start);
        assert!(twice.soon() && !thrice.soon());
        assert!(!thrice.due(start + RETRY_AFTER) && thrice.due(start + REST));
        assert!(Retries::after(Some(thrice), start).soon());
    }
}
