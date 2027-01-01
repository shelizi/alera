//! Where the time of a long piece of work went: the names of its steps and
//! milliseconds, never what they handled.

use std::future::Future;
use std::time::{Duration, Instant};

use alera_core::runtime::with_write_wait;

const SLOW_AFTER: Duration = Duration::from_secs(1);
/// Shorter steps only lengthen the line.
const SHOWN_FROM: Duration = Duration::from_millis(10);

struct Step {
    name: &'static str,
    took: Duration,
    lock_wait: Duration,
}

/// Writes one line when it is dropped after more than a second, unless
/// `finish` took what it measured.
pub(super) struct StepTimes {
    work: &'static str,
    started: Instant,
    last: Instant,
    steps: Vec<Step>,
    finished: bool,
}

pub(super) struct Timed {
    pub(super) took_ms: u64,
    /// Waiting to begin write transactions, which is part of `took_ms`.
    pub(super) lock_wait_ms: u64,
    /// `name=took` or `name=took(lock wait)`, in milliseconds.
    pub(super) steps: String,
}

fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

impl StepTimes {
    pub(super) fn new(work: &'static str) -> Self {
        let now = Instant::now();
        Self {
            work,
            started: now,
            last: now,
            steps: Vec::new(),
            finished: false,
        }
    }

    pub(super) async fn time<F: Future>(&mut self, name: &'static str, work: F) -> F::Output {
        let started = Instant::now();
        // Boxed, so that a caller with many steps does not carry them all.
        let (output, lock_wait) = with_write_wait(Box::pin(work)).await;
        self.last = Instant::now();
        self.steps.push(Step {
            name,
            took: self.last - started,
            lock_wait,
        });
        output
    }

    /// Names the time since the step before this one, for steps in a row.
    pub(super) fn lap(&mut self, name: &'static str) {
        let now = Instant::now();
        self.steps.push(Step {
            name,
            took: now - self.last,
            lock_wait: Duration::ZERO,
        });
        self.last = now;
    }

    pub(super) fn finish(mut self) -> Timed {
        self.finished = true;
        self.measured(self.started.elapsed())
    }

    fn measured(&self, took: Duration) -> Timed {
        let shown: Vec<String> = self
            .steps
            .iter()
            .filter(|step| step.took >= SHOWN_FROM)
            .map(|step| match millis(step.lock_wait) {
                0 => format!("{}={}", step.name, millis(step.took)),
                wait => format!("{}={}({wait})", step.name, millis(step.took)),
            })
            .collect();
        Timed {
            took_ms: millis(took),
            lock_wait_ms: millis(self.steps.iter().map(|step| step.lock_wait).sum()),
            steps: shown.join(" "),
        }
    }
}

impl Drop for StepTimes {
    fn drop(&mut self) {
        let took = self.started.elapsed();
        if self.finished || took <= SLOW_AFTER {
            return;
        }
        let timed = self.measured(took);
        tracing::warn!(
            request = self.work,
            took_ms = timed.took_ms,
            lock_wait_ms = timed.lock_wait_ms,
            steps = %timed.steps,
            "steps of slow work"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn long_steps_are_named_with_their_times_only() {
        let mut times = StepTimes::new("botWakeTick");
        times.time("quick", async {}).await;
        let answer = times
            .time("slow", async {
                tokio::time::sleep(Duration::from_millis(30)).await;
                7
            })
            .await;
        assert_eq!(answer, 7);
        let timed = times.finish();
        assert!(timed.steps.starts_with("slow="), "{}", timed.steps);
        assert!(!timed.steps.contains("quick"), "{}", timed.steps);
        assert_eq!(timed.lock_wait_ms, 0);
    }
}
