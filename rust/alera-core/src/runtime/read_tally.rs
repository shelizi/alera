//! Counts the reads of lists that are asked for again and again, so that the
//! log of a Host tells which of them are worth making cheaper.
use super::RuntimeStore;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReadCount {
    pub name: &'static str,
    pub reads: u64,
    /// Of the long texts that came back, not of the pages SQLite read.
    pub bytes: u64,
}

#[derive(Default)]
struct Counted {
    since: Option<Instant>,
    counts: BTreeMap<&'static str, (u64, u64)>,
}

#[derive(Clone, Default)]
pub(super) struct ReadTally(Arc<Mutex<Counted>>);

impl ReadTally {
    pub(super) fn note(&self, name: &'static str, bytes: usize) {
        let mut counted = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        counted.since.get_or_insert_with(Instant::now);
        let count = counted.counts.entry(name).or_default();
        count.0 += 1;
        count.1 += bytes as u64;
    }

    fn take_after(&self, every: Duration) -> Option<Vec<ReadCount>> {
        let mut counted = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if counted.since.is_none_or(|since| since.elapsed() < every) {
            return None;
        }
        counted.since = None;
        let counts = std::mem::take(&mut counted.counts);
        Some(
            counts
                .into_iter()
                .map(|(name, (reads, bytes))| ReadCount { name, reads, bytes })
                .collect(),
        )
    }
}

impl RuntimeStore {
    /// What was counted, once `every` has passed since the first of it.
    pub fn take_read_counts(&self, every: Duration) -> Option<Vec<ReadCount>> {
        self.read_tally.take_after(every)
    }
}
