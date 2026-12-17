//! Verified, scoped PostgreSQL archives with opt-in scheduled retention.
use super::postgres_backup_tool::{self, Connection, Tools};
use super::{
    backup_health::Tracker, configured_secret, live_diagnostics, optional_value, settings,
};
use anyhow::{ensure, Context};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::{sync::oneshot, task::JoinHandle};
use uuid::Uuid;

const ARCHIVE: &str = "private.dump";
const RECORD: &str = "complete.json";
const PREFIX: &str = "snapshot-";
const RETRY: Duration = Duration::from_secs(300);

#[derive(Clone, Copy)]
struct Policy {
    interval: Duration,
    age: Duration,
    keep: usize,
    max: u64,
}
impl Policy {
    fn from_env() -> anyhow::Result<Self> {
        Ok(Self {
            interval: Duration::from_secs(
                settings::number("ALERA_POSTGRES_BACKUP_INTERVAL_HOURS")? * 3600,
            ),
            age: Duration::from_secs(
                settings::number("ALERA_POSTGRES_BACKUP_MAX_AGE_DAYS")? * 86400,
            ),
            keep: settings::number("ALERA_POSTGRES_BACKUP_KEEP")? as usize,
            max: settings::number("ALERA_POSTGRES_BACKUP_MAX_MIB")? * 1048576,
        })
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Snapshot {
    id: Uuid,
    created_at: i64,
    #[serde(default)]
    order_millis: i64,
    bytes: u64,
    sha256: String,
    manual: bool,
}
impl Snapshot {
    fn dir(&self, root: &Path) -> PathBuf {
        root.join(format!("{PREFIX}{}", self.id))
    }
    fn public(&self) -> Value {
        json!({"id":format!("postgres:{}",self.id),"createdAt":self.created_at,"bytes":self.bytes,"manual":self.manual,"sha256":self.sha256,"verification":"checksumAndArchiveDecode"})
    }
}
fn create_directory(path: &Path) -> anyhow::Result<()> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    match builder.recursive(false).create(path) {
        Ok(()) => {}
        Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e.into()),
    }
    live_diagnostics::private_directory(path)
}
fn read_snapshot(path: &Path, id: Uuid) -> anyhow::Result<Snapshot> {
    live_diagnostics::private_directory(path)?;
    ensure!(
        fs::read_dir(path)?.count() == 2,
        "incomplete or unexpected PostgreSQL archive directory"
    );
    live_diagnostics::regular_file(&path.join(RECORD))?;
    let mut bytes = Vec::new();
    File::open(path.join(RECORD))?
        .take(4097)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 4096, "backup completion record too large");
    let row: Snapshot = serde_json::from_slice(&bytes)?;
    ensure!(
        row.id == id
            && !id.is_nil()
            && row.created_at >= 0
            && row.bytes > 0
            && row.sha256.len() == 64
            && row.sha256.bytes().all(|b| b.is_ascii_hexdigit()),
        "invalid backup completion record"
    );
    let archive = path.join(ARCHIVE);
    live_diagnostics::regular_file(&archive)?;
    ensure!(
        fs::metadata(&archive)?.len() == row.bytes,
        "PostgreSQL archive size differs"
    );
    Ok(row)
}
fn list(root: &Path) -> anyhow::Result<Vec<Snapshot>> {
    match fs::symlink_metadata(root) {
        Ok(_) => live_diagnostics::private_directory(root)?,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.into()),
    }
    let mut rows = Vec::new();
    for (index, entry) in fs::read_dir(root)?.enumerate() {
        ensure!(index < 2048, "backup directory entry limit exceeded");
        let entry = entry?;
        let name = entry.file_name();
        let Some(id) = name
            .to_str()
            .and_then(|s| s.strip_prefix(PREFIX))
            .and_then(|s| Uuid::parse_str(s).ok())
        else {
            continue;
        };
        ensure!(
            name.to_str() == Some(format!("{PREFIX}{id}").as_str()),
            "invalid backup directory name"
        );
        let path = entry.path();
        match read_snapshot(&path, id) {
            Ok(row) => rows.push(row),
            Err(error) => {
                // Retention atomically hides a completed directory before
                // deleting it. A concurrent inventory can see its old name.
                if !matches!(fs::symlink_metadata(&path),Err(e) if e.kind()==ErrorKind::NotFound) {
                    return Err(error);
                }
            }
        }
    }
    rows.sort_by_key(|row| {
        (
            row.order_millis.max(row.created_at.saturating_mul(1000)),
            row.id,
        )
    });
    Ok(rows)
}

