//! Where a starting Host spends the time of restoring its terminals: how often
//! each kind of step ran, how long all of them took together and how long the
//! slowest one took. Only numbers, never what a step handled.

use std::fmt;
use std::time::Duration;

#[derive(Clone, Copy, Default)]
pub(super) struct StepTally {
    count: u32,
    total: Duration,
    slowest: Duration,
}

impl StepTally {
    pub(super) fn add(&mut self, took: Duration) {
        self.count += 1;
        self.total += took;
        self.slowest = self.slowest.max(took);
    }
}

/// `count/total/slowest`, the times in milliseconds.
impl fmt::Display for StepTally {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{}/{}/{}",
            self.count,
            self.total.as_millis(),
            self.slowest.as_millis()
        )
    }
}

#[derive(Default)]
pub(super) struct RestoreTimes {
    /// Listing the workspaces and the tabs of each.
    pub(super) query: StepTally,
    /// Terminals taken over at the first attempt.
    pub(super) reconnected: StepTally,
    /// Attempts that ended without a terminal: a take-over that did not reach
    /// a running shell, or a start that was refused.
    pub(super) failed: StepTally,
    /// The second attempt for shells that were not reached.
    pub(super) retried: StepTally,
    /// Shells started because their tab asks for it.
    pub(super) started: StepTally,
    /// Looking for a running shell where there is none.
    pub(super) absent: StepTally,
}

impl fmt::Display for RestoreTimes {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "query={} reconnected={} failed={} retried={} started={} absent={}",
            self.query, self.reconnected, self.failed, self.retried, self.started, self.absent
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_step_shows_its_count_total_and_slowest() {
        let mut times = RestoreTimes::default();
        times.query.add(Duration::from_millis(12));
        times.reconnected.add(Duration::from_millis(300));
        times.reconnected.add(Duration::from_millis(100));
        assert_eq!(
            times.to_string(),
            "query=1/12/12 reconnected=2/400/300 failed=0/0/0 retried=0/0/0 started=0/0/0 absent=0/0/0"
        );
    }
}
