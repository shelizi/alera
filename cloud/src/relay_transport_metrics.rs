//! Bounded process-local counters. No client identity, payload or grant is retained.
use crate::{mcp_relay::RelayError, mobile_relay::Role};
use serde::{Deserialize, Serialize};
use std::{
    sync::{Arc, Mutex},
    time::Instant,
};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Rejections {
    pub(crate) credential: u64,
    pub(crate) policy: u64,
    pub(crate) capacity: u64,
    pub(crate) runtime_offline: u64,
    pub(crate) replay: u64,
    pub(crate) authorization_unavailable: u64,
    pub(crate) lease_rejected: u64,
    pub(crate) other: u64,
    pub(crate) abandoned: u64,
}

#[derive(Clone, Copy)]
pub(super) enum Rejection {
    Credential,
    Policy,
    Capacity,
    RuntimeOffline,
    Replay,
    AuthorizationUnavailable,
    LeaseRejected,
    Other,
    Abandoned,
}

impl From<RelayError> for Rejection {
    fn from(error: RelayError) -> Self {
        match error {
            RelayError::InvalidCredential => Self::Credential,
            RelayError::AccessDenied => Self::Policy,
            RelayError::Busy => Self::Capacity,
            RelayError::Offline => Self::RuntimeOffline,
            RelayError::Replay => Self::Replay,
            _ => Self::Other,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Disconnections {
    pub(crate) peer_closed: u64,
    pub(crate) transport_lost: u64,
    pub(crate) replaced: u64,
    pub(crate) peer_unavailable: u64,
    pub(crate) policy_or_lease: u64,
    pub(crate) peer_requested: u64,
    pub(crate) idle_timeout: u64,
    pub(crate) write_failed: u64,
    pub(crate) protocol: u64,
    pub(crate) capacity_or_retired: u64,
    pub(crate) other: u64,
    pub(crate) aborted: u64,
}

#[derive(Clone, Copy)]
pub(super) enum Disconnect {
    PeerClosed,
    TransportLost,
    Replaced,
    PeerUnavailable,
    PolicyOrLease,
    PeerRequested,
    IdleTimeout,
    WriteFailed,
    Protocol,
    CapacityOrRetired,
    Other,
    Aborted,
}

impl Disconnect {
    pub(super) fn from_code(code: u16) -> Self {
        match code {
            1000 => Self::PeerClosed,
            1007 | 1008 => Self::Protocol,
            1013 => Self::CapacityOrRetired,
            4001 => Self::Replaced,
            4002 => Self::PeerUnavailable,
            4003 => Self::PolicyOrLease,
            4004 => Self::PeerRequested,
            _ => Self::Other,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Totals {
    pub(crate) upgrade_attempts: u64,
    pub(crate) admitted_runtimes: u64,
    pub(crate) admitted_mobiles: u64,
    pub(crate) rejected: Rejections,
    pub(crate) disconnected: Disconnections,
    pub(crate) renewal_attempts: u64,
    pub(crate) renewal_acknowledged: u64,
    pub(crate) renewal_failed: u64,
    pub(crate) received_binary_messages: u64,
    pub(crate) received_binary_bytes: u64,
    pub(crate) sent_binary_messages: u64,
    pub(crate) sent_binary_bytes: u64,
    pub(crate) write_timeouts: u64,
    pub(crate) write_errors: u64,
}

impl Totals {
    pub(crate) fn admitted(&self) -> u64 {
        self.admitted_runtimes.saturating_add(self.admitted_mobiles)
    }

    pub(crate) fn rejected(&self) -> u64 {
        let r = self.rejected;
        [
            r.credential,
            r.policy,
            r.capacity,
            r.runtime_offline,
            r.replay,
            r.authorization_unavailable,
            r.lease_rejected,
            r.other,
            r.abandoned,
        ]
        .into_iter()
        .fold(0u64, u64::saturating_add)
    }

    pub(crate) fn admission_success_percent(&self) -> Option<f64> {
        success_percent(self.admitted(), self.rejected())
    }

    pub(crate) fn renewal_success_percent(&self) -> Option<f64> {
        success_percent(self.renewal_acknowledged, self.renewal_failed)
    }
}

fn success_percent(success: u64, failure: u64) -> Option<f64> {
    let completed = u128::from(success) + u128::from(failure);
    (completed > 0).then(|| (success as f64 / completed as f64) * 100.0)
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct TrafficRate {
    pub(crate) sample_millis: u64,
    pub(crate) received_bytes_per_second: u64,
    pub(crate) sent_bytes_per_second: u64,
    pub(crate) received_messages_per_second: u64,
    pub(crate) sent_messages_per_second: u64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct TransportSnapshot {
    pub(crate) uptime_millis: u64,
    pub(crate) totals: Totals,
    pub(crate) rate: Option<TrafficRate>,
}

impl TransportSnapshot {
    pub(crate) fn rate_since(&self, previous: &Self) -> Option<TrafficRate> {
        let elapsed = self.uptime_millis.checked_sub(previous.uptime_millis)?;
        if elapsed == 0 {
            return None;
        }
        let rate = |now: u64, before: u64| {
            let delta = now.checked_sub(before)?;
            Some(
                ((u128::from(delta) * 1000 / u128::from(elapsed)).min(u128::from(u64::MAX))) as u64,
            )
        };
        let a = self.totals;
        let b = previous.totals;
        Some(TrafficRate {
            sample_millis: elapsed,
            received_bytes_per_second: rate(a.received_binary_bytes, b.received_binary_bytes)?,
            sent_bytes_per_second: rate(a.sent_binary_bytes, b.sent_binary_bytes)?,
            received_messages_per_second: rate(
                a.received_binary_messages,
                b.received_binary_messages,
            )?,
            sent_messages_per_second: rate(a.sent_binary_messages, b.sent_binary_messages)?,
        })
    }
}

pub(super) struct Metrics {
    started: Instant,
    totals: Mutex<Totals>,
}

fn increment(value: &mut u64) {
    *value = value.saturating_add(1);
}

impl Metrics {
    pub(super) fn new() -> Self {
        Self {
            started: Instant::now(),
            totals: Mutex::new(Totals::default()),
        }
    }
    fn update(&self, update: impl FnOnce(&mut Totals)) {
        // Short, bounded synchronous update. No I/O, allocation or await.
        update(
            &mut self
                .totals
                .lock()
                .unwrap_or_else(|poison| poison.into_inner()),
        );
    }
    pub(super) fn snapshot(&self) -> TransportSnapshot {
        let totals = *self
            .totals
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        TransportSnapshot {
            uptime_millis: self.started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64,
            totals,
            rate: None,
        }
    }
    pub(super) fn attempt(self: &Arc<Self>) -> Attempt {
        self.update(|t| increment(&mut t.upgrade_attempts));
        Attempt {
            metrics: self.clone(),
            finished: false,
        }
    }
    fn reject(&self, reason: Rejection) {
        self.update(|t| {
            increment(match reason {
                Rejection::Credential => &mut t.rejected.credential,
                Rejection::Policy => &mut t.rejected.policy,
                Rejection::Capacity => &mut t.rejected.capacity,
                Rejection::RuntimeOffline => &mut t.rejected.runtime_offline,
                Rejection::Replay => &mut t.rejected.replay,
                Rejection::AuthorizationUnavailable => &mut t.rejected.authorization_unavailable,
                Rejection::LeaseRejected => &mut t.rejected.lease_rejected,
                Rejection::Other => &mut t.rejected.other,
                Rejection::Abandoned => &mut t.rejected.abandoned,
            })
        });
    }
    fn disconnect(&self, reason: Disconnect) {
        self.update(|t| {
            increment(match reason {
                Disconnect::PeerClosed => &mut t.disconnected.peer_closed,
                Disconnect::TransportLost => &mut t.disconnected.transport_lost,
                Disconnect::Replaced => &mut t.disconnected.replaced,
                Disconnect::PeerUnavailable => &mut t.disconnected.peer_unavailable,
                Disconnect::PolicyOrLease => &mut t.disconnected.policy_or_lease,
                Disconnect::PeerRequested => &mut t.disconnected.peer_requested,
                Disconnect::IdleTimeout => &mut t.disconnected.idle_timeout,
                Disconnect::WriteFailed => &mut t.disconnected.write_failed,
                Disconnect::Protocol => &mut t.disconnected.protocol,
                Disconnect::CapacityOrRetired => &mut t.disconnected.capacity_or_retired,
                Disconnect::Other => &mut t.disconnected.other,
                Disconnect::Aborted => &mut t.disconnected.aborted,
            })
        });
    }
    pub(super) fn received(&self, bytes: usize) {
        self.update(|t| {
            increment(&mut t.received_binary_messages);
            t.received_binary_bytes = t.received_binary_bytes.saturating_add(bytes as u64);
        });
    }
    pub(super) fn sent(&self, bytes: usize) {
        self.update(|t| {
            increment(&mut t.sent_binary_messages);
            t.sent_binary_bytes = t.sent_binary_bytes.saturating_add(bytes as u64);
        });
    }
    pub(super) fn write_timeout(&self) {
        self.update(|t| increment(&mut t.write_timeouts));
    }
    pub(super) fn write_error(&self) {
        self.update(|t| increment(&mut t.write_errors));
    }
    pub(super) fn renewal(self: &Arc<Self>) -> Renewal {
        self.update(|t| increment(&mut t.renewal_attempts));
        Renewal {
            metrics: self.clone(),
            acknowledged: false,
        }
    }
}

pub(super) struct Attempt {
    metrics: Arc<Metrics>,
    finished: bool,
}
impl Attempt {
    pub(super) fn reject(mut self, reason: Rejection) {
        self.metrics.reject(reason);
        self.finished = true;
    }
    pub(super) fn admit(mut self, role: Role) -> Connection {
        self.metrics.update(|t| {
            increment(match role {
                // Both are computers; the counters are also on disk.
                Role::Runtime | Role::Host => &mut t.admitted_runtimes,
                Role::Mobile => &mut t.admitted_mobiles,
            })
        });
        self.finished = true;
        Connection {
            metrics: self.metrics.clone(),
            finished: false,
        }
    }
}
impl Drop for Attempt {
    fn drop(&mut self) {
        if !self.finished {
            self.metrics.reject(Rejection::Abandoned);
        }
    }
}

pub(super) struct Connection {
    metrics: Arc<Metrics>,
    finished: bool,
}
impl Connection {
    pub(super) fn finish(mut self, reason: Disconnect) {
        self.metrics.disconnect(reason);
        self.finished = true;
    }
}
impl Drop for Connection {
    fn drop(&mut self) {
        if !self.finished {
            self.metrics.disconnect(Disconnect::Aborted);
        }
    }
}

pub(super) struct Renewal {
    metrics: Arc<Metrics>,
    acknowledged: bool,
}
impl Renewal {
    pub(super) fn acknowledge(mut self) {
        self.metrics
            .update(|t| increment(&mut t.renewal_acknowledged));
        self.acknowledged = true;
    }
}
impl Drop for Renewal {
    fn drop(&mut self) {
        if !self.acknowledged {
            self.metrics.update(|t| increment(&mut t.renewal_failed));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn terminal_outcomes_are_counted_once_and_dropped_work_is_visible() {
        let metrics = Arc::new(Metrics::new());
        metrics.attempt().reject(Rejection::Credential);
        drop(metrics.attempt());
        metrics
            .attempt()
            .admit(Role::Runtime)
            .finish(Disconnect::Replaced);
        drop(metrics.attempt().admit(Role::Mobile));
        metrics.renewal().acknowledge();
        drop(metrics.renewal());
        let totals = metrics.snapshot().totals;
        assert_eq!(totals.upgrade_attempts, 4);
        assert_eq!(totals.rejected.credential, 1);
        assert_eq!(totals.rejected.abandoned, 1);
        assert_eq!(totals.admitted_runtimes, 1);
        assert_eq!(totals.admitted_mobiles, 1);
        assert_eq!(totals.disconnected.replaced, 1);
        assert_eq!(totals.disconnected.aborted, 1);
        assert_eq!(
            (
                totals.renewal_attempts,
                totals.renewal_acknowledged,
                totals.renewal_failed
            ),
            (2, 1, 1)
        );
        assert_eq!(totals.admission_success_percent(), Some(50.0));
        assert_eq!(totals.renewal_success_percent(), Some(50.0));
        assert_eq!(Totals::default().admission_success_percent(), None);
        assert_eq!(Totals::default().renewal_success_percent(), None);
    }

    #[test]
    fn rates_use_monotonic_elapsed_time_and_reject_counter_reset() {
        let mut previous = TransportSnapshot {
            uptime_millis: 1000,
            ..Default::default()
        };
        previous.totals.received_binary_bytes = 10;
        let mut next = previous;
        next.uptime_millis = 3500;
        next.totals.received_binary_bytes = 2510;
        next.totals.sent_binary_bytes = 5000;
        next.totals.received_binary_messages = 10;
        let rate = next.rate_since(&previous).unwrap();
        assert_eq!(rate.sample_millis, 2500);
        assert_eq!(rate.received_bytes_per_second, 1000);
        assert_eq!(rate.sent_bytes_per_second, 2000);
        assert_eq!(rate.received_messages_per_second, 4);
        assert!(previous.rate_since(&next).is_none());
        assert!(next.rate_since(&next).is_none());
        next.totals.received_binary_bytes = 0;
        assert!(next.rate_since(&previous).is_none());
    }
}
