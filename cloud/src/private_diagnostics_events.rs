//! Bounded operator-local alert transitions, stored with the history snapshot.
use anyhow::ensure;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::VecDeque;

pub(super) const LIMIT: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Rule {
    SocketUtilizationPercent,
    QueueUtilizationPercent,
    RejectedPerMinute,
    WriteFailuresPerMinute,
    RenewalFailuresPerMinute,
}

impl Rule {
    fn parse(value: &Value) -> Option<Self> {
        serde_json::from_value(value.clone()).ok()
    }

    fn maximum(self) -> u64 {
        match self {
            Self::SocketUtilizationPercent | Self::QueueUtilizationPercent => 100,
            _ => 1_000_000,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Kind {
    Activated,
    Cleared,
    Interrupted,
    ConfigurationChanged,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Event {
    observed_at: i64,
    rule: Rule,
    kind: Kind,
    threshold: u64,
}

pub(super) fn validate(events: &VecDeque<Event>, latest: Option<i64>) -> anyhow::Result<()> {
    ensure!(events.len() <= LIMIT, "invalid alert event retention");
    let mut previous = 0;
    for event in events {
        ensure!(
            event.observed_at >= previous
                && latest.is_some_and(|latest| event.observed_at <= latest)
                && event.threshold > 0
                && event.threshold <= event.rule.maximum(),
            "invalid alert event"
        );
        previous = event.observed_at;
    }
    Ok(())
}

pub(super) fn record(
    events: &mut VecDeque<Event>,
    now: i64,
    before: &[Value],
    after: &[Value],
    policy_changed: bool,
) {
    for current in after {
        let Some(rule) = Rule::parse(&current["rule"]) else {
            continue;
        };
        let Some(threshold) = current["threshold"].as_u64() else {
            continue;
        };
        let previous = before
            .iter()
            .find(|item| Rule::parse(&item["rule"]) == Some(rule));
        let previous_active = previous.is_some_and(|item| item["state"] == "active");
        let current_active = current["state"] == "active";
        let mut push = |kind, threshold| {
            events.push_back(Event {
                observed_at: now,
                rule,
                kind,
                threshold,
            });
            while events.len() > LIMIT {
                events.pop_front();
            }
        };
        // A restart, missing observation or new policy ends the old streak;
        // it is not evidence that the underlying problem recovered.
        if previous_active && (policy_changed || !current_active) {
            let old_threshold = previous
                .and_then(|item| item["threshold"].as_u64())
                .unwrap_or(threshold);
            let kind = if policy_changed {
                Kind::ConfigurationChanged
            } else if current["state"] == "normal" {
                Kind::Cleared
            } else {
                Kind::Interrupted
            };
            push(kind, old_threshold);
        }
        if current_active && (!previous_active || policy_changed) {
            push(Kind::Activated, threshold);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn events_are_bounded_and_only_record_transitions() {
        let normal =
            vec![json!({"rule":"socketUtilizationPercent","threshold":80,"state":"normal"})];
        let active =
            vec![json!({"rule":"socketUtilizationPercent","threshold":80,"state":"active"})];
        let mut events = VecDeque::new();
        for n in 1..=400 {
            record(&mut events, n * 2, &normal, &active, false);
            record(&mut events, n * 2, &active, &active, false);
            record(&mut events, n * 2 + 1, &active, &normal, false);
        }
        assert_eq!(events.len(), LIMIT);
        assert_eq!(events.back().unwrap().kind, Kind::Cleared);
        assert_eq!(events.back().unwrap().observed_at, 801);
        assert!(validate(&events, Some(801)).is_ok());
        assert!(validate(&events, Some(800)).is_err());
    }
}
