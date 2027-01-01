//! How often the terminal pump runs and how often that was for nothing. Only
//! counts.

use std::time::{Duration, Instant};

const WRITTEN_EVERY: Duration = Duration::from_secs(300);

#[derive(Default)]
pub(super) struct TerminalPumpTally {
    since: Option<Instant>,
    pumps: u64,
    /// Pumps that had something to process from the stream.
    with_updates: u64,
    /// Pumps that parsed terminal output.
    with_output: u64,
    /// Pumps that asked for a new frame.
    painted: u64,
}

impl TerminalPumpTally {
    /// Counts the pump that begins now. Every `WRITTEN_EVERY` it first hands
    /// out the counts of the pumps before it.
    pub(super) fn begin(&mut self, now: Instant) -> Option<[(&'static str, u64); 5]> {
        let since = *self.since.get_or_insert(now);
        let took = now.saturating_duration_since(since);
        let written = (took >= WRITTEN_EVERY).then(|| {
            let counts = [
                ("seconds", took.as_secs()),
                ("pumps", self.pumps),
                ("withUpdates", self.with_updates),
                ("withOutput", self.with_output),
                ("painted", self.painted),
            ];
            *self = Self {
                since: Some(now),
                ..Self::default()
            };
            counts
        });
        self.pumps += 1;
        written
    }

    pub(super) fn processed(&mut self, updates: usize, output_bytes: usize) {
        self.with_updates += u64::from(updates > 0);
        self.with_output += u64::from(output_bytes > 0);
    }

    pub(super) fn painted(&mut self) {
        self.painted += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_are_handed_out_once_per_interval() {
        let start = Instant::now();
        let mut tally = TerminalPumpTally::default();
        assert!(tally.begin(start).is_none());
        tally.processed(0, 0);
        assert!(tally.begin(start).is_none());
        tally.processed(2, 10);
        tally.painted();
        let counts = tally.begin(start + WRITTEN_EVERY).unwrap();
        assert_eq!(counts.map(|(_, count)| count), [300, 2, 1, 1, 1],);
        assert!(tally.begin(start + WRITTEN_EVERY).is_none());
    }
}
