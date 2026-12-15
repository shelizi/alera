//! Allowlisted private server settings. Running services retain their startup snapshot.
use anyhow::{ensure, Context};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::OnceLock,
};
use uuid::Uuid;

pub(super) const STATE_DIR: &str = "ALERA_WEB_ADMIN_STATE_DIR";
const FILE: &str = "settings.json";
pub(super) const SPECS: &[(&str, u64, u64, u64)] = &[
    (
        "ALERA_PRIVATE_TCP_LIMIT",
        crate::private_listener::TCP_LIMIT as u64,
        16,
        512,
    ),
    ("ALERA_PRIVATE_SOCKET_LIMIT", 64, 1, 256),
    ("ALERA_PRIVATE_IDLE_SECONDS", 40, 40, 300),
    ("ALERA_PRIVATE_ACCESS_TOKEN_SECONDS", 900, 60, 900),
    ("ALERA_PRIVATE_HISTORY_SAMPLES", 0, 0, 1440),
    ("ALERA_PRIVATE_ALERT_SOCKET_PERCENT", 80, 0, 100),
    ("ALERA_PRIVATE_ALERT_QUEUE_PERCENT", 80, 0, 100),
    ("ALERA_PRIVATE_ALERT_REJECTED_PER_MINUTE", 10, 0, 1000000),
    (
        "ALERA_PRIVATE_ALERT_WRITE_FAILURES_PER_MINUTE",
        3,
        0,
        1000000,
    ),
    (
        "ALERA_PRIVATE_ALERT_RENEWAL_FAILURES_PER_MINUTE",
        3,
        0,
        1000000,
    ),
    ("ALERA_PRIVATE_ALERT_CPU_PERCENT", 200, 0, 100000),
    ("ALERA_PRIVATE_ALERT_RESIDENT_MIB", 512, 0, 1048576),
    ("ALERA_PRIVATE_ALERT_DISK_FREE_MIB", 512, 0, 1048576),
    ("ALERA_SQLITE_BACKUP_ENABLED", 1, 0, 1),
    ("ALERA_SQLITE_BACKUP_INTERVAL_HOURS", 24, 1, 168),
    ("ALERA_SQLITE_BACKUP_MAX_AGE_DAYS", 30, 1, 3650),
    ("ALERA_SQLITE_BACKUP_KEEP", 7, 1, 365),
    ("ALERA_SQLITE_BACKUP_MAX_MIB", 2048, 1, 1048576),
    ("ALERA_POSTGRES_BACKUP_ENABLED", 1, 0, 1),
    ("ALERA_POSTGRES_BACKUP_INTERVAL_HOURS", 24, 1, 168),
    ("ALERA_POSTGRES_BACKUP_MAX_AGE_DAYS", 30, 1, 3650),
    ("ALERA_POSTGRES_BACKUP_KEEP", 7, 1, 365),
    ("ALERA_POSTGRES_BACKUP_MAX_MIB", 2048, 1, 1048576),
];
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Settings {
    pub(super) revision: Option<Uuid>,
    pub(super) values: BTreeMap<String, u64>,
}
static STARTUP: OnceLock<Settings> = OnceLock::new();

pub(super) fn root() -> anyhow::Result<Option<PathBuf>> {
    let Some(value) = std::env::var_os(STATE_DIR) else {
        return Ok(None);
    };
    let path = PathBuf::from(value);
    ensure!(
        path.is_absolute(),
        "Web Admin state directory must be absolute"
    );
    super::live_diagnostics::private_directory(&path)?;
    Ok(Some(fs::canonicalize(path)?))
}
pub(super) fn validate(values: &BTreeMap<String, u64>) -> anyhow::Result<()> {
    for (key, value) in values {
        let (_, _, min, max) = SPECS
            .iter()
            .find(|(name, _, _, _)| *name == key)
            .context("unsupported private setting")?;
        ensure!((*min..=*max).contains(value), "setting out of range");
        ensure!(
            key != "ALERA_PRIVATE_HISTORY_SAMPLES" || *value == 0 || *value >= 4,
            "history requires 0 or at least 4 samples"
        );
    }
    Ok(())
}
pub(super) fn read(dir: &Path) -> anyhow::Result<Settings> {
    let path = dir.join(FILE);
    match fs::symlink_metadata(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Settings::default()),
        Err(e) => return Err(e.into()),
        Ok(_) => super::live_diagnostics::regular_file(&path)?,
    }
    let mut bytes = Vec::new();
    fs::File::open(path)?.take(16385).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 16384, "settings file too large");
    let settings: Settings = serde_json::from_slice(&bytes)?;
    ensure!(
        settings.revision.is_some_and(|r| !r.is_nil()),
        "invalid settings revision"
    );
    validate(&settings.values)?;
    effective(&settings)?;
    Ok(settings)
}
pub(super) fn effective(settings: &Settings) -> anyhow::Result<BTreeMap<String, u64>> {
    let mut values = BTreeMap::new();
    for (name, default, _, _) in SPECS {
        let value = if let Some(value) = settings.values.get(*name) {
            *value
        } else {
            match std::env::var(name) {
                Ok(v) if !v.is_empty() => v
                    .parse::<u64>()
                    .context("invalid numeric private setting")?,
                Ok(_) | Err(std::env::VarError::NotPresent) => *default,
                Err(e) => return Err(e.into()),
            }
        };
        values.insert((*name).to_owned(), value);
    }
    validate(&values)?;
    ensure!(
        values["ALERA_PRIVATE_SOCKET_LIMIT"] <= values["ALERA_PRIVATE_TCP_LIMIT"],
        "socket limit exceeds TCP limit"
    );
    Ok(values)
}
pub(super) fn startup() -> anyhow::Result<()> {
    let config = root()?
        .map(|dir| read(&dir))
        .transpose()?
        .unwrap_or_default();
    effective(&config)?;
    let _ = STARTUP.set(config);
    Ok(())
}
pub(super) fn startup_value(name: &str) -> Option<String> {
    STARTUP.get()?.values.get(name).map(u64::to_string)
}
pub(super) fn active() -> anyhow::Result<BTreeMap<String, u64>> {
    effective(STARTUP.get().unwrap_or(&Settings::default()))
}
pub(super) fn number(name: &str) -> anyhow::Result<u64> {
    active()?
        .get(name)
        .copied()
        .context("unknown private setting")
}
pub(super) fn save(
    dir: &Path,
    expected: Option<Uuid>,
    values: BTreeMap<String, u64>,
) -> anyhow::Result<Settings> {
    let old = read(dir)?;
    ensure!(old.revision == expected, "settings changed; refresh first");
    validate(&values)?;
    let config = Settings {
        revision: Some(Uuid::new_v4()),
        values,
    };
    effective(&config)?;
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer(&mut temp, &config)?;
    temp.write_all(b"\n")?;
    temp.as_file().sync_all()?;
    temp.persist(dir.join(FILE)).map_err(|e| e.error)?;
    #[cfg(unix)]
    fs::File::open(dir)?.sync_all()?;
    Ok(config)
}