struct Repository {
    root: PathBuf,
    source: Connection,
    policy: Policy,
}
impl Repository {
    fn from_env() -> anyhow::Result<Option<Self>> {
        let Some(root) = optional_value("ALERA_POSTGRES_BACKUP_DIR")? else {
            return Ok(None);
        };
        let root = PathBuf::from(root);
        ensure!(
            root.is_absolute(),
            "PostgreSQL backup root must be absolute"
        );
        live_diagnostics::private_directory(&root)?;
        let url =
            configured_secret("DATABASE_URL")?.context("PostgreSQL backup connection required")?;
        let source = Connection::parse(&url)?;
        let root = fs::canonicalize(root)?.join(format!("alera-postgres-v1-{}", source.identity()));
        Ok(Some(Self {
            root,
            source,
            policy: Policy::from_env()?,
        }))
    }
    fn lock(&self) -> anyhow::Result<File> {
        create_directory(&self.root)?;
        let path = self.root.join("owner.lock");
        match fs::symlink_metadata(&path) {
            Ok(_) => live_diagnostics::regular_file(&path)?,
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        let mut opts = OpenOptions::new();
        opts.read(true).write(true).create(true).truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let file = opts.open(path)?;
        file.try_lock()
            .map_err(|_| anyhow::anyhow!("PostgreSQL backup operation busy"))?;
        Ok(file)
    }
    fn verify(&self, tools: &Tools, row: &Snapshot) -> anyhow::Result<()> {
        let dir = row.dir(&self.root);
        ensure!(
            read_snapshot(&dir, row.id)? == *row,
            "backup record changed"
        );
        let path = dir.join(ARCHIVE);
        ensure!(
            postgres_backup_tool::digest(&path, row.bytes)? == (row.bytes, row.sha256.clone()),
            "PostgreSQL archive checksum mismatch"
        );
        tools.verify(&path)?;
        Ok(())
    }
    fn create(&self, tools: &Tools, manual: bool) -> anyhow::Result<Snapshot> {
        // The lock holder owns this staging directory. It is not visible as
        // a completed backup until the dump, checksum and full decode pass.
        let id = Uuid::new_v4();
        let stage = tempfile::Builder::new()
            .prefix(".partial-")
            .tempdir_in(&self.root)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(stage.path(), fs::Permissions::from_mode(0o700))?;
        }
        live_diagnostics::private_directory(stage.path())?;
        let path = stage.path().join(ARCHIVE);
        tools.dump(&self.source, stage.path(), &path, self.policy.max)?;
        tools.verify(&path)?;
        let (bytes, sha256) = postgres_backup_tool::digest(&path, self.policy.max)?;
        let row = Snapshot {
            id,
            created_at: chrono::Utc::now().timestamp(),
            order_millis: chrono::Utc::now().timestamp_millis().max(
                list(&self.root)?
                    .last()
                    .map_or(0, |r| r.order_millis.max(r.created_at.saturating_mul(1000)))
                    .saturating_add(1),
            ),
            bytes,
            sha256,
            manual,
        };
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut file = opts.open(stage.path().join(RECORD))?;
        serde_json::to_writer(&mut file, &row)?;
        file.write_all(b"\n")?;
        file.sync_all()?;
        drop(file);
        #[cfg(unix)]
        File::open(stage.path())?.sync_all()?;
        let target = row.dir(&self.root);
        ensure!(!target.exists(), "snapshot ID collision");
        fs::rename(stage.path(), &target)?;
        // TempDir now points to the nonexisting staging path.
        #[cfg(unix)]
        File::open(&self.root)?.sync_all()?;
        Ok(row)
    }
    fn prune(&self, newest: &Snapshot) -> anyhow::Result<()> {
        let rows = list(&self.root)?;
        let mut count = rows.len();
        let mut bytes = rows.iter().try_fold(0u64, |sum, row| {
            sum.checked_add(row.bytes).context("backup size overflow")
        })?;
        let cutoff = chrono::Utc::now()
            .timestamp()
            .saturating_sub(self.policy.age.as_secs() as i64);
        for row in rows {
            if row.id == newest.id {
                continue;
            }
            if count <= self.policy.keep && bytes <= self.policy.max && row.created_at >= cutoff {
                continue;
            }
            let dir = row.dir(&self.root);
            ensure!(
                read_snapshot(&dir, row.id)? == row,
                "backup changed before pruning"
            );
            let retired = self.root.join(format!(".retired-{}", row.id));
            ensure!(
                !retired.exists(),
                "retired archive directory already exists"
            );
            fs::rename(&dir, &retired)?;
            fs::remove_file(retired.join(ARCHIVE))?;
            fs::remove_file(retired.join(RECORD))?;
            fs::remove_dir(&retired)?;
            count -= 1;
            bytes -= row.bytes;
        }
        ensure!(
            count <= self.policy.keep && bytes <= self.policy.max,
            "newest archive exceeds retention policy; retained"
        );
        Ok(())
    }
    fn run_once(&self) -> anyhow::Result<Duration> {
        let _lock = self.lock()?;
        let tools = Tools::from_env()?;
        let rows = list(&self.root)?;
        if let Some(latest) = rows.last() {
            let elapsed = chrono::Utc::now()
                .timestamp()
                .saturating_sub(latest.created_at);
            if (0..self.policy.interval.as_secs() as i64).contains(&elapsed)
                && self.verify(&tools, latest).is_ok()
            {
                self.prune(latest)?;
                return Ok(self.policy.interval - Duration::from_secs(elapsed as u64));
            }
        }
        let row = self.create(&tools, false)?;
        self.prune(&row)?;
        Ok(self.policy.interval)
    }
}
pub(super) fn inventory_from_env() -> anyhow::Result<Value> {
    let Some(repo) = Repository::from_env()? else {
        return Ok(json!({"configured":false,"reason":"postgres","snapshots":[]}));
    };
    let rows = list(&repo.root)?;
    let bytes = rows.iter().try_fold(0u64, |sum, row| {
        sum.checked_add(row.bytes).context("backup size overflow")
    })?;
    let latest = rows.last().map(|r| r.created_at);
    let ready = Tools::from_env().is_ok();
    Ok(
        json!({"configured":true,"enabled":settings::number("ALERA_POSTGRES_BACKUP_ENABLED")?==1,"clientReady":ready,
        "completedCount":rows.len(),"completedBytes":bytes,"latestCompletedAt":latest,"intervalSeconds":repo.policy.interval.as_secs(),"keep":repo.policy.keep,"maxAgeSeconds":repo.policy.age.as_secs(),"maxBytes":repo.policy.max,
        "verification":"completionRecordsOnly","snapshots":rows.iter().rev().map(Snapshot::public).collect::<Vec<_>>()}),
    )
}
fn selected(repo: &Repository, id: &str) -> anyhow::Result<Snapshot> {
    let raw = id
        .strip_prefix("postgres:")
        .context("invalid PostgreSQL backup ID")?;
    let uuid = Uuid::parse_str(raw)?;
    ensure!(
        !uuid.is_nil() && raw == uuid.to_string(),
        "invalid PostgreSQL backup ID"
    );
    read_snapshot(&repo.root.join(format!("{PREFIX}{uuid}")), uuid)
}

