//! Event and deadline helpers for Workbench tasks that should sleep while idle.
use super::*;
use std::{
    future::Future,
    pin::pin,
    sync::Mutex,
    task::{Poll, Waker},
    time::{Duration, Instant},
};

pub(super) const GIT_PUMP_MIN_INTERVAL: Duration = Duration::from_millis(250);

#[derive(Default)]
pub(super) struct IdleWakeSignal(Mutex<(bool, Option<Waker>)>);

impl IdleWakeSignal {
    pub(super) fn raise(&self) {
        let waker = {
            let mut state = self.0.lock().unwrap_or_else(|error| error.into_inner());
            state.0 = true;
            state.1.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    pub(super) async fn raised(&self) {
        self.raised_or(std::future::pending()).await;
    }

    /// Returns true for a signal and false when the deadline expires.
    pub(super) async fn raised_or(&self, timer: impl Future<Output = ()>) -> bool {
        let mut timer = pin!(timer);
        std::future::poll_fn(|cx| {
            let mut state = self.0.lock().unwrap_or_else(|error| error.into_inner());
            if std::mem::take(&mut state.0) {
                state.1 = None;
                return Poll::Ready(true);
            }
            state.1 = Some(cx.waker().clone());
            match timer.as_mut().poll(cx) {
                Poll::Ready(()) => {
                    state.1 = None;
                    Poll::Ready(false)
                }
                Poll::Pending => Poll::Pending,
            }
        })
        .await
    }
}

impl Workbench {
    pub(super) fn start_global_agent_inspector_polling(&self, cx: &mut Context<Self>) {
        let epoch = self.global_agent_inspector_epoch;
        cx.spawn(async move |view, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(650))
                .await;
            let keep_polling = view
                .update(cx, |view, cx| {
                    if !inspector_poll_is_current(
                        epoch,
                        view.global_agent_inspector_epoch,
                        view.global_agent_inspector.is_some(),
                    ) {
                        return false;
                    }
                    view.refresh_global_agent_inspector(cx);
                    true
                })
                .unwrap_or(false);
            if !keep_polling {
                break;
            }
        })
        .detach();
    }
}

pub(super) fn inspector_poll_is_current(
    task_epoch: u64,
    current_epoch: u64,
    is_open: bool,
) -> bool {
    is_open && task_epoch == current_epoch
}

pub(super) fn next_deadline_delay(
    now: Instant,
    deadlines: impl IntoIterator<Item = Option<Instant>>,
) -> Option<Duration> {
    deadlines
        .into_iter()
        .flatten()
        .map(|deadline| deadline.saturating_duration_since(now))
        .min()
}

pub(super) const fn git_watch_fallback_delay(semantic_stamp_active: bool) -> Duration {
    if semantic_stamp_active {
        Duration::from_millis(250)
    } else {
        Duration::from_secs(2)
    }
}

pub(super) fn git_pump_wait(
    now: Instant,
    last_pump: Option<Instant>,
    debounce_delay: Option<Duration>,
) -> Option<Duration> {
    let rate_limit = last_pump.map(|last| {
        GIT_PUMP_MIN_INTERVAL.saturating_sub(now.saturating_duration_since(last))
    });
    match (debounce_delay, rate_limit) {
        (Some(debounce), Some(rate)) => Some(debounce.max(rate)),
        (Some(debounce), None) => Some(debounce),
        (None, Some(rate)) => Some(rate),
        (None, None) => None,
    }
}

pub(super) fn same_target_multiset<T: Clone + PartialEq>(left: &[T], right: &[T]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut unmatched = right.to_vec();
    for target in left {
        let Some(index) = unmatched.iter().position(|candidate| candidate == target) else {
            return false;
        };
        unmatched.swap_remove(index);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        sync::{
            atomic::{AtomicUsize, Ordering},
            Arc,
        },
        task::{Context, Wake},
    };

    struct Count(AtomicUsize);

    impl Wake for Count {
        fn wake(self: Arc<Self>) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }

    #[test]
    fn wake_signal_coalesces_and_keeps_a_signal_until_a_waiter_observes_it() {
        let signal = IdleWakeSignal::default();
        let count = Arc::new(Count(AtomicUsize::new(0)));
        let waker = Waker::from(count.clone());
        let mut cx = Context::from_waker(&waker);
        let mut waiting = pin!(signal.raised_or(std::future::pending()));
        assert!(waiting.as_mut().poll(&mut cx).is_pending());
        signal.raise();
        signal.raise();
        assert_eq!(count.0.load(Ordering::Relaxed), 1);
        assert!(waiting.as_mut().poll(&mut cx).is_ready());
        signal.raise();
        assert!(pin!(signal.raised_or(std::future::pending())).poll(&mut cx).is_ready());
    }

    #[test]
    fn inspector_poll_ends_when_its_epoch_is_closed_or_replaced() {
        assert!(inspector_poll_is_current(7, 7, true));
        assert!(!inspector_poll_is_current(7, 8, true));
        assert!(!inspector_poll_is_current(7, 7, false));
    }

    #[test]
    fn resize_wait_uses_the_earlier_quiet_or_detached_ack_deadline() {
        let now = Instant::now();
        assert_eq!(next_deadline_delay(now, []), None);
        assert_eq!(
            next_deadline_delay(
                now,
                [
                    Some(now + Duration::from_millis(300)),
                    Some(now + Duration::from_secs(5)),
                ],
            ),
            Some(Duration::from_millis(300)),
        );
        assert_eq!(
            next_deadline_delay(
                now,
                [Some(now + Duration::from_secs(5)), Some(now - Duration::from_millis(1))],
            ),
            Some(Duration::ZERO),
        );
    }

    #[test]
    fn viewport_target_comparison_ignores_probe_order_but_keeps_duplicate_counts() {
        assert!(same_target_multiset(&["primary", "secondary"], &["secondary", "primary"]));
        assert!(same_target_multiset(&["same", "same"], &["same", "same"]));
        assert!(!same_target_multiset(&["same", "same"], &["same"]));
    }

    #[test]
    fn git_watch_fallback_is_slow_when_no_semantic_result_needs_freshness() {
        assert_eq!(git_watch_fallback_delay(false), Duration::from_secs(2));
        assert_eq!(
            git_watch_fallback_delay(true),
            Duration::from_millis(250),
        );
    }

    #[test]
    fn git_pump_wait_enforces_spacing_and_respects_later_debounce() {
        let last = Instant::now();
        assert_eq!(
            git_pump_wait(last, Some(last), Some(Duration::from_millis(120))),
            Some(Duration::from_millis(250)),
        );
        assert_eq!(
            git_pump_wait(
                last + Duration::from_millis(100),
                Some(last),
                Some(Duration::from_millis(40)),
            ),
            Some(Duration::from_millis(150)),
        );
        assert_eq!(
            git_pump_wait(last, Some(last), Some(Duration::from_millis(400))),
            Some(Duration::from_millis(400)),
        );
        assert_eq!(
            git_pump_wait(last, None, Some(Duration::from_millis(120))),
            Some(Duration::from_millis(120)),
        );
    }
}
