//! Compact minute snapshots of live process resources and backup outcomes.
use super::super::super::{
    backup_health,
    resource_health::{Alert, Snapshot},
};
use anyhow::ensure;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const RULES: [&str; 5] = [
    "processCpuPercent",
    "processResidentBytes",
    "databaseFreeBytes",
    "backupFreeBytes",
    "diagnosticsFreeBytes",
];
const MAX_THRESHOLDS: [u64; 5] = [100_000, 1 << 40, 1 << 40, 1 << 40, 1 << 40];

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Resources {
    values: [Option<u64>; 5],
    thresholds: [u64; 5],
    states: [Alert; 5],
}

impl From<Snapshot> for Resources {
    fn from(value: Snapshot) -> Self {
        let metrics = value.metrics();
        Self {
            values: metrics.map(|metric| metric.value),
            thresholds: metrics.map(|metric| metric.threshold),
            states: metrics.map(|metric| metric.alert),
        }
    }
}

impl Resources {
    fn validate(&self) -> anyhow::Result<()> {
        for (i, maximum) in MAX_THRESHOLDS.into_iter().enumerate() {
            let threshold = self.thresholds[i];
            let value = self.values[i];
            let qualifies = value.is_some_and(|value| {
                if i < 2 {
                    value >= threshold
                } else {
                    value <= threshold
                }
            });
            ensure!(
                threshold <= maximum,
                "invalid historical resource threshold"
            );
            ensure!(
                match self.states[i] {
                    Alert::Disabled => threshold == 0,
                    Alert::Unknown => threshold > 0 && value.is_none(),
                    Alert::Normal => threshold > 0 && value.is_some() && !qualifies,
                    Alert::Pending | Alert::Active => threshold > 0 && qualifies,
                },
                "inconsistent historical resource alert"
            );
        }
        Ok(())
    }

    fn report(self) -> Value {
        json!({
            "cpuPercent":self.values[0], "residentBytes":self.values[1],
            "databaseFreeBytes":self.values[2], "backupFreeBytes":self.values[3],
            "diagnosticsFreeBytes":self.values[4],
        })
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Backup {
    successful_checks: u64,
    failed_checks: u64,
    consecutive_failures: u64,
    failure_alert: bool,
}

impl From<backup_health::Snapshot> for Backup {
    fn from(value: backup_health::Snapshot) -> Self {
        Self {
            successful_checks: value.successful_checks,
            failed_checks: value.failed_checks,
            consecutive_failures: value.consecutive_failures,
            failure_alert: value.failure_alert,
        }
    }
}

impl Backup {
    fn validate(&self) -> anyhow::Result<()> {
        ensure!(
            self.consecutive_failures <= self.failed_checks
                && self.failure_alert == (self.consecutive_failures > 0)
                && (self.failed_checks == 0 || self.successful_checks > 0 || self.failure_alert),
            "inconsistent historical backup outcome"
        );
        Ok(())
    }

    fn state(self) -> &'static str {
        if self.failure_alert {
            "active"
        } else if self.successful_checks > 0 {
            "normal"
        } else {
            "unknown"
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct HealthPoint {
    resources: Option<Resources>,
    backup: Option<Backup>,
}

impl HealthPoint {
    pub(super) fn new(
        resources: Option<Snapshot>,
        backup: Option<backup_health::Snapshot>,
    ) -> Option<Self> {
        (resources.is_some() || backup.is_some()).then(|| Self {
            resources: resources.map(Resources::from),
            backup: backup.map(Backup::from),
        })
    }

    pub(super) fn validate(&self) -> anyhow::Result<()> {
        ensure!(
            self.resources.is_some() || self.backup.is_some(),
            "empty historical health point"
        );
        if let Some(resources) = self.resources {
            resources.validate()?;
        }
        if let Some(backup) = self.backup {
            backup.validate()?;
        }
        Ok(())
    }

    pub(super) fn resources(self) -> Option<Value> {
        self.resources.map(Resources::report)
    }
    pub(super) fn backup(self) -> Option<Value> {
        self.backup.map(|backup| json!(backup))
    }

    // These are snapshots of the five-second live alert states, never a
    // second minute-based threshold detector.
    pub(super) fn rules(point: Option<Self>) -> Vec<Value> {
        let resources = point.and_then(|point| point.resources);
        let mut rules: Vec<_> = RULES
            .iter()
            .enumerate()
            .map(|(i, rule)| {
                json!({"rule":rule,"threshold":resources.map(|r|r.thresholds[i]),
                "state":resources.map(|r|r.states[i]).unwrap_or(Alert::Unknown)})
            })
            .collect();
        let backup = point.and_then(|point| point.backup);
        rules.push(json!({"rule":"backupCheckFailure","threshold":backup.map(|_|1),"state":backup.map(Backup::state).unwrap_or("unknown")}));
        rules
    }
}