pub(super) fn restore_binding(id: &str) -> anyhow::Result<String> {
    let repo = Repository::from_env()?.context("PostgreSQL backup repository required")?;
    let row = selected(&repo, id)?;
    Ok(format!(
        "{}:{}:{}",
        repo.source.identity(),
        row.id,
        row.sha256
    ))
}

// This recovery point is independent of normal retention and cannot prune
// the selected restore archive. The offline job owns its output directory.
pub(super) async fn maintenance_backup(output: PathBuf, job: Uuid) -> anyhow::Result<Value> {
    tokio::task::spawn_blocking(move||{
        let repo=Repository::from_env()?.context("PostgreSQL backup repository required")?;
        let _lock=repo.lock()?;
        let tools=Tools::from_env()?;
        live_diagnostics::private_directory(&output)?;
        let dir=output.join(format!("source-{job}"));
        ensure!(!dir.exists(),"maintenance backup output already exists");
        create_directory(&dir)?;
        let path=dir.join(ARCHIVE);
        tools.dump(&repo.source,&dir,&path,repo.policy.max)?;
        tools.verify(&path)?;
        let (bytes,sha256)=postgres_backup_tool::digest(&path,repo.policy.max)?;
        let report=json!({"id":job,"bytes":bytes,"sha256":sha256,"verification":"checksumAndArchiveDecode","outsideRetention":true});
        let mut record=tempfile::NamedTempFile::new_in(&dir)?;
        serde_json::to_writer(&mut record,&report)?;
        record.write_all(b"\n")?;record.as_file().sync_all()?;
        record.persist_noclobber(dir.join(RECORD)).map_err(|e|e.error)?;
        #[cfg(unix)] {File::open(&dir)?.sync_all()?;File::open(&output)?.sync_all()?;}
        Ok(report)
    }).await?
}

