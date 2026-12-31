//! Merges run beside the server, one after the other in the order they were
//! asked for. Two worktrees can share one repository, so all of them share
//! this lane. Requests that wait take no place of other deferred work.
use crate::terminal_host::host_error::{HostError, HostResult};
use chrono::{DateTime, Utc};
use std::collections::HashMap;
use std::future::{poll_fn, ready, Future};
use std::pin::Pin;
use std::sync::Arc;
use std::task::Poll;
use std::time::{Duration, Instant};
use tokio::sync::{Mutex, OwnedMutexGuard, OwnedSemaphorePermit, Semaphore, TryAcquireError};

const MAX_REQUESTS: usize = 64;
/// Below the time an Agent waits for the answer of a tool.
const RECEIPT_AFTER: Duration = Duration::from_secs(40);

/// The branch merges that were asked for and have not ended, by batch and
/// branch.
#[derive(Clone, Default)]
pub(super) struct RunningMerges(Arc<std::sync::Mutex<HashMap<(String, String), RunningMerge>>>);

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct RunningMerge {
    pub(super) integration_branch: String,
    pub(super) started_at: DateTime<Utc>,
}

/// Dropping it ends the entry.
pub(super) struct RunningClaim {
    running: RunningMerges,
    key: (String, String),
}

impl RunningMerges {
    /// The error is the merge of this branch that already runs.
    pub(super) fn claim(
        &self,
        batch: &str,
        branch: &str,
        merge: RunningMerge,
    ) -> Result<RunningClaim, RunningMerge> {
        let key = (batch.to_owned(), branch.to_owned());
        let mut all = self.0.lock().unwrap_or_else(|lock| lock.into_inner());
        if let Some(known) = all.get(&key) {
            return Err(known.clone());
        }
        all.insert(key.clone(), merge);
        Ok(RunningClaim {
            running: self.clone(),
            key,
        })
    }

    pub(super) fn is_empty(&self) -> bool {
        let all = self.0.lock().unwrap_or_else(|lock| lock.into_inner());
        all.is_empty()
    }

    pub(super) fn of(&self, batch: &str, branch: &str) -> Option<RunningMerge> {
        let all = self.0.lock().unwrap_or_else(|lock| lock.into_inner());
        all.get(&(batch.to_owned(), branch.to_owned())).cloned()
    }
}

impl Drop for RunningClaim {
    fn drop(&mut self) {
        let mut all = self
            .running
            .0
            .lock()
            .unwrap_or_else(|lock| lock.into_inner());
        all.remove(&self.key);
    }
}

pub(super) struct MergeLane {
    turn: Arc<Mutex<()>>,
    /// Closed as soon as the Host ends.
    places: Arc<Semaphore>,
    pub(super) running: RunningMerges,
    /// When a merge that goes on is answered with a receipt.
    pub(super) receipt_after: Duration,
}

/// A place in the row. Dropping it lets the next one move up.
pub(super) struct MergePlace {
    turn: Pin<Box<dyn Future<Output = OwnedMutexGuard<()>> + Send>>,
    places: Arc<Semaphore>,
    place: OwnedSemaphorePermit,
    since: Instant,
}

/// Held until the result is stored.
pub(super) struct MergeTurn {
    pub(super) waited_ms: u64,
    _turn: OwnedMutexGuard<()>,
    _place: OwnedSemaphorePermit,
}

impl Default for MergeLane {
    fn default() -> Self {
        Self {
            turn: Arc::default(),
            places: Arc::new(Semaphore::new(MAX_REQUESTS)),
            running: RunningMerges::default(),
            receipt_after: RECEIPT_AFTER,
        }
    }
}

fn closing() -> HostError {
    HostError::state("The Host is closing. Nothing was changed; ask again when it runs.")
}

impl MergeLane {
    /// The order is settled when this returns, whenever the work itself begins.
    pub(super) async fn take_place(&self) -> HostResult<MergePlace> {
        let place = self.places.clone().try_acquire_owned();
        let place = place.map_err(|error| match error {
            TryAcquireError::Closed => closing(),
            TryAcquireError::NoPermits => {
                HostError::state("Too many merge requests are waiting. Ask again later.")
            }
        })?;
        // The lock is handed on in the order of the first poll. Without a
        // budget, that poll could return before it is in the row.
        let mut turn: Pin<Box<dyn Future<Output = OwnedMutexGuard<()>> + Send>> =
            Box::pin(tokio::task::unconstrained(self.turn.clone().lock_owned()));
        let first = poll_fn(|context| Poll::Ready(turn.as_mut().poll(context))).await;
        if let Poll::Ready(guard) = first {
            turn = Box::pin(ready(guard));
        }
        Ok(MergePlace {
            turn,
            places: self.places.clone(),
            place,
            since: Instant::now(),
        })
    }

    /// What still waits is refused from now on.
    pub(super) fn close(&self) {
        self.places.close();
    }

    /// Whether the running merge ended and stored its result in time.
    pub(super) async fn finish(&self, limit: Duration) -> bool {
        tokio::time::timeout(limit, self.turn.lock()).await.is_ok()
    }
}

impl MergePlace {
    pub(super) async fn turn(self) -> HostResult<MergeTurn> {
        let turn = self.turn.await;
        if self.places.is_closed() {
            return Err(closing());
        }
        Ok(MergeTurn {
            waited_ms: u64::try_from(self.since.elapsed().as_millis()).unwrap_or(u64::MAX),
            _turn: turn,
            _place: self.place,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn places_are_served_in_the_order_they_were_taken() {
        let lane = MergeLane::default();
        let running = lane.take_place().await.unwrap().turn().await.unwrap();
        let mut waiting = Vec::new();
        for _ in 0..3 {
            waiting.push(lane.take_place().await.unwrap());
        }
        // One that left does not let the others overtake the running one.
        drop(waiting.remove(1));
        let (told, mut heard) = tokio::sync::mpsc::unbounded_channel();
        // Started in reverse, so only the places can decide.
        for (index, place) in waiting.into_iter().enumerate().rev() {
            let told = told.clone();
            tokio::spawn(async move {
                let _turn = place.turn().await.unwrap();
                told.send(index).unwrap();
            });
        }
        for _ in 0..5 {
            tokio::task::yield_now().await;
        }
        assert!(heard.try_recv().is_err());
        drop(running);
        assert_eq!(heard.recv().await, Some(0));
        assert_eq!(heard.recv().await, Some(1));
    }

    #[tokio::test]
    async fn closing_waits_for_the_running_one_and_refuses_the_rest() {
        let lane = MergeLane::default();
        let running = lane.take_place().await.unwrap().turn().await.unwrap();
        let waiting = lane.take_place().await.unwrap();
        lane.close();
        assert!(lane.take_place().await.is_err());
        assert!(!lane.finish(Duration::from_millis(20)).await);
        drop(running);
        assert!(waiting.turn().await.is_err());
        assert!(lane.finish(Duration::from_secs(5)).await);
    }

    #[tokio::test]
    async fn a_full_row_refuses_more() {
        let lane = MergeLane::default();
        let mut places = Vec::new();
        for _ in 0..MAX_REQUESTS {
            places.push(lane.take_place().await.unwrap());
        }
        assert!(lane.take_place().await.is_err());
        places.pop();
        assert!(lane.take_place().await.is_ok());
    }
}
