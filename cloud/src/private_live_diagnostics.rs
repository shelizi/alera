//! Optional aggregate-only operator diagnostics over a protected local file.
//! No public or loopback HTTP administration route is added.
use super::{backup_health, resource_health};
use crate::{
    database::DatabaseDriver,
    mcp_websocket::{RelayMonitor, RelayObservation, TransportSnapshot},
};
use anyhow::{ensure, Context};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Read, Write},
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{sync::oneshot, task::JoinHandle};
use uuid::Uuid;

#[path = "private_diagnostics_history.rs"]
mod history;

const DIRECTORY: &str = "alera-live-v1";
const RECORD: &str = "live.json";
const PRESENCE: &str = "presence.json";
const LOCK: &str = "owner.lock";
const INTERVAL: Duration = Duration::from_secs(5);
const MAX_AGE: i64 = 15;
const MAX_BYTES: u64 = 8192;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Scope {
    storage: String,
    bind: SocketAddr,
    sqlite_path_digest: Option<String>,
}

impl Scope {
    fn new(
        driver: DatabaseDriver,
        bind: SocketAddr,
        sqlite: Option<&Path>,
    ) -> anyhow::Result<Self> {
        ensure!(
            bind.ip().is_loopback() && bind.port() != 0,
            "diagnostics require an explicit loopback port"
        );
        let sqlite_path_digest = match (driver, sqlite) {
            (DatabaseDriver::Sqlite, Some(path)) => {
                let path = fs::canonicalize(path)?;
                Some(hex::encode(Sha256::digest(
                    path.as_os_str().as_encoded_bytes(),
                )))
            }
            (DatabaseDriver::Postgres, None) => None,
            _ => anyhow::bail!("invalid diagnostics database scope"),
        };
        Ok(Self {
            storage: driver.as_str().into(),
            bind,
            sqlite_path_digest,
        })
    }
    fn from_env(driver: DatabaseDriver, bind: SocketAddr) -> anyhow::Result<Self> {
        let path = if driver == DatabaseDriver::Sqlite {
            Some(super::database_path()?)
        } else {
            None
        };
        Self::new(driver, bind, path.as_deref())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Presence {
    scope: Scope,
    instance_id: Uuid,
    observed_at: i64,
    keys: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Record {
    version: u32,
    scope: Scope,
    instance_id: Uuid,
    observed_at: i64,
    running: bool,
    relay: Option<RelayObservation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    server_resources: Option<resource_health::Snapshot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    backup_scheduler: Option<backup_health::Snapshot>,
}

fn ordinary(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    !metadata.file_type().is_symlink()
}

pub(super) fn private_directory(path: &Path) -> anyhow::Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    ensure!(
        ordinary(&metadata) && metadata.is_dir(),
        "invalid diagnostics directory"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        ensure!(
            metadata.permissions().mode() & 0o077 == 0,
            "diagnostics directory must be private (0700)"
        );
    }
    Ok(())
}

pub(super) fn regular_file(path: &Path) -> anyhow::Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    ensure!(
        ordinary(&metadata) && metadata.is_file(),
        "invalid diagnostics file"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        ensure!(
            metadata.permissions().mode() & 0o077 == 0,
            "diagnostics file must be private"
        );
    }
    Ok(())
}

fn read_record(path: &Path) -> anyhow::Result<Record> {
    regular_file(path)?;
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= MAX_BYTES,
        "diagnostics record too large"
    );
    let record: Record = serde_json::from_slice(&bytes)?;
    ensure!(
        record.version == 1 && !record.instance_id.is_nil() && record.observed_at >= 0,
        "invalid diagnostics record"
    );
    ensure!(
        record.running
            || (record.relay.is_none()
                && record.server_resources.is_none()
                && record.backup_scheduler.is_none()),
        "stopped diagnostics cannot contain live counts"
    );
    if let Some(relay) = record.relay {
        let peers = relay.peers;
        ensure!(
            relay.socket_limit > 0
                && relay.occupied_socket_slots <= relay.socket_limit
                && peers.runtimes.saturating_add(peers.mobiles) <= relay.occupied_socket_slots
                && peers.ready_mobiles <= peers.mobiles
                && peers.charged_bytes <= peers.byte_limit,
            "invalid diagnostics counters"
        );
        if let Some(transport) = relay.transport {
            let totals = transport.totals;
            ensure!(
                u128::from(totals.admitted()) + u128::from(totals.rejected())
                    <= u128::from(totals.upgrade_attempts)
                    && u128::from(totals.renewal_acknowledged) + u128::from(totals.renewal_failed)
                        <= u128::from(totals.renewal_attempts)
                    && transport.rate.is_none_or(|rate| rate.sample_millis > 0
                        && rate.sample_millis <= transport.uptime_millis),
                "invalid diagnostics transport counters"
            );
        }
    }
    Ok(record)
}

