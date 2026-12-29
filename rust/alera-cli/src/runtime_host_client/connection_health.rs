use std::fmt;
use std::time::{Duration, Instant};

/// Connection timings aligned with Classic `SocketTerminalHostClient`.
pub(crate) const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
pub(crate) const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
pub(crate) const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(15);
pub(crate) const HEARTBEAT_TIMEOUT: Duration = Duration::from_secs(5);
pub(crate) const HEARTBEAT_FAILURE_LIMIT: u32 = 3;
pub(crate) const CONNECT_RETRY_COOLDOWN: Duration = Duration::from_secs(2);

/// Structured connect failure reason without exposing paths, addresses or tokens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum HostConnectFailure {
    /// No compatible Host answered because the control file is missing or its
    /// listener refused the connection.
    NotRunning,
    /// A live Host appears to exist, but TCP connect, `hello`, or socket
    /// admission timed out or dropped while busy.
    Busy {
        stage: &'static str,
        elapsed_ms: u64,
    },
    /// The control file is valid, or the live Host lacks a required capability.
    Incompatible { reason: String },
    /// Unexpected failure that must not trigger auto-start.
    Failed {
        stage: &'static str,
        elapsed_ms: u64,
        reason: String,
    },
}

impl HostConnectFailure {
    pub(crate) fn error_kind(&self) -> &'static str {
        match self {
            Self::NotRunning => "not_running",
            Self::Busy { .. } => "timeout",
            Self::Incompatible { .. } => "incompatible",
            Self::Failed { .. } => "io_error",
        }
    }

    pub(crate) fn elapsed_ms(&self) -> u64 {
        match self {
            Self::Busy { elapsed_ms, .. } | Self::Failed { elapsed_ms, .. } => *elapsed_ms,
            Self::NotRunning | Self::Incompatible { .. } => 0,
        }
    }

    pub(crate) fn is_not_running(&self) -> bool {
        matches!(self, Self::NotRunning)
    }

    pub(crate) fn is_busy(&self) -> bool {
        matches!(self, Self::Busy { .. })
    }
}

impl fmt::Display for HostConnectFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotRunning => write!(f, "no running compatible Alera runtime host"),
            Self::Busy { stage, elapsed_ms } => {
                write!(
                    f,
                    "runtime host is busy or timed out during {stage} after {elapsed_ms}ms"
                )
            }
            Self::Incompatible { reason } => write!(f, "{reason}"),
            Self::Failed {
                stage,
                elapsed_ms,
                reason,
            } => write!(
                f,
                "runtime host connection failed during {stage} after {elapsed_ms}ms: {reason}"
            ),
        }
    }
}

impl std::error::Error for HostConnectFailure {}

/// Liveness probing state machine matching Classic `_TerminalHostClientHeartbeat`.
///
/// A single request timeout starts `status.get` probes instead of closing the
/// shared socket. Only `HEARTBEAT_FAILURE_LIMIT` consecutive failed probes mark
/// the connection dead.
#[derive(Debug, Clone)]
pub(crate) struct HeartbeatTracker {
    interval: Duration,
    failure_limit: u32,
    active: bool,
    consecutive_failures: u32,
    next_probe_at: Option<Instant>,
    probe_in_flight: bool,
}

impl Default for HeartbeatTracker {
    fn default() -> Self {
        Self::new(HEARTBEAT_INTERVAL, HEARTBEAT_FAILURE_LIMIT)
    }
}

impl HeartbeatTracker {
    pub(crate) fn new(interval: Duration, failure_limit: u32) -> Self {
        Self {
            interval,
            failure_limit: failure_limit.max(1),
            active: false,
            consecutive_failures: 0,
            next_probe_at: None,
            probe_in_flight: false,
        }
    }

    pub(crate) fn is_active(&self) -> bool {
        self.active
    }

    pub(crate) fn consecutive_failures(&self) -> u32 {
        self.consecutive_failures
    }