pub(super) async fn restore_archive(
    id: String,
    binding: String,
    target_url: String,
) -> anyhow::Result<Value> {
    tokio::task::spawn_blocking(move || {
        let repo = Repository::from_env()?.context("PostgreSQL backup repository required")?;
        let _lock = repo.lock()?;
        let row = selected(&repo, &id)?;
        ensure!(
            format!("{}:{}:{}", repo.source.identity(), row.id, row.sha256) == binding,
            "restore archive changed since queueing"
        );
        let target = Connection::parse(&target_url)?;
        ensure!(
            target.database() != repo.source.database(),
            "restore requires a different database name"
        );
        let tools = Tools::from_env()?;
        repo.verify(&tools, &row)?;
        let stage = tempfile::Builder::new()
            .prefix(".restore-")
            .tempdir_in(&repo.root)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(stage.path(), fs::Permissions::from_mode(0o700))?;
        }
        live_diagnostics::private_directory(stage.path())?;
        tools.restore_candidate(&target, stage.path(), &row.dir(&repo.root).join(ARCHIVE))?;
        Ok(row.public())
    })
    .await?
}

pub(super) async fn action(
    action: String,
    id: Option<String>,
    confirmation: String,
) -> anyhow::Result<Value> {
    tokio::task::spawn_blocking(move || {
        let repo = Repository::from_env()?.context("PostgreSQL backup directory not configured")?;
        let _lock = repo.lock()?;
        let tools = Tools::from_env()?;
        match action.as_str() {
            "create" if confirmation == "BACKUP" && id.is_none() => {
                let row = repo.create(&tools, true)?;
                repo.prune(&row)?;
                Ok(json!({"id":format!("postgres:{}",row.id),"report":row.public()}))
            }
            "verify" if confirmation == "VERIFY" => {
                let raw = id
                    .as_deref()
                    .and_then(|id| id.strip_prefix("postgres:"))
                    .context("invalid PostgreSQL backup ID")?;
                let uuid = Uuid::parse_str(raw)?;
                ensure!(
                    !uuid.is_nil() && raw == uuid.to_string(),
                    "invalid PostgreSQL backup ID"
                );
                let row = read_snapshot(&repo.root.join(format!("{PREFIX}{uuid}")), uuid)?;
                repo.verify(&tools, &row)?;
                Ok(json!({"report":row.public(),"restoreExecutionVerified":false}))
            }
            _ => anyhow::bail!("invalid PostgreSQL backup operation; live restore not supported"),
        }
    })
    .await?
}

pub(super) struct Schedule {
    repo: Repository,
    health: Tracker,
}
impl Schedule {
    pub(super) fn from_env() -> anyhow::Result<Option<Self>> {
        if settings::number("ALERA_POSTGRES_BACKUP_ENABLED")? == 0 {
            return Ok(None);
        }
        let Some(repo) = Repository::from_env()? else {
            return Ok(None);
        };
        // Fail startup on a misconfigured explicitly enabled client, rather
        // than silently claiming the deployment has working backups.
        Tools::from_env()?;
        Ok(Some(Self {
            repo,
            health: Tracker::default(),
        }))
    }
    pub(super) fn health(&self) -> Tracker {
        self.health.clone()
    }
    pub(super) fn spawn(self) -> (oneshot::Sender<()>, JoinHandle<()>) {
        let (stop, mut stopped) = oneshot::channel();
        let task = tokio::spawn(async move {
            let repo = std::sync::Arc::new(self.repo);
            loop {
                if !matches!(stopped.try_recv(), Err(oneshot::error::TryRecvError::Empty)) {
                    break;
                }
                self.health.begin(chrono::Utc::now().timestamp());
                let clone = repo.clone();
                let result = tokio::task::spawn_blocking(move || clone.run_once()).await;
                let (succeeded, wait) = match result {
                    Ok(Ok(wait)) => (true, wait),
                    _ => (false, RETRY.min(repo.policy.interval)),
                };
                self.health
                    .finish(chrono::Utc::now().timestamp(), succeeded, wait);
                if !succeeded {
                    tracing::warn!("scheduled PostgreSQL backup or retention failed; retrying");
                }
                tokio::select! {_=&mut stopped=>break,_=tokio::time::sleep(wait)=>{}}
            }
        });
        (stop, task)
    }
}
