//! Opt-in, single-instance scheduling of verified SQLite snapshots.
//! A successful new snapshot must exist before any old snapshot is removed.
use super::{backup_health::Tracker, sqlite_backup};
use anyhow::{ensure, Context};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, DirBuilder, File, OpenOptions},
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::{sync::oneshot, task::JoinHandle};

const PREFIX: &str = "snapshot-";
const DATABASE: &str = "backup.sqlite";
const COMPLETE: &str = "complete";
const MIN_RETRY: Duration = Duration::from_secs(300);
const MAX_RETRY: Duration = Duration::from_secs(3600);

fn next_retry(delay: Duration, interval: Duration) -> Duration {
    delay.saturating_mul(2).min(MAX_RETRY).min(interval)
}

#[derive(Clone, Copy, Debug)]
struct Policy {
    interval: Duration,
    max_age: Duration,
    keep: usize,
    max_bytes: u64,
}

impl Policy {
    fn from_env() -> anyhow::Result<Self> {
        fn number(name: &str, default: u64, min: u64, max: u64) -> anyhow::Result<u64> {
            let value = super::optional_value(name)?;
            let value = match value {
                Some(value) => value
                    .parse::<u64>()
                    .with_context(|| format!("invalid {name}"))?,
                None => default,
            };
            ensure!((min..=max).contains(&value), "{name} is out of range");
            Ok(value)
        }
        Ok(Self {
            interval: Duration::from_secs(
                number("ALERA_SQLITE_BACKUP_INTERVAL_HOURS", 24, 1, 168)? * 3600,
            ),
            max_age: Duration::from_secs(
                number("ALERA_SQLITE_BACKUP_MAX_AGE_DAYS", 30, 1, 3650)? * 86400,
            ),
            keep: number("ALERA_SQLITE_BACKUP_KEEP", 7, 1, 365)? as usize,
            max_bytes: number("ALERA_SQLITE_BACKUP_MAX_MIB", 2048, 1, 1048576)? * 1024 * 1024,
        })
    }
}

pub(super) struct Schedule {
    source: PathBuf,
    managed: PathBuf,
    policy: Policy,
    health: Tracker,
    // OS releases the exclusive lock after a crash. Never delete a stale lock
    // file, since its open file description may still belong to another server.
    _lock: File,
}

#[derive(Debug, PartialEq, Eq)]
struct Snapshot {
    directory: PathBuf,
    timestamp: i64,
    bytes: u64,
}

fn private_directory(path: &Path) -> anyhow::Result<()> {
    let builder = DirBuilder::new();
    #[cfg(unix)]
    let builder = {
        use std::os::unix::fs::DirBuilderExt;
        let mut builder = builder;
        builder.mode(0o700);
        builder
    };
    match builder.create(path) {
        Ok(()) => {}
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error).context("create managed backup directory"),
    }
    validate_private_directory(path)
}

fn validate_private_directory(path: &Path) -> anyhow::Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    ensure!(
        metadata.file_type().is_dir(),
        "managed backup directory must not be a symlink"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        ensure!(
            metadata.permissions().mode() & 0o077 == 0,
            "backup directory must be private (0700)"
        );
    }
    Ok(())
}

fn managed_directory(source: &Path, root: &Path) -> anyhow::Result<(PathBuf, PathBuf)> {
    ensure!(
        source.is_file(),
        "initialize the private SQLite database first"
    );
    let source = fs::canonicalize(source)?;
    let root = fs::canonicalize(root)?;
    validate_private_directory(&root)?;
    let digest = hex::encode(Sha256::digest(source.as_os_str().as_encoded_bytes()));
    let managed = root.join(format!("alera-scheduled-v1-{digest}"));
    ensure!(
        !source.starts_with(&managed),
        "source cannot be inside the managed backup directory"
    );
    Ok((source, managed))
}

// Inventory never creates directories or competes with the scheduler's
// exclusive lock. Completion records are not a fresh integrity check.
pub(super) fn inventory_from_env(source: &Path) -> anyhow::Result<serde_json::Value> {
    let Some(root) = super::optional_value("ALERA_SQLITE_BACKUP_DIR")? else {
        return Ok(serde_json::json!({"configured":false,"snapshots":[]}));
    };
    let mut value = inventory(source, Path::new(&root), Policy::from_env()?)?;
    value["enabled"] =
        serde_json::json!(super::settings::number("ALERA_SQLITE_BACKUP_ENABLED")? == 1);
    Ok(value)
}