    pub(crate) fn next_probe_at(&self) -> Option<Instant> {
        if self.active && !self.probe_in_flight {
            self.next_probe_at
        } else {
            None
        }
    }

    pub(crate) fn note_request_timeout(&mut self, now: Instant) {
        if self.active {
            return;
        }
        self.active = true;
        self.consecutive_failures = 0;
        self.probe_in_flight = false;
        self.next_probe_at = Some(now + self.interval);
    }

    pub(crate) fn note_host_response(&mut self) {
        self.reset();
    }

    pub(crate) fn take_due_probe(&mut self, now: Instant) -> bool {
        if !self.active || self.probe_in_flight {
            return false;
        }
        let Some(due) = self.next_probe_at else {
            return false;
        };
        if now < due {
            return false;
        }
        self.probe_in_flight = true;
        self.next_probe_at = Some(now + self.interval);
        true
    }

    pub(crate) fn note_probe_succeeded(&mut self) {
        self.reset();
    }

    /// Returns `true` when consecutive probe failures reached the disconnect threshold.
    pub(crate) fn note_probe_failed(&mut self, now: Instant) -> bool {
        if !self.active {
            return false;
        }
        self.probe_in_flight = false;
        self.consecutive_failures = self.consecutive_failures.saturating_add(1);
        if self.consecutive_failures >= self.failure_limit {
            self.reset();
            return true;
        }
        self.next_probe_at = Some(now + self.interval);
        false
    }

    pub(crate) fn reset(&mut self) {
        self.active = false;
        self.consecutive_failures = 0;
        self.next_probe_at = None;
        self.probe_in_flight = false;
    }
}

/// Paces independent reconnect attempts after a failed connect.
#[derive(Debug, Clone)]
pub(crate) struct ConnectCooldown {
    cooldown: Duration,
    not_before: Option<Instant>,
    failure: Option<(&'static str, PublishedHosts)>,
}

/// Which control files were there, to notice that another Host published one.
pub(crate) type PublishedHosts = [Option<(std::time::SystemTime, u64)>; 2];

impl Default for ConnectCooldown {
    fn default() -> Self {
        Self::new(CONNECT_RETRY_COOLDOWN)
    }
}

impl ConnectCooldown {
    pub(crate) fn new(cooldown: Duration) -> Self {
        Self {
            cooldown,
            not_before: None,
            failure: None,
        }
    }

    pub(crate) fn can_attempt(&self, now: Instant) -> bool {
        self.not_before.is_none_or(|deadline| now >= deadline)
    }

    pub(crate) fn record_failure(&mut self, now: Instant) {
        self.not_before = Some(now + self.cooldown);
    }

    pub(crate) fn record_success(&mut self) {
        self.not_before = None;
        self.failure = None;
    }

    pub(crate) fn record_connect_failure(
        &mut self,
        now: Instant,
        reason: &'static str,
        published: PublishedHosts,
    ) {
        self.record_failure(now);
        self.failure = Some((reason, published));
    }

