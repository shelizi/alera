//! Names what kept the Host busy for more than a second. Everything else waits
//! for the server actor meanwhile, and a client that gives up after a few
//! seconds cannot tell what it waited for.

use std::time::{Duration, Instant};

const SLOW_AFTER: Duration = Duration::from_secs(1);
const MAX_NAME: usize = 64;

/// Writes one line when it is dropped too late: the name and the time, never
/// what was asked or answered.
pub(super) struct SlowWork {
    name: String,
    started: Instant,
    /// Of a request beside the actor, how long it waited for a free place.
    background: Option<u64>,
}

impl SlowWork {
    pub(super) fn watch(name: &str) -> Self {
        Self {
            name: shown_name(name),
            started: Instant::now(),
            background: None,
        }
    }

    pub(super) fn watch_background(name: &str, waited_ms: u64) -> Self {
        let mut work = Self::watch(name);
        work.background = Some(waited_ms);
        work
    }

    fn report(&self, took: Duration) {
        if took <= SLOW_AFTER {
            return;
        }
        let took_ms = u64::try_from(took.as_millis()).unwrap_or(u64::MAX);
        match self.background {
            None => tracing::warn!(request = %self.name, took_ms, "slow request held up the host"),
            // Often only a network or a program that takes its time.
            Some(waited_ms) => {
                tracing::info!(request = %self.name, took_ms, waited_ms, "slow background request")
            }
        }
    }
}

impl Drop for SlowWork {
    fn drop(&mut self) {
        self.report(self.started.elapsed());
    }
}

/// The name comes from the client, so anything may be in it.
fn shown_name(name: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-');
    if !name.is_empty() && name.len() <= MAX_NAME && name.chars().all(plain) {
        name.to_owned()
    } else {
        "unrecognized".to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use tracing::field::{Field, Visit};
    use tracing_subscriber::layer::{Context, SubscriberExt};

    #[derive(Clone, Default)]
    struct Lines(Arc<Mutex<Vec<String>>>);
    struct Fields(String);
    impl Visit for Fields {
        fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
            self.0 += &format!("{field}={value:?} ");
        }
    }
    impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for Lines {
        fn on_event(&self, event: &tracing::Event<'_>, _: Context<'_, S>) {
            if !event.metadata().target().ends_with("slow_work") {
                return;
            }
            let mut fields = Fields(format!("{} ", event.metadata().level()));
            event.record(&mut fields);
            self.0.lock().unwrap().push(fields.0.trim_end().to_owned());
        }
    }

    #[test]
    fn only_slow_work_is_named_and_without_what_was_asked() {
        let lines = Lines::default();
        let _default =
            tracing::subscriber::set_default(tracing_subscriber::registry().with(lines.clone()));
        for (name, took, waited) in [
            ("managementAgent.sessionStatus", 1000, None),
            ("managementAgent.sessionStatus", 1001, None),
            ("agentQuota.list", 5000, Some(70)),
            ("token=secret value", 2000, None),
        ] {
            let work = match waited {
                None => SlowWork::watch(name),
                Some(waited) => SlowWork::watch_background(name, waited),
            };
            work.report(Duration::from_millis(took));
        }
        assert_eq!(
            *lines.0.lock().unwrap(),
            [
                "WARN message=slow request held up the host request=managementAgent.sessionStatus took_ms=1001",
                "INFO message=slow background request request=agentQuota.list took_ms=5000 waited_ms=70",
                "WARN message=slow request held up the host request=unrecognized took_ms=2000",
            ]
        );
    }
}