fn inventory(source: &Path, root: &Path, policy: Policy) -> anyhow::Result<serde_json::Value> {
    let (_, managed) = managed_directory(source, root)?;
    let snapshots = match fs::symlink_metadata(&managed) {
        Ok(_) => {
            validate_private_directory(&managed)?;
            list_snapshots(&managed)?
        }
        Err(error) if error.kind() == ErrorKind::NotFound => Vec::new(),
        Err(error) => return Err(error.into()),
    };
    let bytes = snapshots.iter().try_fold(0u64, |sum, item| {
        sum.checked_add(item.bytes)
            .context("backup capacity overflow")
    })?;
    let latest = snapshots.last().map(|item| item.timestamp);
    let rows: Vec<_> = snapshots
        .iter()
        .rev()
        .map(|item| {
            serde_json::json!({
                "id":item.directory.file_name().and_then(|name|name.to_str()),
                "createdAt":item.timestamp,
                "bytes":item.bytes,
                "file":item.directory.join(DATABASE),
            })
        })
        .collect();
    Ok(serde_json::json!({
        "configured":true,
        "managedDirectory":managed,
        "completedCount":rows.len(),
        "completedBytes":bytes,
        "latestCompletedAt":latest,
        "verification":"completionRecordsOnly",
        "intervalSeconds":policy.interval.as_secs(),
        "keep":policy.keep,
        "maxAgeSeconds":policy.max_age.as_secs(),
        "maxBytes":policy.max_bytes,
        "snapshots":rows,
    }))
}

pub(super) fn resolve_snapshot(source: &Path, id: &str) -> anyhow::Result<PathBuf> {
    ensure!(snapshot_time(id).is_some(), "invalid snapshot identifier");
    let root = super::optional_value("ALERA_SQLITE_BACKUP_DIR")?
        .context("scheduled backup directory not configured")?;
    let (_, managed) = managed_directory(source, Path::new(&root))?;
    validate_private_directory(&managed)?;
    let snapshot = completed(&managed.join(id))?.context("snapshot not found or incomplete")?;
    Ok(snapshot.directory.join(DATABASE))
}

fn list_snapshots(managed: &Path) -> anyhow::Result<Vec<Snapshot>> {
    let mut snapshots = Vec::new();
    for entry in fs::read_dir(managed)? {
        if let Some(snapshot) = completed(&entry?.path())? {
            snapshots.push(snapshot);
        }
    }
    snapshots.sort_by(|a, b| (a.timestamp, &a.directory).cmp(&(b.timestamp, &b.directory)));
    Ok(snapshots)
}

fn snapshot_time(name: &str) -> Option<i64> {
    let (timestamp, nonce) = name.strip_prefix(PREFIX)?.split_once('-')?;
    if timestamp.len() != 20
        || !timestamp.bytes().all(|b| b.is_ascii_digit())
        || nonce.len() != 16
        || !nonce.bytes().all(|b| b.is_ascii_alphanumeric())
    {
        return None;
    }
    timestamp.parse().ok()
}

// Only a directory with our exact name and completion record, containing
// exactly the two ordinary files we wrote, is eligible for retention.
fn completed(directory: &Path) -> anyhow::Result<Option<Snapshot>> {
    let Some(name) = directory.file_name().and_then(|n| n.to_str()) else {
        return Ok(None);
    };
    let Some(timestamp) = snapshot_time(name) else {
        return Ok(None);
    };
    let metadata = fs::symlink_metadata(directory)?;
    if !metadata.file_type().is_dir() {
        return Ok(None);
    }
    let mut bytes = None;
    let mut marked = false;
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let metadata = fs::symlink_metadata(entry.path())?;
        if !metadata.file_type().is_file() {
            return Ok(None);
        }
        match entry.file_name().to_str() {
            Some(DATABASE) => bytes = Some(metadata.len()),
            Some(COMPLETE) if metadata.len() == name.len() as u64 => {
                let mut contents = Vec::new();
                File::open(entry.path())?
                    .take(128)
                    .read_to_end(&mut contents)?;
                marked = contents == name.as_bytes();
            }
            _ => return Ok(None),
        }
    }
    Ok(match (bytes, marked) {
        (Some(bytes), true) => Some(Snapshot {
            directory: directory.to_owned(),
            timestamp,
            bytes,
        }),
        _ => None,
    })
}

impl Schedule {
    pub(super) fn from_env(source: &Path) -> anyhow::Result<Option<Self>> {
        if super::settings::number("ALERA_SQLITE_BACKUP_ENABLED")? == 0 {
            return Ok(None);
        }
        let Some(root) = super::optional_value("ALERA_SQLITE_BACKUP_DIR")? else {
            return Ok(None);
        };
        Ok(Some(Self::new(
            source,
            Path::new(&root),
            Policy::from_env()?,
        )?))
    }

