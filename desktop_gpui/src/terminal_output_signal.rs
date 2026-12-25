//! Wakes the Workbench as soon as the Host stream reader has output, so a
//! typed key is not echoed only at the next timer tick.
use std::{future::Future, pin::pin, sync::Mutex, task::{Poll, Waker}};

#[derive(Default)]
pub struct TerminalOutputSignal(Mutex<(bool, Option<Waker>)>);

impl TerminalOutputSignal {
    pub fn raise(&self) {
        let waker = {
            let mut state = self.0.lock().unwrap_or_else(|error| error.into_inner());
            state.0 = true;
            state.1.take()
        };
        if let Some(waker) = waker { waker.wake(); }
    }

    /// Ends at the first signal or when `timer` ends. A signal raised between
    /// two calls is kept, and any number of them count once.
    pub async fn raised_or(&self, timer: impl Future<Output = ()>) {
        let mut timer = pin!(timer);
        std::future::poll_fn(|cx| {
            {
                let mut state = self.0.lock().unwrap_or_else(|error| error.into_inner());
                if std::mem::take(&mut state.0) { return Poll::Ready(()); }
                state.1 = Some(cx.waker().clone());
            }
            timer.as_mut().poll(cx)
        }).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::{atomic::{AtomicUsize, Ordering}, Arc}, task::{Context, Wake}};

    struct Count(AtomicUsize);
    impl Wake for Count {
        fn wake(self: Arc<Self>) { self.0.fetch_add(1, Ordering::Relaxed); }
    }

    #[test]
    fn output_ends_the_wait_once_and_the_timer_still_works() {
        let signal = TerminalOutputSignal::default();
        let count = Arc::new(Count(AtomicUsize::new(0)));
        let waker = Waker::from(count.clone());
        let mut cx = Context::from_waker(&waker);
        {
            let mut waiting = pin!(signal.raised_or(std::future::pending()));
            assert!(waiting.as_mut().poll(&mut cx).is_pending());
            signal.raise();
            signal.raise();
            assert_eq!(count.0.load(Ordering::Relaxed), 1);
            assert!(waiting.as_mut().poll(&mut cx).is_ready());
        }
        assert!(pin!(signal.raised_or(std::future::pending())).poll(&mut cx).is_pending());
        signal.raise();
        assert!(pin!(signal.raised_or(std::future::pending())).poll(&mut cx).is_ready());
        assert!(pin!(signal.raised_or(async {})).poll(&mut cx).is_ready());
    }
}
