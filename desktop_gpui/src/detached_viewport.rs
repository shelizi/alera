//! Debounced geometry for a detached viewport, independent of GPUI.
//! At most one request may own an outstanding Host acknowledgement.
use std::time::{Duration, Instant};

const DEBOUNCE: Duration = Duration::from_millis(300);
const ACK_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Default)]
pub struct DetachedViewportGate {
    desired: Option<((u16, u16), Instant)>,
    attempted: Option<(u16, u16)>,
    pending: Option<(u64, Instant)>,
}

impl DetachedViewportGate {
    pub fn observe(&mut self, dims: Option<(u16, u16)>, now: Instant) -> bool {
        let dims =
            dims.filter(|(cols, rows)| (20..=512).contains(cols) && (5..=200).contains(rows));
        if self.desired.map(|(dims, _)| dims) == dims {
            return false;
        }
        self.desired = dims.map(|dims| (dims, now));
        true
    }

    pub fn ready(&self, now: Instant) -> Option<(u16, u16)> {
        let (dims, since) = self.desired?;
        (self.pending.is_none()
            && self.attempted != Some(dims)
            && now.saturating_duration_since(since) >= DEBOUNCE)
            .then_some(dims)
    }

    pub fn sent(&mut self, request_id: u64, dims: (u16, u16), now: Instant) {
        debug_assert_eq!(self.ready(now), Some(dims));
        self.attempted = Some(dims);
        self.pending = Some((request_id, now));
    }

    pub fn complete(&mut self, request_id: u64) -> bool {
        if !self.pending.is_some_and(|(id, _)| id == request_id) {
            return false;
        }
        self.pending = None;
        true
    }

    pub fn pending(&self) -> bool {
        self.pending.is_some()
    }

    pub fn timed_out(&self, now: Instant) -> bool {
        self.pending
            .is_some_and(|(_, since)| now.saturating_duration_since(since) >= ACK_TIMEOUT)
    }

    pub fn timeout_deadline(&self) -> Option<Instant> {
        self.pending
            .and_then(|(_, since)| since.checked_add(ACK_TIMEOUT))
    }

    pub fn next_wake_deadline(&self, now: Instant, retry_interval: Duration) -> Option<Instant> {
        if let Some(deadline) = self.timeout_deadline() {
            return Some(deadline);
        }
        let (dims, since) = self.desired?;
        if self.attempted == Some(dims) {
            return None;
        }
        if self.ready(now).is_some() {
            return now.checked_add(retry_interval);
        }
        since.checked_add(DEBOUNCE)
    }

    /// The old lease is retired when the stream disconnects. Keep the last
    /// attempted size to avoid request/reconnect loops on an older Host.
    pub fn stream_lost(&mut self) -> bool {
        self.pending.take().is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resize_debounces_and_coalesces_while_acknowledgement_is_pending() {
        let mut gate = DetachedViewportGate::default();
        let now = Instant::now();
        assert!(gate.observe(Some((80, 24)), now));
        assert!(!gate.observe(Some((80, 24)), now + Duration::from_millis(200)));
        assert_eq!(gate.ready(now + DEBOUNCE), Some((80, 24)));
        gate.sent(1, (80, 24), now + DEBOUNCE);
        assert!(gate.pending());
        let changed = now + Duration::from_millis(400);
        gate.observe(Some((110, 40)), changed);
        gate.observe(Some((120, 42)), changed + Duration::from_millis(50));
        assert_eq!(gate.ready(changed + Duration::from_secs(1)), None);
        assert!(!gate.complete(2));
        assert!(gate.complete(1));
        let later = changed + Duration::from_secs(1);
        assert_eq!(gate.ready(later), Some((120, 42)));
        gate.sent(3, (120, 42), later);
        assert!(gate.complete(3));
        assert!(!gate.complete(3));
        assert_eq!(gate.ready(later + Duration::from_secs(10)), None);
    }

    #[test]
    fn rejected_or_disconnected_request_is_not_repeated_at_same_geometry() {
        let mut gate = DetachedViewportGate::default();
        let now = Instant::now();
        gate.observe(Some((80, 24)), now);
        gate.sent(7, (80, 24), now + DEBOUNCE);
        assert_eq!(
            gate.timeout_deadline(),
            Some(now + DEBOUNCE + ACK_TIMEOUT),
        );
        assert!(!gate.timed_out(now + DEBOUNCE + Duration::from_secs(4)));
        assert!(gate.timed_out(now + DEBOUNCE + ACK_TIMEOUT));
        assert!(gate.stream_lost());
        assert!(!gate.pending());
        assert!(!gate.complete(7));
        assert_eq!(gate.ready(now + Duration::from_secs(10)), None);
        let changed = now + Duration::from_secs(11);
        gate.observe(Some((81, 24)), changed);
        assert_eq!(gate.ready(changed + DEBOUNCE), Some((81, 24)));
    }

    #[test]
    fn ready_resize_keeps_a_bounded_retry_deadline_until_it_can_be_sent() {
        let mut gate = DetachedViewportGate::default();
        let start = Instant::now();
        assert!(gate.observe(Some((100, 32)), start));
        assert_eq!(
            gate.next_wake_deadline(start, Duration::from_millis(150)),
            Some(start + DEBOUNCE),
        );
        let ready_at = start + DEBOUNCE;
        assert_eq!(
            gate.next_wake_deadline(ready_at, Duration::from_millis(150)),
            Some(ready_at + Duration::from_millis(150)),
        );
        assert_eq!(
            gate.next_wake_deadline(
                ready_at + Duration::from_millis(150),
                Duration::from_millis(150),
            ),
            Some(ready_at + Duration::from_millis(300)),
        );
        gate.sent(9, (100, 32), ready_at);
        assert_eq!(
            gate.next_wake_deadline(ready_at, Duration::from_millis(150)),
            Some(ready_at + ACK_TIMEOUT),
        );
    }

    #[test]
    fn invalid_or_tiny_window_cannot_dispatch_a_resize() {
        let mut gate = DetachedViewportGate::default();
        let now = Instant::now();
        assert!(!gate.observe(Some((0, 0)), now));
        assert!(!gate.observe(Some((513, 200)), now));
        assert!(gate.observe(Some((20, 5)), now));
        assert!(gate.observe(None, now + Duration::from_millis(200)));
        assert_eq!(gate.ready(now + Duration::from_secs(10)), None);
    }
}
