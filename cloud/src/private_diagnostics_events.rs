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
    ProcessCpuPercent,
    ProcessResidentBytes,
    DatabaseFreeBytes,
    BackupFreeBytes,
    DiagnosticsFreeBytes,
    BackupCheckFailure,
}

impl Rule {
    fn parse(value: &Value) -> Option<Self> {
        serde_json::from_value(value.clone()).ok()
    }

    fn maximum(self) -> u64 {
        match self {
            Self::SocketUtilizationPercent | Self::QueueUtilizationPercent => 100,
            Self::ProcessCpuPercent => 100_000,
            Self::ProcessResidentBytes
            | Self::DatabaseFreeBytes
            | Self::BackupFreeBytes
            | Self::DiagnosticsFreeBytes => 1 << 40,
            Self::BackupCheckFailure => 1,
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

// Unknown states must not clear an alert. Each rule compares its own threshold,
// independently of the Relay connection-alert policy.
pub(super) fn record_health(
    events: &mut VecDeque<Event>,
    now: i64,
    before: &[Value],
    after: &[Value],
    continuous: bool,
) {
    for (old, new) in before.iter().zip(after) {
        let old_threshold = old["threshold"].as_u64();
        let new_threshold = new["threshold"].as_u64();
        let changed = old_threshold
            .zip(new_threshold)
            .is_some_and(|(old, new)| old != new);
        let mut observed = new.clone();
        // The journal needs a numeric threshold; a missing observation retains
        // the old threshold only for closing the old episode.
        if new_threshold.is_none() {
            observed["threshold"] = serde_json::json!(old_threshold.unwrap_or(0));
        }
        if !continuous {
            let mut interrupted = observed.clone();
            interrupted["state"] = serde_json::json!("unknown");
            record(
                events,
                now,
                std::slice::from_ref(old),
                &[interrupted],
                false,
            );
            record(events, now, &[], &[observed], false);
        } else {
            record(events, now, std::slice::from_ref(old), &[observed], changed);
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
