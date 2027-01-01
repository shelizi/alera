//! Process-local recovery and ping/pong diagnostics for one Relay generation.
use std::time::Duration;
use tokio::time::Instant;

#[derive(Default)]
pub(super) struct RelayHealth {
    outage_started: Option<Instant>,
    connected_at: Option<chrono::DateTime<chrono::Utc>>,
    recovery_attempting: bool,
    outages: u64,
    recovery_attempts: u64,
    recovered: u64,
    unsuccessful_attempts: u64,
    last_recovery: Option<Duration>,
    ping_sequence: u64,
    pending_ping: Option<([u8; 8], Instant)>,
    last_rtt: Option<Duration>,
    grant_retry_at: Option<Instant>,
}

impl RelayHealth {
    pub(super) fn attempting(&mut self) {
        if self.outage_started.is_some() && !self.recovery_attempting {
            self.recovery_attempting = true;
            self.recovery_attempts = self.recovery_attempts.saturating_add(1);
        }
    }

    /// Returns how long the outage that ends here lasted.
    pub(super) fn connected(&mut self, now: Instant) -> Option<Duration> {
        self.connected_at = Some(chrono::Utc::now());
        self.pending_ping = None;
        self.last_rtt = None;
        if self.recovery_attempting {
            self.last_recovery = self
                .outage_started
                .take()
                .map(|started| now.saturating_duration_since(started));
            self.recovery_attempting = false;
            self.recovered = self.recovered.saturating_add(1);
            return self.last_recovery;
        }
        None
    }

    pub(super) fn ended(&mut self, now: Instant) {
        if self.recovery_attempting {
            self.unsuccessful_attempts = self.unsuccessful_attempts.saturating_add(1);
            self.recovery_attempting = false;
        }
        if self.connected_at.take().is_some() && self.outage_started.is_none() {
            self.outage_started = Some(now);
            self.outages = self.outages.saturating_add(1);
        }
        self.pending_ping = None;
        self.last_rtt = None;
    }

    pub(super) fn begin_ping(&mut self, now: Instant) -> ([u8; 8], bool) {
        let cleared = self.pending_ping.is_some() && self.last_rtt.take().is_some();
        self.ping_sequence = self.ping_sequence.wrapping_add(1);
        let payload = self.ping_sequence.to_be_bytes();
        self.pending_ping = Some((payload, now));
        (payload, cleared)
    }

    pub(super) fn pong(&mut self, payload: &[u8], now: Instant) -> bool {
        let Some((expected, started)) = self.pending_ping else {
            return false;
        };
        if payload != expected.as_slice() {
            return false;
        }
        self.pending_ping = None;
        self.last_rtt = Some(now.saturating_duration_since(started));
        true
    }

    pub(super) fn connected_at(&self) -> Option<chrono::DateTime<chrono::Utc>> {
        self.connected_at
    }

    // The renewal lane and reconnect loop share this monotonic deadline.
    // A grant expiring or a socket closing must not bypass Retry-After.
    pub(super) fn defer_grant(&mut self, now: Instant, delay: Duration) -> anyhow::Result<()> {
        if delay > super::failure::MAX_RETRY_AFTER {
            return Err(super::failure::RelayRetryLimit.into());
        }
        let deadline = now
            .checked_add(delay)
            .ok_or(super::failure::RelayRetryLimit)?;
        self.grant_retry_at = Some(
            self.grant_retry_at
                .map_or(deadline, |previous| previous.max(deadline)),
        );
        Ok(())
    }

    pub(super) fn grant_retry_remaining(&self, now: Instant) -> Duration {
        self.grant_retry_at.map_or(Duration::ZERO, |deadline| {
            deadline.saturating_duration_since(now)
        })
    }

    pub(super) fn json(&self) -> serde_json::Value {
        let completed = u128::from(self.recovered) + u128::from(self.unsuccessful_attempts);
        let milliseconds = |value: Duration| value.as_millis().min(u128::from(u64::MAX)) as u64;
        serde_json::json!({
            "outages":self.outages,
            "recoveryAttempts":self.recovery_attempts,
            "recovered":self.recovered,
            "unsuccessfulAttempts":self.unsuccessful_attempts,
            "recovering":self.outage_started.is_some(),
            "recoverySuccessPercent":(completed > 0).then(|| self.recovered as f64 * 100.0 / completed as f64),
            "lastRecoveryMillis":self.last_recovery.map(milliseconds),
            "pingRttMillis":self.last_rtt.map(milliseconds),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn renewal_deadline_survives_disconnect_and_is_never_shortened() {
        let mut health = RelayHealth::default();
        let now = Instant::now();
        health.connected(now);
        health.defer_grant(now, Duration::from_secs(60)).unwrap();
        health.ended(now + Duration::from_secs(5));
        health
            .defer_grant(now + Duration::from_secs(5), Duration::from_secs(2))
            .unwrap();
        assert_eq!(
            health.grant_retry_remaining(now + Duration::from_secs(5)),
            Duration::from_secs(55)
        );
        assert_eq!(
            health.grant_retry_remaining(now + Duration::from_secs(60)),
            Duration::ZERO
        );
        assert!(health.defer_grant(now, Duration::MAX).is_err());
    }
    #[test]
    fn recovery_excludes_initial_attempts_and_spans_retry_waits() {
        let mut health = RelayHealth::default();
        let now = Instant::now();
        health.attempting();
        health.ended(now);
        assert_eq!(health.json()["outages"], 0);
        assert!(health.json()["recoverySuccessPercent"].is_null());
        health.connected(now);
        health.ended(now);
        health.ended(now);
        health.attempting();
        health.attempting();
        health.ended(now + Duration::from_secs(2));
        health.attempting();
        health.connected(now + Duration::from_millis(7250));
        let report = health.json();
        assert_eq!(report["outages"], 1);
        assert_eq!(report["recoveryAttempts"], 2);
        assert_eq!(report["recovered"], 1);
        assert_eq!(report["unsuccessfulAttempts"], 1);
        assert_eq!(report["recoverySuccessPercent"], 50.0);
        assert_eq!(report["lastRecoveryMillis"], 7250);
        assert_eq!(report["recovering"], false);
    }

    #[test]
    fn ping_matches_only_current_payload_and_clears_stale_samples() {
        let mut health = RelayHealth::default();
        let now = Instant::now();
        health.connected(now);
        let (first, _) = health.begin_ping(now);
        assert!(!health.pong(&[0; 8], now));
        assert!(health.pong(&first, now + Duration::from_millis(42)));
        assert_eq!(health.json()["pingRttMillis"], 42);
        assert!(!health.pong(&first, now));
        let (second, _) = health.begin_ping(now + Duration::from_secs(20));
        let (third, cleared) = health.begin_ping(now + Duration::from_secs(40));
        assert!(cleared);
        assert!(health.json()["pingRttMillis"].is_null());
        assert!(!health.pong(&second, now));
        assert!(health.pong(&third, now + Duration::from_millis(40017)));
        assert_eq!(health.json()["pingRttMillis"], 17);
        health.ended(now);
        assert!(health.json()["pingRttMillis"].is_null());
    }
}