fn unavailable(state: &str) -> Value {
    json!({"state":state,"liveWebSocketCount":null})
}

fn read(root: &Path, scope: &Scope, now: i64) -> anyhow::Result<Value> {
    private_directory(root)?;
    let managed = root.join(DIRECTORY);
    match fs::symlink_metadata(&managed) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(unavailable("unavailable")),
        Err(error) => return Err(error.into()),
        Ok(_) => private_directory(&managed)?,
    }
    let path = managed.join(RECORD);
    match fs::symlink_metadata(&path) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(unavailable("unavailable")),
        Err(error) => return Err(error.into()),
        Ok(_) => {}
    }
    let record = read_record(&path)?;
    if record.scope != *scope {
        return Ok(unavailable("scopeMismatch"));
    }
    let age = now.saturating_sub(record.observed_at);
    if !(0..=MAX_AGE).contains(&age) {
        return Ok(unavailable("stale"));
    }
    if !record.running {
        return Ok(unavailable("stopped"));
    }
    let Some(relay) = record.relay else {
        return Ok(unavailable("unavailable"));
    };
    let transport = relay.transport.map(|sample| {
        let totals = sample.totals;
        json!({
            "uptimeMillis":sample.uptime_millis,
            "totals":totals,
            "rate":sample.rate,
            "admissionSuccessPercent":totals.admission_success_percent(),
            "renewalSuccessPercent":totals.renewal_success_percent(),
            "pendingAdmissions":totals.upgrade_attempts.saturating_sub(totals.admitted()).saturating_sub(totals.rejected()),
            "pendingRenewals":totals.renewal_attempts.saturating_sub(totals.renewal_acknowledged).saturating_sub(totals.renewal_failed),
        })
    });
    Ok(json!({
        "state":"fresh",
        "observedAt":record.observed_at,
        "ageSeconds":age,
        "liveWebSocketCount":relay.peers.runtimes + relay.peers.mobiles,
        "registeredRuntimes":relay.peers.runtimes,
        "registeredMobileConnections":relay.peers.mobiles,
        "readyMobileConnections":relay.peers.ready_mobiles,
        "occupiedSocketSlots":relay.occupied_socket_slots,
        "socketLimit":relay.socket_limit,
        "chargedQueueBytes":relay.peers.charged_bytes,
        "queueByteLimit":relay.peers.byte_limit,
        "transport":transport,
        "serverResources":record.server_resources,
        "backupScheduler":record.backup_scheduler,
    }))
}

pub(super) fn read_from_env(driver: DatabaseDriver, bind: Option<SocketAddr>, now: i64) -> Value {
    let result = (|| {
        let Some(root) = super::optional_value("ALERA_PRIVATE_DIAGNOSTICS_DIR")? else {
            return Ok(unavailable("disabled"));
        };
        let scope = Scope::from_env(driver, bind.context("invalid diagnostics bind")?)?;
        read(Path::new(&root), &scope, now)
    })();
    result.unwrap_or_else(|_: anyhow::Error| unavailable("unavailable"))
}

pub(super) fn history_from_env(driver: DatabaseDriver, now: i64) -> Value {
    let result = (|| {
        let Some(root) = super::optional_value("ALERA_PRIVATE_DIAGNOSTICS_DIR")? else {
            return Ok(history::unavailable("disabled"));
        };
        let bind = super::optional_value("ALERA_BIND")?
            .unwrap_or_else(|| "127.0.0.1:6769".into())
            .parse()?;
        let scope = Scope::from_env(driver, bind)?;
        let root = Path::new(&root);
        private_directory(root)?;
        history::read(&root.join(DIRECTORY), &scope, now)
    })();
    result.unwrap_or_else(|_: anyhow::Error| history::unavailable("unavailable"))
}

