//! Durable, single-flight maintenance requests. The Web Admin only queues or
//! cancels work. The operator CLI executes under the exclusive offline fence.
use super::{
    configured_secret, database_path, live_diagnostics, migration, offline_fence, optional_value,
    settings, sqlite_backup,
};
use crate::{database::DatabaseDriver, private_postgres_store::PrivatePostgresStore};
use anyhow::{ensure, Context};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
};
use uuid::Uuid;

const RECORD: &str = "maintenance-job.json";
const LOCK: &str = "maintenance-job.lock";

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
enum Stage {
    Queued,
    BackingUp,
    DryRun,
    Migrating,
    Restoring,
    Prepared,
    Cancelled,
    NeedsReview,
    Reviewed,
}
impl Stage {
    fn terminal(self) -> bool {
        matches!(self, Self::Prepared | Self::Cancelled | Self::Reviewed)
    }
    fn running(self) -> bool {
        matches!(
            self,
            Self::BackingUp | Self::DryRun | Self::Migrating | Self::Restoring
        )
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(super) enum Request {
    Migrate,
    Restore {
        #[serde(rename = "backupId")]
        backup_id: String,
    },
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Job {
    id: Uuid,
    request: Request,
    source_driver: String,
    target_driver: String,
    binding: String,
    stage: Stage,
    created_at: i64,
    updated_at: i64,
    source_backup: bool,
    report: Option<Value>,
}
impl Job {
    fn public(&self) -> Value {
        json!({"id":self.id,"request":self.request,"sourceDriver":self.source_driver,
            "targetDriver":self.target_driver,"stage":self.stage,"createdAt":self.created_at,
            "updatedAt":self.updated_at,"sourceBackupCreated":self.source_backup,
            "report":self.report,"requiresManualCutover":true,"needsReview":self.stage.running()||self.stage==Stage::NeedsReview})
    }
}
pub(super) struct Queue {
    root: PathBuf,
}
impl Queue {
    pub(super) fn from_env() -> anyhow::Result<Option<Self>> {
        if !offline_fence::enabled()? {
            return Ok(None);
        }
        Ok(Some(Self {
            root: settings::root()?.context("maintenance state directory required")?,
        }))
    }
    fn lock(&self) -> anyhow::Result<File> {
        live_diagnostics::private_directory(&self.root)?;
        let path = self.root.join(LOCK);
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
            .map_err(|_| anyhow::anyhow!("maintenance job is busy"))?;
        Ok(file)
    }
    fn read(&self) -> anyhow::Result<Option<Job>> {
        let path = self.root.join(RECORD);
        match fs::symlink_metadata(&path) {
            Ok(_) => live_diagnostics::regular_file(&path)?,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        }
        let mut bytes = Vec::new();
        File::open(path)?.take(65537).read_to_end(&mut bytes)?;
        ensure!(bytes.len() <= 65536, "maintenance record too large");
        let job: Job = serde_json::from_slice(&bytes)?;
        ensure!(
            !job.id.is_nil()
                && job.binding.len() == 64
                && job.binding.bytes().all(|b| b.is_ascii_hexdigit()),
            "invalid maintenance record"
        );
        Ok(Some(job))
    }
    fn write(&self, job: &Job) -> anyhow::Result<()> {
        let mut tmp = tempfile::NamedTempFile::new_in(&self.root)?;
        serde_json::to_writer(&mut tmp, job)?;
        tmp.write_all(b"\n")?;
        tmp.as_file().sync_all()?;
        tmp.persist(self.root.join(RECORD)).map_err(|e| e.error)?;
        #[cfg(unix)]
        File::open(&self.root)?.sync_all()?;
        Ok(())
    }
    fn advance(&self, job: &mut Job, stage: Stage) -> anyhow::Result<()> {
        job.stage = stage;
        job.updated_at = chrono::Utc::now().timestamp();
        self.write(job)
    }
    pub(super) fn status(&self) -> anyhow::Result<Value> {
        let job = self.read()?.map(|job| {
            let mut public = job.public();
            if job.stage.running() {
                // While executing, the CLI owns this lock. After a crash, the
                // durable nonterminal stage stays visible but cannot be replayed.
                let active = self.lock().is_err();
                public["executorMayBeActive"] = json!(active);
                public["needsReview"] = json!(!active);
            }
            public
        });
        Ok(json!({"enabled":true,"job":job,"automaticShutdown":false,"automaticCutover":false}))
    }
    pub(super) fn enqueue(
        &self,
        driver: DatabaseDriver,
        request: Request,
        expected: Option<Uuid>,
    ) -> anyhow::Result<Value> {
        let plan = Plan::from_env(driver, &request, &self.root)?;
        let _lock = self.lock()?;
        let old = self.read()?;
        ensure!(
            old.as_ref().map(|job| job.id) == expected,
            "maintenance job changed; refresh"
        );
        ensure!(
            old.as_ref().is_none_or(|job| job.stage.terminal()),
            "previous maintenance job must be cancelled or reviewed"
        );
        let now = chrono::Utc::now().timestamp();
        let job = Job {
            id: Uuid::new_v4(),
            request,
            source_driver: driver.as_str().into(),
            target_driver: plan.target_driver().as_str().into(),
            binding: plan.binding(),
            stage: Stage::Queued,
            created_at: now,
            updated_at: now,
            source_backup: false,
            report: None,
        };
        self.write(&job)?;
        Ok(job.public())
    }
    pub(super) fn cancel(&self, id: Uuid) -> anyhow::Result<Value> {
        let _lock = self.lock()?;
        let mut job = self.read()?.context("no maintenance job")?;
        ensure!(
            job.id == id && job.stage == Stage::Queued,
            "only the current queued job may be cancelled"
        );
        self.advance(&mut job, Stage::Cancelled)?;
        Ok(job.public())
    }
    pub(super) fn review(&self, id: Uuid) -> anyhow::Result<Value> {
        let _guard = offline_fence::acquire(true)?.context("maintenance fence required")?;
        let _lock = self.lock()?;
        let mut job = self.read()?.context("no maintenance job")?;
        ensure!(
            job.id == id && (job.stage.running() || job.stage == Stage::NeedsReview),
            "only interrupted or failed jobs may be reviewed"
        );
        self.advance(&mut job, Stage::Reviewed)?;
        Ok(job.public())
    }
    pub(super) async fn run(&self, driver: DatabaseDriver, id: Uuid) -> anyhow::Result<Value> {
        // A request is never executed automatically or replayed. Acquire the
        // fence BEFORE opening any source/destination database.
        let _guard = offline_fence::acquire(true)?.context("maintenance fence required")?;
        let _lock = self.lock()?;
        let mut job = self.read()?.context("no maintenance job")?;
        ensure!(
            job.id == id && job.stage == Stage::Queued,
            "only a current queued job can run"
        );
        let plan = Plan::from_env(driver, &job.request, &self.root)?;
        ensure!(
            job.binding == plan.binding() && job.source_driver == driver.as_str(),
            "maintenance configuration changed since request"
        );
        let output = self.output_dir()?;
        self.advance(&mut job, Stage::BackingUp)?;
        match self.execute(&plan, &mut job, &output).await {
            Ok(report) => {
                job.report = Some(report);
                self.advance(&mut job, Stage::Prepared)?;
                Ok(job.public())
            }
            Err(_) => {
                // Commit may already have succeeded before an I/O failure.
                // Never infer rollback or retry automatically.
                self.advance(&mut job, Stage::NeedsReview)?;
                anyhow::bail!("maintenance stopped; inspect durable job state and both databases before review")
            }
        }
    }
    fn output_dir(&self) -> anyhow::Result<PathBuf> {
        let path = self.root.join("maintenance-output");
        let builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            let mut builder = builder;
            builder.mode(0o700);
            builder.create(&path).or_else(|e| {
                if e.kind() == ErrorKind::AlreadyExists {
                    Ok(())
                } else {
                    Err(e)
                }
            })?;
        }
        #[cfg(not(unix))]
        match builder.create(&path) {
            Ok(()) => {}
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
        live_diagnostics::private_directory(&path)?;
        ensure!(
            fs::read_dir(&path)?.count() <= 62,
            "maintenance output limit reached; archive offline"
        );
        Ok(path)
    }
    async fn execute(&self, plan: &Plan, job: &mut Job, output: &Path) -> anyhow::Result<Value> {
        let snapshot = output.join(format!("source-{}.sqlite", job.id));
        if let Connection::Sqlite(path) = &plan.source {
            sqlite_backup::backup(path, &snapshot).await?;
            job.source_backup = true;
            self.write(job)?;
        }
        // For PostgreSQL, the operator explicitly confirms independent
        // source AND target backups before invoking the command.
        match &plan.destination {
            Destination::Restore(backup) => {
                self.advance(job, Stage::Restoring)?;
                let target = output.join(format!("restore-{}.sqlite", job.id));
                let report = sqlite_backup::restore(backup, &target).await?;
                Ok(json!({"candidateId":job.id,"restore":report,"activeDatabaseUnchanged":true}))
            }
            Destination::Migrate(target) => {
                self.advance(job, Stage::DryRun)?;
                let preview = plan.migrate(target, true).await?;
                job.report = Some(json!({"dryRun":preview}));
                self.advance(job, Stage::Migrating)?;
                let report = plan.migrate(target, false).await?;
                Ok(json!({"dryRun":preview,"migration":report,"sourceDatabaseUnchanged":true}))
            }
        }
    }
}
enum Connection {
    Sqlite(PathBuf),
    Postgres(String),
}
impl Connection {
    fn driver(&self) -> DatabaseDriver {
        match self {
            Self::Sqlite(_) => DatabaseDriver::Sqlite,
            Self::Postgres(_) => DatabaseDriver::Postgres,
        }
    }
    fn identity(&self) -> String {
        match self {
            Self::Sqlite(path) => format!("sqlite:{}", path.display()),
            Self::Postgres(url) => {
                // Bind database locator, user and connection options, not the
                // password. URL validation rejects embedded query passwords.
                let mut url = url::Url::parse(url).expect("validated postgres URL");
                let _ = url.set_password(None);
                url.to_string()
            }
        }
    }
}
enum Destination {
    Migrate(Connection),
    Restore(PathBuf),
}
struct Plan {
    source: Connection,
    destination: Destination,
}
fn sqlite(path: PathBuf) -> anyhow::Result<Connection> {
    live_diagnostics::regular_file(&path)?;
    Ok(Connection::Sqlite(fs::canonicalize(path)?))
}
fn postgres(value: String) -> anyhow::Result<Connection> {
    let url = url::Url::parse(&value).map_err(|_| anyhow::anyhow!("invalid PostgreSQL URL"))?;
    ensure!(
        matches!(url.scheme(), "postgres" | "postgresql")
            && url.host_str().is_some()
            && url.path().len() > 1,
        "explicit PostgreSQL database URL required"
    );
    ensure!(
        url.query_pairs()
            .all(|(k, _)| !k.eq_ignore_ascii_case("password")),
        "use PostgreSQL URL userinfo for password"
    );
    Ok(Connection::Postgres(value))
}
impl Plan {
    fn from_env(driver: DatabaseDriver, request: &Request, root: &Path) -> anyhow::Result<Self> {
        let source = match driver {
            DatabaseDriver::Sqlite => sqlite(database_path()?)?,
            DatabaseDriver::Postgres => {
                postgres(configured_secret("DATABASE_URL")?.context("source URL required")?)?
            }
        };
        let destination = match request {
            Request::Migrate => Destination::Migrate(match driver {
                DatabaseDriver::Sqlite => {
                    let path = PathBuf::from(
                        optional_value("ALERA_WEB_ADMIN_TARGET_POSTGRES_URL_FILE")?
                            .context("configured target required")?,
                    );
                    ensure!(path.is_absolute(), "target must use absolute path");
                    live_diagnostics::regular_file(&path)?;
                    postgres(
                        super::secret_from_sources(
                            "ALERA_WEB_ADMIN_TARGET_POSTGRES_URL",
                            None,
                            Some(&path),
                        )?
                        .context("target URL required")?,
                    )?
                }
                DatabaseDriver::Postgres => {
                    let path = PathBuf::from(
                        optional_value("ALERA_WEB_ADMIN_TARGET_SQLITE_PATH")?
                            .context("configured target required")?,
                    );
                    ensure!(path.is_absolute(), "target must use absolute path");
                    sqlite(path)?
                }
            }),
            Request::Restore { backup_id } => {
                let Connection::Sqlite(source_path) = &source else {
                    anyhow::bail!("SQLite required");
                };
                let backup = if let Some(id) = backup_id.strip_prefix("manual:") {
                    let id = Uuid::parse_str(id)?;
                    ensure!(!id.is_nil(), "invalid backup id");
                    root.join("manual-backups")
                        .join(format!("backup-{id}.sqlite"))
                } else if let Some(id) = backup_id.strip_prefix("scheduled:") {
                    super::backup_schedule::resolve_snapshot(source_path, id)?
                } else {
                    anyhow::bail!("invalid backup identifier")
                };
                live_diagnostics::regular_file(&backup)?;
                let backup = fs::canonicalize(backup)?;
                ensure!(
                    &backup != source_path,
                    "backup must differ from active source"
                );
                Destination::Restore(backup)
            }
        };
        Ok(Self {
            source,
            destination,
        })
    }
    fn target_driver(&self) -> DatabaseDriver {
        match &self.destination {
            Destination::Migrate(target) => target.driver(),
            Destination::Restore(_) => DatabaseDriver::Sqlite,
        }
    }
    fn binding(&self) -> String {
        let mut hash = Sha256::new();
        hash.update(b"alera-maintenance-v1\0");
        hash.update(self.source.identity());
        hash.update([0]);
        match &self.destination {
            Destination::Migrate(target) => {
                hash.update(b"migrate\0");
                hash.update(target.identity());
            }
            Destination::Restore(path) => {
                hash.update(b"restore\0");
                hash.update(path.to_string_lossy().as_bytes());
            }
        }
        hex::encode(hash.finalize())
    }
    async fn migrate(&self, target: &Connection, dry: bool) -> anyhow::Result<Value> {
        let report = match (&self.source, target) {
            (Connection::Sqlite(path), Connection::Postgres(url)) => {
                let store = PrivatePostgresStore::open_existing(url).await?;
                let report = migration::sqlite_to_postgres(path, &store, dry).await;
                store.close().await;
                report?
            }
            (Connection::Postgres(url), Connection::Sqlite(path)) => {
                let store = PrivatePostgresStore::open_existing(url).await?;
                let report = migration::postgres_to_sqlite(&store, path, dry).await;
                store.close().await;
                report?
            }
            _ => anyhow::bail!("invalid migration direction"),
        };
        Ok(serde_json::to_value(report)?)
    }
}
