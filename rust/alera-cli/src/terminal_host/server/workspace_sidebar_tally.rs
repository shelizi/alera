//! How often the whole sidebar is read again and how large it is. The size is
//! measured for one answer of each interval only, because measuring means
//! writing the answer out once more. Only numbers, never what is in it.

use std::io;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;

const WRITTEN_EVERY: Duration = Duration::from_secs(300);

/// Counts bytes and keeps none of them.
#[derive(Default)]
struct ByteCount(u64);

impl io::Write for ByteCount {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0 += bytes.len() as u64;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn encoded_bytes(payload: &Value) -> u64 {
    let mut count = ByteCount::default();
    // A `Value` always serializes and the writer never fails.
    let _ = serde_json::to_writer(&mut count, payload);
    count.0
}

#[derive(Debug, PartialEq, Eq)]
struct Reads {
    loads: u64,
    /// One load answers every request that waited for it.
    answers: u64,
    sampled_bytes: u64,
}

struct Tally {
    since: Instant,
    reads: Reads,
}

impl Tally {
    fn new(now: Instant) -> Self {
        Self {
            since: now,
            reads: Reads {
                loads: 0,
                answers: 0,
                sampled_bytes: 0,
            },
        }
    }

    fn note(&mut self, payload: &Value, answers: usize, now: Instant) -> Option<(Reads, Duration)> {
        if self.reads.loads == 0 {
            self.reads.sampled_bytes = encoded_bytes(payload);
        }
        self.reads.loads += 1;
        self.reads.answers += answers as u64;
        let took = now.duration_since(self.since);
        if took < WRITTEN_EVERY {
            return None;
        }
        let counted = std::mem::replace(self, Self::new(now)).reads;
        Some((counted, took))
    }
}

pub(super) fn note(payload: &Value, answers: usize) {
    static TALLY: LazyLock<Mutex<Tally>> = LazyLock::new(|| Mutex::new(Tally::new(Instant::now())));
    let written = TALLY
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .note(payload, answers, Instant::now());
    if let Some((reads, took)) = written {
        tracing::info!(
            seconds = took.as_secs(),
            loads = reads.loads,
            answers = reads.answers,
            sampled_bytes = reads.sampled_bytes,
            "workspace sidebar reads"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn one_answer_of_each_interval_is_measured() {
        let start = Instant::now();
        let mut tally = Tally::new(start);
        let payload = json!({"a": [1, 2]});
        assert!(tally.note(&payload, 2, start).is_none());
        let (reads, took) = tally
            .note(&json!({"a": []}), 1, start + WRITTEN_EVERY)
            .unwrap();
        assert_eq!(took, WRITTEN_EVERY);
        assert_eq!(
            reads,
            Reads {
                loads: 2,
                answers: 3,
                sampled_bytes: payload.to_string().len() as u64,
            }
        );
        assert_eq!(tally.reads.loads, 0);
    }
}