    fn new(source: &Path, root: &Path, policy: Policy) -> anyhow::Result<Self> {
        let (source, managed) = managed_directory(source, root)?;
        private_directory(&managed)?;
        let lock_path = managed.join("owner.lock");
        match fs::symlink_metadata(&lock_path) {
            Ok(meta) => ensure!(
                meta.file_type().is_file(),
                "invalid scheduled backup lock file"
            ),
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
        let lock = options.open(lock_path)?;
        lock.try_lock().map_err(|_| {
            anyhow::anyhow!(
                "scheduled backup directory is already locked or does not support locking"
            )
        })?;
        Ok(Self {
            source,
            managed,
            policy,
            health: Tracker::default(),
            _lock: lock,
        })
    }

    fn snapshots(&self) -> anyhow::Result<Vec<Snapshot>> {
        list_snapshots(&self.managed)
    }

    async fn create(&self, now: i64) -> anyhow::Result<PathBuf> {
        ensure!(now >= 0, "system clock is before the Unix epoch");
        let temporary = tempfile::Builder::new()
            .prefix(&format!("{PREFIX}{now:020}-"))
            .rand_bytes(16)
            .tempdir_in(&self.managed)?;
        let path = temporary.path().join(DATABASE);
        sqlite_backup::backup(&self.source, &path).await?;
        let bytes = fs::metadata(&path)?.len();
        ensure!(
            bytes <= self.policy.max_bytes,
            "snapshot exceeds the scheduled backup capacity; previous backups preserved"
        );
        let name = temporary
            .path()
            .file_name()
            .and_then(|n| n.to_str())
            .context("invalid snapshot name")?;
        ensure!(
            snapshot_time(name) == Some(now),
            "unexpected temporary directory name"
        );
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut marker = options.open(temporary.path().join(COMPLETE))?;
        marker.write_all(name.as_bytes())?;
        marker.sync_all()?;
        drop(marker);
        #[cfg(unix)]
        {
            File::open(temporary.path())?.sync_all()?;
            File::open(&self.managed)?.sync_all()?;
        }
        Ok(temporary.keep())
    }

    fn prune(&self, snapshots: Vec<Snapshot>, protected: &Path, now: i64) -> anyhow::Result<()> {
        let mut count = snapshots.len();
        let mut bytes = snapshots.iter().try_fold(0_u64, |sum, snapshot| {
            sum.checked_add(snapshot.bytes)
                .context("backup capacity overflow")
        })?;
        let cutoff = now.saturating_sub(self.policy.max_age.as_secs() as i64);
        for snapshot in snapshots {
            if snapshot.directory == protected {
                continue;
            }
            if count <= self.policy.keep
                && bytes <= self.policy.max_bytes
                && snapshot.timestamp >= cutoff
            {
                continue;
            }
            ensure!(
                completed(&snapshot.directory)?.as_ref() == Some(&snapshot),
                "scheduled backup changed before retention"
            );
            fs::remove_file(snapshot.directory.join(DATABASE))?;
            fs::remove_file(snapshot.directory.join(COMPLETE))?;
            // Never recursively remove a directory, including one that has
            // gained an unexpected file since the completion check.
            fs::remove_dir(&snapshot.directory)?;
            count -= 1;
            bytes -= snapshot.bytes;
        }
        ensure!(
            count <= self.policy.keep && bytes <= self.policy.max_bytes,
            "latest verified backup exceeds retention limits; preserved"
        );
        tracing::info!(
            snapshots = count,
            retained_bytes = bytes,
            "scheduled SQLite backup verified"
        );
        Ok(())
    }

    async fn run_once(&self, now: i64) -> anyhow::Result<Duration> {
        let snapshots = self.snapshots()?;
        if let Some(latest) = snapshots.last() {
            let elapsed = now.saturating_sub(latest.timestamp);
            if latest.timestamp <= now
                && elapsed < self.policy.interval.as_secs() as i64
                && sqlite_backup::verify(&latest.directory.join(DATABASE))
                    .await
                    .is_ok()
            {
                let protected = latest.directory.clone();
                self.prune(snapshots, &protected, now)?;
                return Ok(self.policy.interval - Duration::from_secs(elapsed as u64));
            }
        }
        let protected = self.create(now).await?;
        self.prune(self.snapshots()?, &protected, now)?;
        Ok(self.policy.interval)
    }

    pub(super) fn health(&self) -> Tracker {
        self.health.clone()
    }

    pub(super) fn spawn(self) -> (oneshot::Sender<()>, JoinHandle<()>) {
        let (stop, mut stopped) = oneshot::channel();
        let task = tokio::spawn(async move {
            let mut retry = MIN_RETRY.min(self.policy.interval);
            loop {
                if !matches!(stopped.try_recv(), Err(oneshot::error::TryRecvError::Empty)) {
                    break;
                }
                let started = chrono::Utc::now().timestamp();
                self.health.begin(started);
                let result = self.run_once(started).await;
                let succeeded = result.is_ok();
                let wait = match result {
                    Ok(wait) => {
                        retry = MIN_RETRY.min(self.policy.interval);
                        wait
                    }
                    Err(_) => {
                        // Errors may contain local paths. Do not log them.
                        tracing::warn!(
                            retry_seconds = retry.as_secs(),
                            "scheduled SQLite backup or retention failed; retrying"
                        );
                        let wait = retry;
                        retry = next_retry(retry, self.policy.interval);
                        wait
                    }
                };
                self.health
                    .finish(chrono::Utc::now().timestamp(), succeeded, wait);
                tokio::select! {
                    _ = &mut stopped => break,
                    _ = tokio::time::sleep(wait) => {}
                }
            }
        });
        (stop, task)
    }
}

#[cfg(test)]
#[path = "private_backup_schedule_tests.rs"]
mod tests;
