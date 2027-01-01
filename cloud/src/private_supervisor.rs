//! Native, opt-in supervisor for exactly two private Cloud child processes.
//! It only activates a verified migrated DB after explicit local authorization.
use super::{
    live_diagnostics, maintenance_jobs, offline_fence, settings, supervisor_profile::Profile,
};
use crate::database::DatabaseDriver;
use anyhow::{ensure, Context};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};
use uuid::Uuid;

const STATE: &str = "supervisor.json";
const REQUEST: &str = "supervisor-request.json";
const LOCK: &str = "supervisor.lock";
const GENERATION: &str = "ALERA_PRIVATE_SUPERVISOR_GENERATION";
const HEARTBEAT_LIMIT: i64 = 20;
const STOP_TIMEOUT: Duration = Duration::from_secs(45);
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
enum Phase {
    Starting,
    Running,
    Stopping,
    Executing,
    Held,
    Stopped,
    NeedsReview,
}
impl Phase {
    fn live(self) -> bool {
        matches!(self, Self::Starting | Self::Running)
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Record {
    generation: Uuid,
    phase: Phase,
    heartbeat: i64,
    job_id: Option<Uuid>,
    #[serde(default)]
    switch_requested: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind", deny_unknown_fields)]
pub(super) enum Action {
    Restart,
    Maintenance {
        #[serde(rename = "jobId")]
        job_id: Uuid,
    },
    Switch {
        #[serde(rename = "jobId")]
        job_id: Uuid,
    },
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Request {
    generation: Uuid,
    action: Action,
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}
fn fresh(record: &Record) -> bool {
    (0..=HEARTBEAT_LIMIT).contains(&now().saturating_sub(record.heartbeat))
}
fn root() -> anyhow::Result<PathBuf> {
    ensure!(
        offline_fence::enabled()?,
        "supervisor requires the cooperative offline fence"
    );
    settings::root()?.context("supervisor state directory required")
}
fn read<T: serde::de::DeserializeOwned>(path: &Path) -> anyhow::Result<Option<T>> {
    match fs::symlink_metadata(path) {
        Ok(_) => live_diagnostics::regular_file(path)?,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    }
    let mut bytes = Vec::new();
    File::open(path)?.take(16385).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 16384, "supervisor record too large");
    Ok(Some(serde_json::from_slice(&bytes)?))
}
fn write<T: Serialize>(dir: &Path, name: &str, value: &T, replace: bool) -> anyhow::Result<()> {
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer(&mut tmp, value)?;
    tmp.write_all(b"\n")?;
    tmp.as_file().sync_all()?;
    if replace {
        tmp.persist(dir.join(name)).map_err(|e| e.error)?;
    } else {
        tmp.persist_noclobber(dir.join(name)).map_err(|e| e.error)?;
    }
    #[cfg(unix)]
    File::open(dir)?.sync_all()?;
    Ok(())
}
fn lock(dir: &Path) -> anyhow::Result<File> {
    let path = dir.join(LOCK);
    match fs::symlink_metadata(&path) {
        Ok(_) => live_diagnostics::regular_file(&path)?,
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(path)?;
    file.try_lock()
        .map_err(|_| anyhow::anyhow!("supervisor already active"))?;
    Ok(file)
}
fn save(dir: &Path, record: &mut Record, phase: Phase) -> anyhow::Result<()> {
    record.phase = phase;
    record.heartbeat = now();
    write(dir, STATE, record, true)
}
pub(super) fn status() -> anyhow::Result<Value> {
    if !offline_fence::enabled()? {
        return Ok(json!({"enabled":false,"state":null}));
    }
    let dir = root()?;
    let record: Option<Record> = read(&dir.join(STATE))?;
    let active = record
        .as_ref()
        .is_some_and(|r| r.phase == Phase::Running && fresh(r));
    let pending = read::<Request>(&dir.join(REQUEST))?.is_some();
    let profile = Profile::load(&dir)?;
    let recovery = super::supervisor_recovery::status(&dir, profile.as_ref())?;
    let profile = profile.map(|profile| profile.public());
    Ok(
        json!({"enabled":true,"state":record,"running":active,"requestPending":pending,"automaticCutover":true,"activeProfile":profile,"recovery":recovery}),
    )
}
pub(super) fn request(generation: Uuid, action: Action) -> anyhow::Result<Value> {
    let dir = root()?;
    let record: Record = read(&dir.join(STATE))?.context("supervisor is not active")?;
    ensure!(
        record.generation == generation && record.phase == Phase::Running && fresh(&record),
        "supervisor is not running or generation changed"
    );
    if let Action::Maintenance { job_id } | Action::Switch { job_id } = &action {
        let queue = maintenance_jobs::Queue::from_env()?.context("maintenance fence required")?;
        let state = queue.status()?;
        ensure!(
            state["job"]["id"] == job_id.to_string() && state["job"]["stage"] == "queued",
            "maintenance job is not queued"
        );
    }
    write(&dir, REQUEST, &Request { generation, action }, false)?;
    Ok(json!({"accepted":true,"generation":generation}))
}
pub(super) fn acknowledge(generation: Uuid) -> anyhow::Result<Value> {
    let dir = root()?;
    let _lock = lock(&dir)?;
    let _fence = offline_fence::acquire(true)?.context("maintenance fence required")?;
    let mut record: Record = read(&dir.join(STATE))?.context("no supervisor record")?;
    ensure!(
        record.generation == generation,
        "supervisor generation changed"
    );
    // Only an offline operator may acknowledge an interrupted or held run.
    ensure!(record.phase != Phase::Stopped, "supervisor already stopped");
    if let Some(profile) = Profile::load(&dir)? {
        super::supervisor_recovery::require_exposed(&dir, &profile)?;
    }
    if read::<Request>(&dir.join(REQUEST))?.is_some() {
        fs::remove_file(dir.join(REQUEST))?;
    }
    save(&dir, &mut record, Phase::Stopped)?;
    Ok(json!({"acknowledged":true,"generation":generation,"manualDatabaseReviewRequired":true}))
}
pub(super) async fn recover(
    generation: Uuid,
    target_id: Uuid,
    rollback: bool,
) -> anyhow::Result<Value> {
    let dir = root()?;
    let _lock = lock(&dir)?;
    let _fence = offline_fence::acquire(true)?.context("maintenance fence required")?;
    let mut record: Record = read(&dir.join(STATE))?.context("no supervisor record")?;
    ensure!(
        record.generation == generation && record.phase != Phase::Stopped,
        "supervisor generation changed or already acknowledged"
    );
    ensure!(
        read::<Request>(&dir.join(REQUEST))?.is_none(),
        "pending supervisor request requires offline review"
    );
    let profile = Profile::load(&dir)?.context("no active profile to recover")?;
    ensure!(
        profile.id() == target_id,
        "active profile changed; inspect current state"
    );
    let queue = maintenance_jobs::Queue::from_env()?.context("maintenance fence required")?;
    let job = queue.status()?;
    ensure!(
        job["job"].is_null()
            || matches!(
                job["job"]["stage"].as_str(),
                Some("prepared" | "reviewed" | "cancelled")
            ),
        "maintenance job requires separate review"
    );
    let report = if rollback {
        super::supervisor_recovery::rollback(&dir, &profile).await?
    } else {
        super::supervisor_recovery::require_retryable(&dir, &profile)?;
        let inventory = profile.inspect(&dir).await?;
        ensure!(
            inventory["rows"]["accounts"]
                .as_i64()
                .is_some_and(|n| n > 0),
            "active candidate has no accounts; requires offline repair"
        );
        // Do not release the target here: the next supervisor marks it
        // exposed only immediately before launching the first child.
        json!({"reviewedActive":true,"profile":profile.public(),"inventory":inventory["rows"],"servicesStopped":true,"startupHealthPending":true})
    };
    save(&dir, &mut record, Phase::Stopped)?;
    Ok(report)
}
pub(super) async fn child_shutdown() {
    let Some(raw) = std::env::var_os(GENERATION) else {
        std::future::pending::<()>().await;
        return;
    };
    let Some(generation) = raw.to_str().and_then(|s| Uuid::parse_str(s).ok()) else {
        return;
    };
    let Ok(dir) = root() else {
        return;
    };
    loop {
        let running = read::<Record>(&dir.join(STATE))
            .ok()
            .flatten()
            .is_some_and(|r| r.generation == generation && r.phase.live() && fresh(&r));
        if !running {
            return;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}
// Prevent independently starting the old service during supervised cutover.
pub(super) fn require_service_start() -> anyhow::Result<()> {
    if !offline_fence::enabled()? {
        return Ok(());
    }
    let dir = root()?;
    let Some(record) = read::<Record>(&dir.join(STATE))? else {
        return Ok(());
    };
    if record.phase == Phase::Stopped && std::env::var_os(GENERATION).is_none() {
        return Ok(());
    }
    let generation = std::env::var(GENERATION)
        .ok()
        .and_then(|value| Uuid::parse_str(&value).ok());
    ensure!(
        record.phase.live() && fresh(&record) && generation == Some(record.generation),
        "native supervisor owns or holds this deployment"
    );
    Ok(())
}
pub(super) fn authorize_activation(generation: Uuid, job_id: Uuid) -> anyhow::Result<()> {
    let dir = root()?;
    let record: Record = read(&dir.join(STATE))?.context("supervisor not configured")?;
    ensure!(
        record.generation == generation
            && record.job_id == Some(job_id)
            && record.phase == Phase::Executing
            && record.switch_requested,
        "no matching supervisor cutover authorization"
    );
    Ok(())
}
#[path = "private_supervisor_process.rs"]
mod process;
use process::{Children, Probes};

pub(super) async fn supervise(driver: DatabaseDriver) -> anyhow::Result<()> {
    ensure!(
        std::env::var_os(GENERATION).is_none(),
        "cannot start nested supervisor"
    );
    let dir = root()?;
    let _supervisor = lock(&dir)?;
    let previous: Option<Record> = read(&dir.join(STATE))?;
    ensure!(
        previous.is_none_or(|r| r.phase == Phase::Stopped),
        "prior supervisor state requires offline review and acknowledgement"
    );
    ensure!(
        read::<Request>(&dir.join(REQUEST))?.is_none(),
        "stale supervisor request requires offline review"
    );
    let queue = maintenance_jobs::Queue::from_env()?.context("maintenance fence required")?;
    let job = queue.status()?;
    ensure!(
        job["job"].is_null()
            || matches!(
                job["job"]["stage"].as_str(),
                Some("queued" | "cancelled" | "reviewed" | "prepared")
            ),
        "prior maintenance result requires review"
    );
    let probes = Probes::from_env()?;
    // Do not start alongside another cooperating service.
    drop(offline_fence::acquire(true)?.context("maintenance fence required")?);
    let mut record = Record {
        generation: Uuid::new_v4(),
        phase: Phase::Starting,
        heartbeat: now(),
        job_id: None,
        switch_requested: false,
    };
    let result = supervise_inner(driver, &dir, &probes, &mut record).await;
    if result.is_err() {
        let _ = save(&dir, &mut record, Phase::NeedsReview);
    }
    result
}
async fn run_job(
    dir: &Path,
    profile: Option<&Profile>,
    generation: Uuid,
    id: Uuid,
    activate: bool,
) -> anyhow::Result<()> {
    #[allow(clippy::disallowed_methods)] // The supervisor starts its own binary.
    let mut command = Command::new(std::env::current_exe()?);
    command.arg("private");
    if activate {
        command.args([
            "maintenance-run-activate",
            &id.to_string(),
            &generation.to_string(),
            "confirm-cutover-backed-up",
        ]);
    } else {
        command.args([
            "maintenance-run",
            &id.to_string(),
            "confirm-offline-backed-up",
        ]);
    }
    if let Some(profile) = profile {
        profile.apply(dir, &mut command)?;
    }
    command.stdin(Stdio::null());
    let mut child = command
        .spawn()
        .context("start constrained maintenance executor")?;
    loop {
        if let Some(status) = child.try_wait()? {
            ensure!(
                status.success(),
                "offline maintenance executor failed; inspect durable job state"
            );
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

async fn supervise_inner(
    driver: DatabaseDriver,
    dir: &Path,
    probes: &Probes,
    record: &mut Record,
) -> anyhow::Result<()> {
    let shutdown = super::os_shutdown_signal();
    tokio::pin!(shutdown);
    loop {
        let profile = Profile::load(dir)?;
        let active_driver = profile.as_ref().map_or(driver, Profile::driver);
        probes.available()?;
        if let Some(profile) = &profile {
            let _fence = offline_fence::acquire(true)?.context("maintenance fence required")?;
            super::supervisor_recovery::expose(dir, profile)?;
        }
        save(dir, record, Phase::Starting)?;
        let mut children = Children::spawn(record.generation, dir, profile.as_ref())?;
        probes.wait(dir, record, &mut children).await?;
        if profile.is_some() {
            probes.verify_active(active_driver).await?;
        }
        save(dir, record, Phase::Running)?;
        tracing::info!("Private supervisor: both services ready");
        let action = loop {
            ensure!(children.alive()?, "supervised service exited unexpectedly");
            if let Some(request) = read::<Request>(&dir.join(REQUEST))? {
                ensure!(
                    request.generation == record.generation,
                    "stale supervisor request"
                );
                break Some(request.action);
            }
            save(dir, record, Phase::Running)?;
            tokio::select! {
                _=&mut shutdown=>break None,
                _=tokio::time::sleep(Duration::from_secs(1))=>{}
            }
        };
        record.job_id = match &action {
            Some(Action::Maintenance { job_id } | Action::Switch { job_id }) => Some(*job_id),
            _ => None,
        };
        record.switch_requested = matches!(&action, Some(Action::Switch { .. }));
        save(dir, record, Phase::Stopping)?;
        children.stop().await?;
        // Neither child nor another cooperating CLI may still hold a shared
        // lock. The job runner subsequently acquires its own exclusive lock.
        drop(offline_fence::acquire(true)?.context("maintenance fence required")?);
        if action.is_some() {
            fs::remove_file(dir.join(REQUEST))?;
        }
        match action {
            None => {
                save(dir, record, Phase::Stopped)?;
                return Ok(());
            }
            Some(Action::Restart) => {
                // Fresh generation prevents stale request replay. Only a
                // settings restart, never a database switch.
                record.generation = Uuid::new_v4();
            }
            Some(Action::Maintenance { job_id }) => {
                save(dir, record, Phase::Executing)?;
                run_job(dir, profile.as_ref(), record.generation, job_id, false).await?;
                // Source must remain closed until a separate verified cutover.
                save(dir, record, Phase::Held)?;
                tracing::info!("Private maintenance prepared; services remain stopped");
                return Ok(());
            }
            Some(Action::Switch { job_id }) => {
                save(dir, record, Phase::Executing)?;
                run_job(dir, profile.as_ref(), record.generation, job_id, true).await?;
                let activated = Profile::load(dir)?
                    .context("activation profile missing after successful job")?;
                ensure!(
                    activated.public()["jobId"] == job_id.to_string(),
                    "activation profile job mismatch"
                );
                // Never revert after a child could have accepted new writes.
                record.generation = Uuid::new_v4();
                record.switch_requested = false;
            }
        }
    }
}
