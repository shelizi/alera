//! Current scheduler outcomes, shared only within the private server process.
use serde::{Deserialize, Serialize};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum State {
    Starting,
    Running,
    Waiting,
    Retrying,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Snapshot {
    state: State,
    last_attempt_at: Option<i64>,
    last_success_at: Option<i64>,
    last_failure_at: Option<i64>,
    next_attempt_at: Option<i64>,
    pub(super) successful_checks: u64,
    pub(super) failed_checks: u64,
    pub(super) consecutive_failures: u64,
    pub(super) failure_alert: bool,
}

impl Default for Snapshot {
    fn default() -> Self {
        Self {
            state: State::Starting,
            last_attempt_at: None,
            last_success_at: None,
            last_failure_at: None,
            next_attempt_at: None,
            successful_checks: 0,
            failed_checks: 0,
            consecutive_failures: 0,
            failure_alert: false,
        }
    }
}

#[derive(Clone, Default)]
pub(super) struct Tracker(Arc<Mutex<Snapshot>>);

impl Tracker {
    pub(super) fn snapshot(&self) -> Snapshot {
        *self.0.lock().unwrap_or_else(|error| error.into_inner())
    }
    pub(super) fn begin(&self, now: i64) {
        let mut state = self.0.lock().unwrap_or_else(|error| error.into_inner());
        state.state = State::Running;
        state.last_attempt_at = Some(now);
        state.next_attempt_at = None;
    }
    pub(super) fn finish(&self, now: i64, succeeded: bool, wait: Duration) {
        let mut state = self.0.lock().unwrap_or_else(|error| error.into_inner());
        state.next_attempt_at = i64::try_from(wait.as_secs())
            .ok()
            .and_then(|seconds| now.checked_add(seconds));
        if succeeded {
            state.state = State::Waiting;
            state.last_success_at = Some(now);
            state.successful_checks = state.successful_checks.saturating_add(1);
            state.consecutive_failures = 0;
            state.failure_alert = false;
        } else {
            state.state = State::Retrying;
            state.last_failure_at = Some(now);
            state.failed_checks = state.failed_checks.saturating_add(1);
            state.consecutive_failures = state.consecutive_failures.saturating_add(1);
            state.failure_alert = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn failures_remain_active_until_success_not_merely_retry_start() {
        let tracker = Tracker::default();
        assert_eq!(tracker.snapshot().state, State::Starting);
        tracker.begin(100);
        tracker.finish(101, false, Duration::from_secs(300));
        let failed = tracker.snapshot();
        assert_eq!(failed.state, State::Retrying);
        assert_eq!(failed.next_attempt_at, Some(401));
        assert!(failed.failure_alert);
        tracker.begin(401);
        assert!(tracker.snapshot().failure_alert);
        tracker.finish(403, false, Duration::from_secs(600));
        assert_eq!(tracker.snapshot().consecutive_failures, 2);
        tracker.begin(1003);
        tracker.finish(1005, true, Duration::from_secs(3600));
        let recovered = tracker.snapshot();
        assert_eq!(recovered.state, State::Waiting);
        assert_eq!(recovered.successful_checks, 1);
        assert_eq!(recovered.failed_checks, 2);
        assert_eq!(recovered.last_failure_at, Some(403));
        assert_eq!(recovered.last_success_at, Some(1005));
        assert_eq!(recovered.consecutive_failures, 0);
        assert!(!recovered.failure_alert);
    }
}
