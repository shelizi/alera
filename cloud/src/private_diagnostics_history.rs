//! Bounded local minute samples; never persist identities or payloads.
use super::{private_directory, read_record, regular_file, Record, Scope, Writer, MAX_AGE, RECORD};
use crate::mcp_websocket::RelayObservation;
use anyhow::{ensure, Context};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    fs::{self, File},
    io::{ErrorKind, Read, Write},
    path::Path,
    time::Duration,
};
use uuid::Uuid;

#[path = "private_diagnostics_events.rs"]
mod events;
#[path = "private_diagnostics_health_history.rs"]
mod health;

const FILE: &str = "history.json";
pub(super) const SAMPLE_INTERVAL: Duration = Duration::from_secs(60);
const MAX_SAMPLES: usize = 1440;
const MAX_BYTES: u64 = 2 * 1024 * 1024;
const MAX_GAP: i64 = 120;
const MIN_GAP: i64 = 30;
const CONSECUTIVE: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Policy {
    keep_samples: usize,
    socket_percent: u64,
    queue_percent: u64,
    rejected_per_minute: u64,
    write_failures_per_minute: u64,
    renewal_failures_per_minute: u64,
}

impl Policy {
    pub(super) fn from_env() -> anyhow::Result<Option<Self>> {
        fn number(name: &str, default: u64, max: u64) -> anyhow::Result<u64> {
            let value = match super::super::optional_value(name)? {
                None => default,
                Some(value) => value
                    .parse::<u64>()
                    .with_context(|| format!("invalid {name}"))?,
            };
            ensure!(value <= max, "invalid {name} (maximum {max})");
            Ok(value)
        }
        let keep = number("ALERA_PRIVATE_HISTORY_SAMPLES", 0, MAX_SAMPLES as u64)? as usize;
        if keep == 0 {
            return Ok(None);
        }
        let policy = Self {
            keep_samples: keep,
            socket_percent: number("ALERA_PRIVATE_ALERT_SOCKET_PERCENT", 80, 100)?,
            queue_percent: number("ALERA_PRIVATE_ALERT_QUEUE_PERCENT", 80, 100)?,
            rejected_per_minute: number("ALERA_PRIVATE_ALERT_REJECTED_PER_MINUTE", 10, 1_000_000)?,
            write_failures_per_minute: number(
                "ALERA_PRIVATE_ALERT_WRITE_FAILURES_PER_MINUTE",
                3,
                1_000_000,
            )?,
            renewal_failures_per_minute: number(
                "ALERA_PRIVATE_ALERT_RENEWAL_FAILURES_PER_MINUTE",
                3,
                1_000_000,
            )?,
        };
        policy.validate()?;
        Ok(Some(policy))
    }

