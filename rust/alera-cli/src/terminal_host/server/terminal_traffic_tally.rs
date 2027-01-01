//! How much terminal content leaves the Host as running output, as the part a
//! client missed and as a whole snapshot. Only counts and byte sizes, never
//! the content, the terminal or the client.

use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

const WRITTEN_EVERY: Duration = Duration::from_secs(300);

#[derive(Clone, Copy)]
pub(super) enum TerminalTraffic {
    /// A batch of output as it happens.
    Live,
    /// Only what a client had not received.
    Delta,
    /// A snapshot in a reply, counted as its Base64 text.
    Snapshot,
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
struct Sent {
    count: u64,
    bytes: u64,
    /// The part of `bytes` that went to Relay clients.
    relay_bytes: u64,
}

struct Tally {
    since: Instant,
    sent: [Sent; 3],
}

impl Tally {
    fn new(now: Instant) -> Self {
        Self {
            since: now,
            sent: Default::default(),
        }
    }

    /// Adds one delivery. Every `WRITTEN_EVERY` it hands out what was counted,
    /// with how long that took, and starts over.
    fn note(
        &mut self,
        kind: TerminalTraffic,
        bytes: usize,
        relay: bool,
        now: Instant,
    ) -> Option<([Sent; 3], Duration)> {
        let sent = &mut self.sent[kind as usize];
        let bytes = bytes as u64;
        sent.count += 1;
        sent.bytes += bytes;
        if relay {
            sent.relay_bytes += bytes;
        }
        let took = now.duration_since(self.since);
        if took < WRITTEN_EVERY {
            return None;
        }
        let counted = self.sent;
        *self = Self::new(now);
        Some((counted, took))
    }
}

pub(super) fn note(kind: TerminalTraffic, bytes: usize, relay: bool) {
    static TALLY: LazyLock<Mutex<Tally>> = LazyLock::new(|| Mutex::new(Tally::new(Instant::now())));
    let written = TALLY
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .note(kind, bytes, relay, Instant::now());
    let Some(([live, delta, snapshot], took)) = written else {
        return;
    };
    tracing::info!(
        seconds = took.as_secs(),
        live = live.count,
        live_bytes = live.bytes,
        live_relay_bytes = live.relay_bytes,
        delta = delta.count,
        delta_bytes = delta.bytes,
        delta_relay_bytes = delta.relay_bytes,
        snapshot = snapshot.count,
        snapshot_bytes = snapshot.bytes,
        snapshot_relay_bytes = snapshot.relay_bytes,
        "terminal traffic"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_are_handed_out_once_per_interval() {
        let start = Instant::now();
        let mut tally = Tally::new(start);
        assert!(tally
            .note(TerminalTraffic::Live, 10, false, start)
            .is_none());
        assert!(tally.note(TerminalTraffic::Live, 5, true, start).is_none());
        let (sent, took) = tally
            .note(TerminalTraffic::Snapshot, 100, true, start + WRITTEN_EVERY)
            .unwrap();
        assert_eq!(took, WRITTEN_EVERY);
        assert_eq!(
            sent,
            [
                Sent {
                    count: 2,
                    bytes: 15,
                    relay_bytes: 5
                },
                Sent::default(),
                Sent {
                    count: 1,
                    bytes: 100,
                    relay_bytes: 100
                },
            ]
        );
        assert!(tally
            .note(TerminalTraffic::Delta, 1, false, start + WRITTEN_EVERY)
            .is_none());
    }
}