pub(super) fn presence_from_env(driver: DatabaseDriver, now: i64) -> Option<Vec<String>> {
    let read = || -> anyhow::Result<Vec<String>> {
        super::settings::root()?.context("operator presence is disabled")?;
        let root = super::optional_value("ALERA_PRIVATE_DIAGNOSTICS_DIR")?
            .context("diagnostics disabled")?;
        let bind = super::optional_value("ALERA_BIND")?
            .unwrap_or_else(|| "127.0.0.1:6769".into())
            .parse()?;
        let scope = Scope::from_env(driver, bind)?;
        let root = Path::new(&root);
        private_directory(root)?;
        let managed = root.join(DIRECTORY);
        private_directory(&managed)?;
        let record = read_record(&managed.join(RECORD))?;
        ensure!(
            record.scope == scope
                && record.running
                && record.relay.is_some()
                && (0..=MAX_AGE).contains(&now.saturating_sub(record.observed_at)),
            "presence unavailable"
        );
        let file = managed.join(PRESENCE);
        regular_file(&file)?;
        let mut bytes = Vec::new();
        File::open(file)?.take(65537).read_to_end(&mut bytes)?;
        ensure!(bytes.len() <= 65536, "presence too large");
        let presence: Presence = serde_json::from_slice(&bytes)?;
        ensure!(
            presence.scope == scope
                && presence.instance_id == record.instance_id
                && presence.observed_at == record.observed_at
                && presence.keys.len() <= 256
                && presence
                    .keys
                    .iter()
                    .all(|key| key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit())),
            "presence mismatch"
        );
        Ok(presence.keys)
    };
    read().ok()
}

pub(super) struct Writer {
    managed: PathBuf,
    scope: Scope,
    instance_id: Uuid,
    _lock: File,
    history_policy: Option<history::Policy>,
    resources: Option<Mutex<resource_health::Sampler>>,
    backup_health: Option<backup_health::Tracker>,
    presence_enabled: bool,
}

impl Writer {
    pub(super) fn from_env(
        driver: DatabaseDriver,
        bind: SocketAddr,
    ) -> anyhow::Result<Option<Self>> {
        let policy = history::Policy::from_env()?;
        let Some(root) = super::optional_value("ALERA_PRIVATE_DIAGNOSTICS_DIR")? else {
            ensure!(
                policy.is_none(),
                "history requires ALERA_PRIVATE_DIAGNOSTICS_DIR"
            );
            return Ok(None);
        };
        let mut writer = Self::new(Path::new(&root), Scope::from_env(driver, bind)?)?;
        writer.history_policy = policy;
        writer.presence_enabled = super::settings::root()?.is_some();
        writer.resources = Some(Mutex::new(resource_health::Sampler::from_env(
            driver,
            writer.managed.clone(),
        )?));
        Ok(Some(writer))
    }

    fn new(root: &Path, scope: Scope) -> anyhow::Result<Self> {
        private_directory(root)?;
        let managed = root.join(DIRECTORY);
        let builder = fs::DirBuilder::new();
        #[cfg(unix)]
        let builder = {
            use std::os::unix::fs::DirBuilderExt;
            let mut builder = builder;
            builder.mode(0o700);
            builder
        };
        match builder.create(&managed) {
            Ok(()) => {}
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error.into()),
        }
        private_directory(&managed)?;
        let path = managed.join(LOCK);
        match fs::symlink_metadata(&path) {
            Ok(_) => regular_file(&path)?,
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let lock = options.open(&path)?;
        lock.try_lock().map_err(|_| {
            anyhow::anyhow!("diagnostics directory already in use or locking unavailable")
        })?;
        // Never overwrite a manual/unrecognized file or another configured instance.
        let writer = Self {
            managed,
            scope,
            instance_id: Uuid::new_v4(),
            _lock: lock,
            history_policy: None,
            resources: None,
            backup_health: None,
            presence_enabled: false,
        };
        writer.check_destination()?;
        Ok(writer)
    }