    fn validate(&self) -> anyhow::Result<()> {
        ensure!(
            (4..=MAX_SAMPLES).contains(&self.keep_samples),
            "history retention must be 0 or 4..=1440 samples"
        );
        ensure!(
            self.socket_percent <= 100 && self.queue_percent <= 100,
            "invalid utilization threshold"
        );
        ensure!(
            [
                self.rejected_per_minute,
                self.write_failures_per_minute,
                self.renewal_failures_per_minute
            ]
            .into_iter()
            .all(|value| value <= 1_000_000),
            "invalid failure threshold"
        );
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Counters {
    uptime_millis: u64,
    admitted: u64,
    rejected: u64,
    received_bytes: u64,
    sent_bytes: u64,
    write_failures: u64,
    renewal_failures: u64,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Point {
    observed_at: i64,
    instance_id: Uuid,
    runtimes: usize,
    mobiles: usize,
    ready_mobiles: usize,
    socket_slots: usize,
    socket_limit: usize,
    queue_bytes: usize,
    queue_limit: usize,
    counters: Option<Counters>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    health: Option<health::HealthPoint>,
}

impl Point {
    fn new(now: i64, instance_id: Uuid, observation: RelayObservation) -> Self {
        let peers = observation.peers;
        Self {
            observed_at: now,
            instance_id,
            runtimes: peers.runtimes,
            mobiles: peers.mobiles,
            ready_mobiles: peers.ready_mobiles,
            socket_slots: observation.occupied_socket_slots,
            socket_limit: observation.socket_limit,
            queue_bytes: peers.charged_bytes,
            queue_limit: peers.byte_limit,
            counters: observation.transport.map(|sample| {
                let totals = sample.totals;
                Counters {
                    uptime_millis: sample.uptime_millis,
                    admitted: totals.admitted(),
                    rejected: totals.rejected(),
                    received_bytes: totals.received_binary_bytes,
                    sent_bytes: totals.sent_binary_bytes,
                    write_failures: totals.write_timeouts.saturating_add(totals.write_errors),
                    renewal_failures: totals.renewal_failed,
                }
            }),
            health: None,
        }
    }

    fn validate(&self) -> anyhow::Result<()> {
        ensure!(
            !self.instance_id.is_nil()
                && self.observed_at >= 0
                && self.socket_limit > 0
                && self.socket_slots <= self.socket_limit
                && self.runtimes.saturating_add(self.mobiles) <= self.socket_slots
                && self.ready_mobiles <= self.mobiles
                && self.queue_limit > 0
                && self.queue_bytes <= self.queue_limit,
            "invalid historical sample"
        );
        if let Some(health) = self.health {
            health.validate()?;
        }
        Ok(())
    }

    fn contiguous(&self, prior: &Self) -> bool {
        self.instance_id == prior.instance_id
            && (MIN_GAP..=MAX_GAP).contains(&self.observed_at.saturating_sub(prior.observed_at))
    }

    fn delta(&self, prior: &Self) -> Option<Delta> {
        if !self.contiguous(prior) {
            return None;
        }
        let a = self.counters?;
        let b = prior.counters?;
        let elapsed_millis = a.uptime_millis.checked_sub(b.uptime_millis)?;
        if !(MIN_GAP as u64 * 1000..=MAX_GAP as u64 * 1000).contains(&elapsed_millis) {
            return None;
        }
        Some(Delta {
            elapsed_millis,
            admitted: a.admitted.checked_sub(b.admitted)?,
            rejected: a.rejected.checked_sub(b.rejected)?,
            received_bytes: a.received_bytes.checked_sub(b.received_bytes)?,
            sent_bytes: a.sent_bytes.checked_sub(b.sent_bytes)?,
            write_failures: a.write_failures.checked_sub(b.write_failures)?,
            renewal_failures: a.renewal_failures.checked_sub(b.renewal_failures)?,
        })
    }

    fn report(&self, prior: Option<&Self>) -> Value {
        let delta = prior.and_then(|prior| self.delta(prior));
        json!({
            "observedAt":self.observed_at,
            "continuous":prior.is_some_and(|prior| self.contiguous(prior)),
            "runtimes":self.runtimes, "mobiles":self.mobiles, "readyMobiles":self.ready_mobiles,
            "socketSlots":self.socket_slots,"socketLimit":self.socket_limit,
            "socketPercent":percent(self.socket_slots,self.socket_limit),
            "queueBytes":self.queue_bytes,"queueLimit":self.queue_limit,
            "queuePercent":percent(self.queue_bytes,self.queue_limit),
            "interval":delta.map(|d| d.report()),
            "resources":self.health.and_then(health::HealthPoint::resources),
            "backupScheduler":self.health.and_then(health::HealthPoint::backup),
        })
    }
}

fn percent(value: usize, limit: usize) -> f64 {
    value as f64 * 100.0 / limit as f64
}

#[derive(Clone, Copy)]
struct Delta {
    elapsed_millis: u64,
    admitted: u64,
    rejected: u64,
    received_bytes: u64,
    sent_bytes: u64,
    write_failures: u64,
    renewal_failures: u64,
}

impl Delta {
    fn rate(self, value: u64, scale: u64) -> f64 {
        value as f64 * scale as f64 / self.elapsed_millis as f64
    }
    fn report(self) -> Value {
        let completed = u128::from(self.admitted) + u128::from(self.rejected);
        json!({
            "sampleMillis":self.elapsed_millis,
            "admitted":self.admitted, "rejected":self.rejected,
            "admissionSuccessPercent":(completed > 0).then(|| self.admitted as f64 * 100.0 / completed as f64),
            "receivedBytesPerSecond":self.rate(self.received_bytes,1000),
            "sentBytesPerSecond":self.rate(self.sent_bytes,1000),
            "rejectedPerMinute":self.rate(self.rejected,60000),
            "writeFailuresPerMinute":self.rate(self.write_failures,60000),
            "renewalFailuresPerMinute":self.rate(self.renewal_failures,60000),
        })
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct History {
    version: u32,
    scope: Scope,
    policy: Policy,
    points: VecDeque<Point>,
    #[serde(default, skip_serializing_if = "VecDeque::is_empty")]
    events: VecDeque<events::Event>,
    #[serde(default)]
    alert_epoch: i64,
}

fn load(path: &Path) -> anyhow::Result<History> {
    regular_file(path)?;
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= MAX_BYTES,
        "history file exceeds size limit"
    );
    let history: History = serde_json::from_slice(&bytes)?;
    ensure!(
        history.version == 1 && history.points.len() <= history.policy.keep_samples,
        "invalid history version or retention"
    );
    history.policy.validate()?;
    let mut previous = None;
    for point in &history.points {
        point.validate()?;
        ensure!(
            previous.is_none_or(|at| point.observed_at > at),
            "history timestamps not increasing"
        );
        previous = Some(point.observed_at);
    }
    ensure!(
        history.alert_epoch >= 0 && history.alert_epoch <= previous.unwrap_or(0),
        "invalid alert policy epoch"
    );
    events::validate(&history.events, previous)?;
    Ok(history)
}

#[cfg(test)]
pub(super) fn publish(
    writer: &Writer,
    policy: Policy,
    now: i64,
    relay: RelayObservation,
) -> anyhow::Result<()> {
    publish_with_health(writer, policy, now, relay, None, None)
}

pub(super) fn publish_with_health(
    writer: &Writer,
    policy: Policy,
    now: i64,
    relay: RelayObservation,
    resources: Option<super::resource_health::Snapshot>,
    backup: Option<super::backup_health::Snapshot>,
) -> anyhow::Result<()> {
    private_directory(&writer.managed)?;
    policy.validate()?;
    let path = writer.managed.join(FILE);
    let mut history = match fs::symlink_metadata(&path) {
        Ok(_) => load(&path)?,
        Err(error) if error.kind() == ErrorKind::NotFound => History {
            version: 1,
            scope: writer.scope.clone(),
            policy,
            points: VecDeque::new(),
            events: VecDeque::new(),
            alert_epoch: 0,
        },
        Err(error) => return Err(error.into()),
    };
    ensure!(
        history.scope == writer.scope,
        "history belongs to another configuration"
    );
    let mut point = Point::new(now, writer.instance_id, relay);
    point.health = health::HealthPoint::new(resources, backup);
    point.validate()?;
    // Never create backwards or duplicated wall-clock samples. A clock step
    // leaves a gap until the next valid sample; rates always use monotonic time.
    ensure!(
        history
            .points
            .back()
            .is_none_or(|prior| point.observed_at > prior.observed_at),
        "history clock not increasing"
    );
    let before = alerts(&history, true);
    let previous = history.points.back().copied();
    let policy_changed = history.policy != policy;
    if policy_changed {
        history.alert_epoch = now;
    }
    history.policy = policy;
    history.points.push_back(point);
    while history.points.len() > policy.keep_samples {
        history.points.pop_front();
    }
    let after = alerts(&history, true);
    events::record(&mut history.events, now, &before, &after, policy_changed);
    events::record_health(
        &mut history.events,
        now,
        &health::HealthPoint::rules(previous.and_then(|point| point.health)),
        &health::HealthPoint::rules(point.health),
        previous.is_some_and(|prior| point.contiguous(&prior)),
    );
    let bytes = serde_json::to_vec(&history)?;
    ensure!(
        bytes.len() as u64 <= MAX_BYTES,
        "history exceeds size limit"
    );
    let mut temporary = tempfile::Builder::new()
        .prefix(".history-")
        .tempfile_in(&writer.managed)?;
    temporary.write_all(&bytes)?;
    temporary.as_file().sync_all()?;
    temporary
        .persist(path)
        .context("publish diagnostics history")?;
    Ok(())
}

fn alert(
    name: &str,
    threshold: u64,
    fresh: bool,
    samples: impl Iterator<Item = Option<bool>>,
) -> Value {
    let samples: Vec<_> = samples.take(CONSECUTIVE).collect();
    let state = if threshold == 0 {
        "disabled"
    } else if !fresh {
        "unknown"
    } else if samples.len() != CONSECUTIVE || samples.iter().any(Option::is_none) {
        "insufficientData"
    } else if samples.iter().all(|value| *value == Some(true)) {
        "active"
    } else {
        "normal"
    };
    json!({"rule":name,"threshold":threshold,"consecutiveSamples":CONSECUTIVE,"state":state})
}

fn alerts(history: &History, fresh: bool) -> Vec<Value> {
    let p = history.policy;
    // A gap or process restart ends the current streak for all rules.
    let mut latest = Vec::new();
    for point in history.points.iter().rev().take(CONSECUTIVE + 1) {
        if point.observed_at < history.alert_epoch {
            break;
        }
        if latest
            .last()
            .is_some_and(|newer: &&Point| !newer.contiguous(point))
        {
            break;
        }
        latest.push(point);
    }
    let gauge = |name, threshold, value: fn(&Point) -> f64| {
        alert(
            name,
            threshold,
            fresh,
            latest
                .iter()
                .map(|point| Some(value(point) >= threshold as f64)),
        )
    };
    let failure = |name, threshold, value: fn(Delta) -> u64| {
        alert(
            name,
            threshold,
            fresh,
            latest.windows(2).map(|pair| {
                let d = pair[0].delta(pair[1])?;
                Some(
                    u128::from(value(d)) * 60000
                        >= u128::from(threshold) * u128::from(d.elapsed_millis),
                )
            }),
        )
    };
    vec![
        gauge("socketUtilizationPercent", p.socket_percent, |p| {
            percent(p.socket_slots, p.socket_limit)
        }),
        gauge("queueUtilizationPercent", p.queue_percent, |p| {
            percent(p.queue_bytes, p.queue_limit)
        }),
        failure("rejectedPerMinute", p.rejected_per_minute, |d| d.rejected),
        failure("writeFailuresPerMinute", p.write_failures_per_minute, |d| {
            d.write_failures
        }),
        failure(
            "renewalFailuresPerMinute",
            p.renewal_failures_per_minute,
            |d| d.renewal_failures,
        ),
    ]
}

fn empty(state: &str) -> Value {
    json!({"state":state,"sampleIntervalSeconds":SAMPLE_INTERVAL.as_secs(),"samples":[],"alerts":[],"alertEvents":[],"alertEventLimit":events::LIMIT})
}

pub(super) fn read(managed: &Path, scope: &Scope, now: i64) -> anyhow::Result<Value> {
    let path = managed.join(FILE);
    match fs::symlink_metadata(&path) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(empty("unavailable")),
        Err(error) => return Err(error.into()),
        Ok(_) => private_directory(managed)?,
    }
    let history = load(&path)?;
    if history.scope != *scope {
        return Ok(empty("scopeMismatch"));
    }
    // Retained samples remain readable when stopped, but alerts can only be
    // active for a current, fresh, same-instance live observation.
    let live = read_record(&managed.join(RECORD)).ok();
    let fresh = history.points.back().is_some_and(|point| {
        (0..=MAX_GAP).contains(&now.saturating_sub(point.observed_at))
            && live.as_ref().is_some_and(|record: &Record| {
                record.scope == *scope
                    && record.running
                    && record.relay.is_some()
                    && record.instance_id == point.instance_id
                    && (0..=MAX_AGE).contains(&now.saturating_sub(record.observed_at))
            })
    });
    let mut previous = None;
    let samples: Vec<_> = history
        .points
        .iter()
        .map(|point| {
            let value = point.report(previous);
            previous = Some(point);
            value
        })
        .collect();
    Ok(json!({
        "state":if fresh {"fresh"} else {"stale"},
        "sampleIntervalSeconds":SAMPLE_INTERVAL.as_secs(),
        "retentionSamples":history.policy.keep_samples,
        "lastSampleAt":history.points.back().map(|point|point.observed_at),
        "alerts":alerts(&history,fresh),
        "alertEvents":history.events.iter().rev().collect::<Vec<_>>(),
        "alertEventLimit":events::LIMIT,
        "samples":samples,
    }))
}

pub(super) fn unavailable(state: &str) -> Value {
    empty(state)
}

#[cfg(test)]
#[path = "private_diagnostics_history_tests.rs"]
mod tests;
