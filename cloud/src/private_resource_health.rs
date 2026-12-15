//! Bounded process-local observations and consecutive-sample resource alerts.
use super::{database_path, optional_value};
use crate::database::DatabaseDriver;
use serde::{Deserialize, Serialize};
use std::{path::PathBuf, time::Instant};

#[path = "private_resource_platform.rs"]
mod platform;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Alert {
    Disabled,
    Unknown,
    Pending,
    Normal,
    Active,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Metric {
    pub(super) value: Option<u64>,
    pub(super) threshold: u64,
    pub(super) alert: Alert,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Snapshot {
    cpu_percent: Metric,
    resident_bytes: Metric,
    database_free_bytes: Metric,
    backup_free_bytes: Metric,
    diagnostics_free_bytes: Metric,
}

impl Snapshot {
    pub(super) fn metrics(self) -> [Metric; 5] {
        [
            self.cpu_percent,
            self.resident_bytes,
            self.database_free_bytes,
            self.backup_free_bytes,
            self.diagnostics_free_bytes,
        ]
    }
}

#[derive(Clone, Copy, Default)]
struct Streak(u8);
impl Streak {
    fn observe(&mut self, value: Option<u64>, threshold: u64, low: bool) -> Metric {
        let alert = match (value, threshold) {
            (_, 0) => {
                self.0 = 0;
                Alert::Disabled
            }
            (None, _) => {
                self.0 = 0;
                Alert::Unknown
            }
            (Some(value), threshold)
                if if low {
                    value <= threshold
                } else {
                    value >= threshold
                } =>
            {
                self.0 = self.0.saturating_add(1).min(3);
                if self.0 >= 3 {
                    Alert::Active
                } else {
                    Alert::Pending
                }
            }
            _ => {
                self.0 = 0;
                Alert::Normal
            }
        };
        Metric {
            value,
            threshold,
            alert,
        }
    }
}

#[derive(Clone, Copy)]
struct Policy {
    cpu_percent: u64,
    resident_bytes: u64,
    disk_bytes: u64,
}
impl Policy {
    fn from_env() -> anyhow::Result<Self> {
        fn number(name: &str, default: u64, maximum: u64) -> anyhow::Result<u64> {
            let value = match optional_value(name)? {
                None => default,
                Some(value) => value
                    .parse::<u64>()
                    .map_err(|_| anyhow::anyhow!("invalid {name}"))?,
            };
            anyhow::ensure!(value <= maximum, "{name} out of range");
            Ok(value)
        }
        Ok(Self {
            cpu_percent: number("ALERA_PRIVATE_ALERT_CPU_PERCENT", 200, 100_000)?,
            resident_bytes: number("ALERA_PRIVATE_ALERT_RESIDENT_MIB", 512, 1_048_576)? * 1048576,
            disk_bytes: number("ALERA_PRIVATE_ALERT_DISK_FREE_MIB", 512, 1_048_576)? * 1048576,
        })
    }
}

pub(super) struct Sampler {
    policy: Policy,
    previous_cpu: Option<(Instant, u64)>,
    last_sample: Option<Instant>,
    database_dir: Option<PathBuf>,
    backup_dir: Option<PathBuf>,
    diagnostics_dir: PathBuf,
    streaks: [Streak; 5],
}

fn cpu_percent(previous: (Instant, u64), current: (Instant, u64)) -> Option<u64> {
    let elapsed = current.0.checked_duration_since(previous.0)?.as_nanos();
    // A gap is not a continuous five-second sample. Avoid stale averages.
    if elapsed == 0 || elapsed > 15_000_000_000 {
        return None;
    }
    let cpu = current.1.checked_sub(previous.1)?;
    u64::try_from(u128::from(cpu) * 100 / elapsed).ok()
}

impl Sampler {
    pub(super) fn from_env(
        driver: DatabaseDriver,
        diagnostics_dir: PathBuf,
    ) -> anyhow::Result<Self> {
        let database_dir = if driver == DatabaseDriver::Sqlite {
            let source = std::fs::canonicalize(database_path()?)?;
            source.parent().map(|path| path.to_owned())
        } else {
            None
        };
        let backup_dir = if driver == DatabaseDriver::Sqlite {
            optional_value("ALERA_SQLITE_BACKUP_DIR")?.map(PathBuf::from)
        } else {
            optional_value("ALERA_POSTGRES_BACKUP_DIR")?.map(PathBuf::from)
        };
        Ok(Self {
            policy: Policy::from_env()?,
            previous_cpu: None,
            last_sample: None,
            database_dir,
            backup_dir,
            diagnostics_dir,
            streaks: [Streak::default(); 5],
        })
    }

    pub(super) fn sample(&mut self) -> Snapshot {
        let now = Instant::now();
        let cpu = platform::cpu_nanos().map(|cpu| (now, cpu));
        let gap = self
            .last_sample
            .is_some_and(|previous| now.saturating_duration_since(previous).as_secs() >= 15);
        self.last_sample = Some(now);
        if gap {
            self.streaks = [Streak::default(); 5];
        }
        let percent = self
            .previous_cpu
            .zip(cpu)
            .and_then(|(previous, current)| cpu_percent(previous, current));
        self.previous_cpu = cpu;
        Snapshot {
            cpu_percent: self.streaks[0].observe(percent, self.policy.cpu_percent, false),
            resident_bytes: self.streaks[1].observe(
                platform::resident_bytes(),
                self.policy.resident_bytes,
                false,
            ),
            database_free_bytes: self.streaks[2].observe(
                self.database_dir.as_deref().and_then(platform::free_bytes),
                self.policy.disk_bytes,
                true,
            ),
            backup_free_bytes: self.streaks[3].observe(
                self.backup_dir.as_deref().and_then(platform::free_bytes),
                self.policy.disk_bytes,
                true,
            ),
            diagnostics_free_bytes: self.streaks[4].observe(
                platform::free_bytes(&self.diagnostics_dir),
                self.policy.disk_bytes,
                true,
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn cpu_is_per_core_and_rejects_reset_and_gaps() {
        let now = Instant::now();
        assert_eq!(
            cpu_percent((now, 100), (now + Duration::from_secs(5), 10_000_000_100)),
            Some(200)
        );
        assert_eq!(
            cpu_percent((now, 100), (now + Duration::from_secs(5), 99)),
            None
        );
        assert_eq!(
            cpu_percent((now, 100), (now + Duration::from_secs(20), 10_000_000_100)),
            None
        );
    }

    #[test]
    fn resource_alerts_require_three_samples_and_reset_on_unknown() {
        let mut streak = Streak::default();
        for expected in [Alert::Pending, Alert::Pending, Alert::Active] {
            assert_eq!(streak.observe(Some(100), 100, false).alert, expected);
        }
        assert_eq!(streak.observe(None, 100, false).alert, Alert::Unknown);
        assert_eq!(streak.observe(Some(100), 100, false).alert, Alert::Pending);
        assert_eq!(streak.observe(Some(99), 100, false).alert, Alert::Normal);
        for expected in [Alert::Pending, Alert::Pending, Alert::Active] {
            assert_eq!(streak.observe(Some(1), 100, true).alert, expected);
        }
        assert_eq!(streak.observe(Some(101), 100, true).alert, Alert::Normal);
        assert_eq!(streak.observe(Some(1), 0, true).alert, Alert::Disabled);
    }
}