    fn check_destination(&self) -> anyhow::Result<()> {
        private_directory(&self.managed)?;
        let path = self.managed.join(RECORD);
        match fs::symlink_metadata(&path) {
            Ok(_) => ensure!(
                read_record(&path)?.scope == self.scope,
                "diagnostics directory belongs to another configuration"
            ),
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        Ok(())
    }

    fn publish(
        &self,
        now: i64,
        running: bool,
        relay: Option<RelayObservation>,
    ) -> anyhow::Result<()> {
        self.publish_with_health(now, running, relay, None, None)
    }

    fn publish_with_health(
        &self,
        now: i64,
        running: bool,
        relay: Option<RelayObservation>,
        server_resources: Option<resource_health::Snapshot>,
        backup_scheduler: Option<backup_health::Snapshot>,
    ) -> anyhow::Result<()> {
        self.check_destination()?;
        ensure!(now >= 0, "invalid system clock");
        let record = Record {
            version: 1,
            scope: self.scope.clone(),
            instance_id: self.instance_id,
            observed_at: now,
            running,
            relay,
            server_resources,
            backup_scheduler,
        };
        let mut temporary = tempfile::Builder::new()
            .prefix(".live-")
            .tempfile_in(&self.managed)?;
        serde_json::to_writer(&mut temporary, &record)?;
        temporary.write_all(b"\n")?;
        temporary.as_file().sync_all()?;
        temporary
            .persist(self.managed.join(RECORD))
            .context("publish local diagnostics")?;
        Ok(())
    }

    fn publish_presence(&self, now: i64, keys: Vec<String>) -> anyhow::Result<()> {
        ensure!(keys.len() <= 256, "presence observation exceeds capacity");
        private_directory(&self.managed)?;
        let dest = self.managed.join(PRESENCE);
        match fs::symlink_metadata(&dest) {
            Ok(_) => regular_file(&dest)?,
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        };
        let presence = Presence {
            scope: self.scope.clone(),
            instance_id: self.instance_id,
            observed_at: now,
            keys,
        };
        let mut temp = tempfile::NamedTempFile::new_in(&self.managed)?;
        serde_json::to_writer(&mut temp, &presence)?;
        temp.write_all(b"\n")?;
        temp.as_file().sync_all()?;
        temp.persist(dest).map_err(|e| e.error)?;
        Ok(())
    }

    pub(super) fn with_backup_health(mut self, tracker: Option<backup_health::Tracker>) -> Self {
        self.backup_health = tracker;
        self
    }

    pub(super) fn spawn(self, monitor: RelayMonitor) -> (oneshot::Sender<()>, JoinHandle<()>) {
        let (stop, mut stopped) = oneshot::channel();
        let writer = Arc::new(self);
        let task = tokio::spawn(async move {
            let mut interval = tokio::time::interval(INTERVAL);
            let mut previous: Option<TransportSnapshot> = None;
            let mut last_history = None::<tokio::time::Instant>;
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                tokio::select! {
                    _ = &mut stopped => break,
                    _ = interval.tick() => {}
                }
                let writer = writer.clone();
                let mut observation = monitor.observe().ok();
                let presence = if writer.presence_enabled && observation.is_some() {
                    monitor.presence_keys().ok()
                } else {
                    None
                };
                if let Some(sample) = observation
                    .as_mut()
                    .and_then(|observation| observation.transport.as_mut())
                {
                    sample.rate = previous.as_ref().and_then(|last| sample.rate_since(last));
                    previous = Some(*sample);
                }
                let sampled_at = tokio::time::Instant::now();
                let historical = writer.history_policy.zip(observation).filter(|_| {
                    last_history.is_none_or(|last| {
                        sampled_at.duration_since(last) >= history::SAMPLE_INTERVAL
                    })
                });
                if historical.is_some() {
                    last_history = Some(sampled_at);
                }
                let result = tokio::task::spawn_blocking(move || {
                    let resources = writer.resources.as_ref().map(|sampler| {
                        sampler
                            .lock()
                            .unwrap_or_else(|error| error.into_inner())
                            .sample()
                    });
                    let backup = writer
                        .backup_health
                        .as_ref()
                        .map(backup_health::Tracker::snapshot);
                    let now = chrono::Utc::now().timestamp();
                    writer.publish_with_health(now, true, observation, resources, backup)?;
                    if let Some(keys) = presence {
                        if writer.publish_presence(now, keys).is_err() {
                            tracing::warn!("unable to publish operator device presence");
                        }
                    }
                    if let Some((policy, relay)) = historical {
                        if history::publish_with_health(
                            &writer, policy, now, relay, resources, backup,
                        )
                        .is_err()
                        {
                            tracing::warn!("unable to publish local Relay history");
                        }
                    }
                    Ok::<(), anyhow::Error>(())
                })
                .await;
                if !matches!(result, Ok(Ok(()))) {
                    tracing::warn!("unable to publish local Relay diagnostics");
                }
            }
            let _ = tokio::task::spawn_blocking(move || {
                writer.publish(chrono::Utc::now().timestamp(), false, None)
            })
            .await;
        });
        (stop, task)
    }
}

#[cfg(test)]
#[path = "private_live_diagnostics_tests.rs"]
mod tests;
