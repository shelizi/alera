//! When a conversation is asked, from what is known about its prompt cache.
use super::agent_cache_reading::CacheReading;
use alera_core::runtime::WarmthInForce;
use chrono::{DateTime, Duration, Utc};

/// A cache that ends sooner would need a request every few minutes.
const SHORTEST: i64 = 600;
const BEFORE_THE_END: Duration = Duration::minutes(2);
/// Where only the setting of the user says when, that moment is the due time
/// itself. A computer that slept through it asks no more.
const GRACE: Duration = Duration::minutes(2);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Plan {
    pub expires_at: DateTime<Utc>,
    pub basis: &'static str,
    /// When to ask, and from when on it is too late. None when never.
    pub ask: Option<(DateTime<Utc>, DateTime<Utc>)>,
}

/// `seen` is the last sign of a request where no record tells it.
pub(super) fn plan(
    reading: Option<&CacheReading>,
    seen: Option<DateTime<Utc>>,
    choice: WarmthInForce,
) -> Option<Plan> {
    let last = reading.and_then(|reading| reading.last_request);
    let minutes = choice.minutes.filter(|_| choice.enabled);
    let known = reading
        .and_then(|reading| Some((reading.expires_at?, reading.ttl_seconds?, reading.reported)));
    if let (Some((end, seconds, reported)), Some(last)) = (known, last) {
        let due = minutes.filter(|_| seconds >= SHORTEST).map(|minutes| {
            let due = last + Duration::minutes(minutes);
            (due.min(end - BEFORE_THE_END), end)
        });
        return Some(Plan {
            expires_at: end,
            basis: if reported { "reported" } else { "estimated" },
            ask: due,
        });
    }
    // A default is made for a known time, so it does not count here.
    let minutes = minutes.filter(|_| choice.entered)?;
    let end = last.or(seen)? + Duration::minutes(minutes);
    Some(Plan {
        expires_at: end,
        basis: "configured",
        ask: Some((end, end + GRACE)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use alera_core::runtime::{AgentWarmth, KeepWarmSettings};

    fn at(minute: i64) -> DateTime<Utc> {
        DateTime::<Utc>::from(std::time::UNIX_EPOCH) + Duration::minutes(minute)
    }

    fn reading(ttl: Option<i64>) -> CacheReading {
        CacheReading {
            last_request: Some(at(0)),
            expires_at: ttl.map(|ttl| at(0) + Duration::seconds(ttl)),
            ttl_seconds: ttl,
            ..CacheReading::default()
        }
    }

    fn choice(agent: &str, enabled: Option<bool>, minutes: Option<i64>) -> WarmthInForce {
        let mut settings = KeepWarmSettings::default();
        let chosen = AgentWarmth { enabled, minutes };
        settings.agents.insert(agent.into(), chosen);
        settings.of(agent)
    }

    #[test]
    fn it_asks_before_the_end_that_is_known() {
        for (agent, ttl, minutes, due) in [
            ("claude", 3600, None, Some(50)),
            ("codex", 1800, None, Some(25)),
            ("copilot", 1800, None, Some(25)),
            ("claude", 3600, Some(30), Some(30)),
            // Never later than two minutes before the end.
            ("claude", 3600, Some(200), Some(58)),
            ("claude", 1800, None, Some(28)),
            ("claude", 300, None, None),
            ("claude", 300, Some(3), None),
            ("grok", 3600, None, None),
        ] {
            let reading = reading(Some(ttl));
            let plan = plan(Some(&reading), None, choice(agent, None, minutes)).unwrap();
            assert_eq!(plan.expires_at, at(ttl / 60));
            let expected = due.map(|due| (at(due), at(ttl / 60)));
            assert_eq!(plan.ask, expected, "{agent} {ttl} {minutes:?}");
        }
    }

    #[test]
    fn an_unknown_end_needs_the_minutes_of_the_user() {
        let blank = reading(None);
        assert_eq!(plan(Some(&blank), None, choice("claude", None, None)), None);
        assert_eq!(plan(None, Some(at(0)), choice("grok", None, None)), None);
        assert_eq!(
            plan(None, Some(at(0)), choice("grok", None, Some(20))),
            None
        );
        // Switched on, but nobody said how often.
        assert_eq!(
            plan(None, Some(at(0)), choice("grok", Some(true), None)),
            None
        );
        let on = choice("grok", Some(true), Some(20));
        assert_eq!(plan(None, None, on), None);
        let plan = plan(None, Some(at(1)), on).unwrap();
        assert_eq!((plan.expires_at, plan.basis), (at(21), "configured"));
        assert_eq!(plan.ask, Some((at(21), at(23))));
    }
}