    /// Why not to connect now. A Host that is not running must not turn into
    /// one that is slow, and a Host that appeared meanwhile is asked at once.
    pub(crate) fn blocked(&self, now: Instant, published: PublishedHosts) -> Option<&'static str> {
        if self.can_attempt(now) {
            return None;
        }
        match self.failure {
            Some((_, before)) if before != published => None,
            Some((reason, _)) => Some(reason),
            None => Some("timeout"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heartbeat_stays_alive_until_three_consecutive_probe_failures() {
        let start = Instant::now();
        let mut tracker = HeartbeatTracker::default();
        assert!(!tracker.is_active());

        // A single request timeout arms probing without disconnecting.
        tracker.note_request_timeout(start);
        assert!(tracker.is_active());
        assert_eq!(tracker.consecutive_failures(), 0);
        assert!(!tracker.take_due_probe(start + Duration::from_secs(14)));

        // Repeated timeouts while probing must not reset the failure count.
        assert!(tracker.take_due_probe(start + Duration::from_secs(15)));
        assert!(!tracker.note_probe_failed(start + Duration::from_secs(20)));
        assert_eq!(tracker.consecutive_failures(), 1);
        tracker.note_request_timeout(start + Duration::from_secs(21));
        assert_eq!(tracker.consecutive_failures(), 1);

        assert!(tracker.take_due_probe(start + Duration::from_secs(35)));
        assert!(!tracker.note_probe_failed(start + Duration::from_secs(40)));
        assert_eq!(tracker.consecutive_failures(), 2);

        assert!(tracker.take_due_probe(start + Duration::from_secs(55)));
        assert!(tracker.note_probe_failed(start + Duration::from_secs(60)));
        assert!(!tracker.is_active());
        assert_eq!(tracker.consecutive_failures(), 0);
    }

    #[test]
    fn heartbeat_resets_when_probe_or_any_host_response_succeeds() {
        let start = Instant::now();
        let mut tracker = HeartbeatTracker::default();
        tracker.note_request_timeout(start);
        assert!(tracker.take_due_probe(start + Duration::from_secs(15)));
        assert!(!tracker.note_probe_failed(start + Duration::from_secs(20)));
        assert_eq!(tracker.consecutive_failures(), 1);

        tracker.note_probe_succeeded();
        assert!(!tracker.is_active());
        assert_eq!(tracker.consecutive_failures(), 0);

        tracker.note_request_timeout(start + Duration::from_secs(30));
        assert!(tracker.take_due_probe(start + Duration::from_secs(45)));
        assert!(!tracker.note_probe_failed(start + Duration::from_secs(50)));
        tracker.note_host_response();
        assert!(!tracker.is_active());
        assert_eq!(tracker.consecutive_failures(), 0);
    }

    #[test]
    fn connect_cooldown_blocks_immediate_retries_and_clears_on_success() {
        let start = Instant::now();
        let mut cooldown = ConnectCooldown::default();
        assert!(cooldown.can_attempt(start));
        cooldown.record_failure(start);
        assert!(!cooldown.can_attempt(start + Duration::from_millis(1999)));
        assert!(cooldown.can_attempt(start + Duration::from_secs(2)));
        cooldown.record_failure(start + Duration::from_secs(3));
        assert!(!cooldown.can_attempt(start + Duration::from_secs(4)));
        cooldown.record_success();
        assert!(cooldown.can_attempt(start + Duration::from_secs(4)));
    }

    #[test]
    fn a_cooldown_repeats_the_reason_until_another_host_appears() {
        let start = Instant::now();
        let file = Some((std::time::SystemTime::UNIX_EPOCH, 7));
        let mut cooldown = ConnectCooldown::default();
        cooldown.record_connect_failure(start, "not_running", [file, None]);
        assert_eq!(cooldown.blocked(start, [file, None]), Some("not_running"));
        assert_eq!(cooldown.blocked(start, [file, file]), None);
        assert_eq!(
            cooldown.blocked(start + Duration::from_secs(2), [file, None]),
            None
        );
        cooldown.record_success();
        cooldown.record_failure(start);
        assert_eq!(cooldown.blocked(start, [None, None]), Some("timeout"));
    }

    #[test]
    fn connect_failure_distinguishes_not_running_from_busy() {
        assert!(HostConnectFailure::NotRunning.is_not_running());
        assert!(!HostConnectFailure::NotRunning.is_busy());
        let busy = HostConnectFailure::Busy {
            stage: "hello",
            elapsed_ms: 10_005,
        };
        assert!(busy.is_busy());
        assert!(!busy.is_not_running());
        assert_eq!(busy.error_kind(), "timeout");
        assert_eq!(busy.elapsed_ms(), 10_005);
    }
}
