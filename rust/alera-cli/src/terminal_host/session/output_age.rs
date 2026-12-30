//! Which part of the output is so old that nobody waits for an answer to it.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use super::Session;

/// A program that asks the terminal something gives up about that fast. A
/// client that is only a little behind has to answer as usual, because a
/// program that just started may wait for it.
const STALE_AFTER: Duration = Duration::from_secs(2);
const SPACING: Duration = Duration::from_millis(250);

/// Remembers a few stream positions with their time instead of one per write.
#[derive(Default)]
pub(super) struct OutputAge {
    /// Everything before the position was written at that time or earlier.
    marks: VecDeque<(Instant, u64)>,
    last_write: Option<Instant>,
}

impl OutputAge {
    /// `start` is where the output written now begins.
    pub(super) fn record(&mut self, now: Instant, start: u64) {
        if let Some(before) = self.last_write.replace(now) {
            // Move the newest mark while it is close to the one before it.
            let close = self.marks.len() >= 2
                && self.marks[self.marks.len() - 1].0 - self.marks[self.marks.len() - 2].0
                    < SPACING;
            if close {
                self.marks.pop_back();
            }
            self.marks.push_back((before, start));
        }
        while self.marks.len() >= 2 && is_stale(self.marks[1].0, now) {
            self.marks.pop_front();
        }
    }

    /// The position before which everything is stale. `end` is the end of the
    /// stream.
    fn stale_end(&self, now: Instant, end: u64) -> u64 {
        if self.last_write.is_some_and(|at| is_stale(at, now)) {
            return end;
        }
        self.marks
            .iter()
            .rev()
            .find(|(at, _)| is_stale(*at, now))
            .map_or(0, |(_, position)| *position)
    }
}

fn is_stale(at: Instant, now: Instant) -> bool {
    now.saturating_duration_since(at) >= STALE_AFTER
}

impl Session {
    pub fn stale_output_end(&self) -> u64 {
        self.output_age
            .stale_end(Instant::now(), self.output_stream_bytes)
    }

    /// Whether this client was told that it gets stale output now.
    pub fn sends_stale_output(&self, client_id: u64) -> bool {
        self.stale_output_clients.contains(&client_id)
    }

    pub fn set_sends_stale_output(&mut self, client_id: u64, stale: bool) {
        if stale {
            self.stale_output_clients.insert(client_id);
        } else {
            self.stale_output_clients.remove(&client_id);
        }
    }

    /// Makes everything written so far stale.
    #[cfg(test)]
    pub fn age_output(&mut self) {
        let back = |at: Instant| at.checked_sub(STALE_AFTER).unwrap();
        for (at, _) in &mut self.output_age.marks {
            *at = back(*at);
        }
        self.output_age.last_write = self.output_age.last_write.map(back);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_is_older_than_the_limit_is_stale() {
        let start = Instant::now();
        let at = |millis| start + Duration::from_millis(millis);
        let mut age = OutputAge::default();
        assert_eq!(age.stale_end(at(0), 0), 0);
        age.record(at(0), 0);
        age.record(at(1000), 10);
        assert_eq!(age.stale_end(at(1900), 20), 0);
        assert_eq!(age.stale_end(at(2500), 20), 10);
        assert_eq!(age.stale_end(at(3000), 20), 20);
    }

    /// A short burst long ago is stale although it lies between two marks.
    #[test]
    fn a_burst_before_a_break_is_stale_as_a_whole() {
        let start = Instant::now();
        let at = |millis| start + Duration::from_millis(millis);
        let mut age = OutputAge::default();
        for (index, millis) in [0, 100, 200, 10_000].into_iter().enumerate() {
            age.record(at(millis), index as u64 * 10);
        }
        assert_eq!(age.stale_end(at(10_001), 40), 30);
    }

    #[test]
    fn a_long_flood_keeps_few_marks_and_stays_close_to_the_limit() {
        let start = Instant::now();
        let mut age = OutputAge::default();
        // One byte per millisecond, so a position is its time.
        for millis in 0..20_000 {
            age.record(start + Duration::from_millis(millis), millis);
            assert!(age.marks.len() <= 12);
        }
        let stale = age.stale_end(start + Duration::from_millis(20_000), 20_000);
        assert!((17_400..=18_001).contains(&stale), "{stale}");
    }
}
