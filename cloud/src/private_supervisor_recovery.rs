//! Durable cutover boundary. A rollback is permitted only while no cooperating
//! process has been authorized to open the newly published target.
use super::{live_diagnostics, supervisor_profile::Profile};
use anyhow::{ensure, Context};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs::{self, File},
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Phase {
    Pending,
    Exposed,
    RolledBack,
    RollingBack,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Record {
    version: u8,
    target: Uuid,
    previous: Option<Profile>,
    phase: Phase,
    updated_at: i64,
}
fn path(root: &Path, target: &Profile) -> PathBuf {
    target.directory(root).join("recovery.json")
}
fn read(root: &Path, target: &Profile) -> anyhow::Result<Option<Record>> {
    let path = path(root, target);
    match fs::symlink_metadata(&path) {
        Ok(_) => live_diagnostics::regular_file(&path)?,
        Err(e) if e.kind() == ErrorKind::NotFound => {
            ensure!(
                !target.recovery_required(),
                "required activation recovery record missing; offline review required"
            );
            return Ok(None);
        }
        Err(e) => return Err(e.into()),
    }
    let mut bytes = Vec::new();
    File::open(path)?.take(32769).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 32768, "activation recovery record too large");
    let record: Record = serde_json::from_slice(&bytes)?;
    ensure!(
        record.version == 1
            && record.target == target.id()
            && record
                .previous
                .as_ref()
                .is_none_or(|p| p.id() != record.target),
        "invalid activation recovery record"
    );
    Ok(Some(record))
}
fn write(root: &Path, target: &Profile, record: &Record, replace: bool) -> anyhow::Result<()> {
    let dir = target.directory(root);
    live_diagnostics::private_directory(&dir)?;
    let mut file = tempfile::NamedTempFile::new_in(&dir)?;
    serde_json::to_writer(&mut file, record)?;
    file.write_all(b"\n")?;
    file.as_file().sync_all()?;
    let dest = path(root, target);
    if replace {
        file.persist(dest).map_err(|e| e.error)?;
    } else {
        file.persist_noclobber(dest).map_err(|e| e.error)?;
    }
    #[cfg(unix)]
    File::open(&dir)?.sync_all()?;
    Ok(())
}
fn advance(root: &Path, target: &Profile, record: &mut Record, phase: Phase) -> anyhow::Result<()> {
    record.phase = phase;
    record.updated_at = chrono::Utc::now().timestamp();
    write(root, target, record, true)
}
// Caller holds the exclusive maintenance fence, BEFORE publishing target.
pub(super) fn arm(root: &Path, target: &Profile, previous: Option<Profile>) -> anyhow::Result<()> {
    let record = Record {
        version: 1,
        target: target.id(),
        previous,
        phase: Phase::Pending,
        updated_at: chrono::Utc::now().timestamp(),
    };
    write(root, target, &record, false)
}
// Called under the normal shared/exclusive fence before any database opening.
// Old profiles from earlier releases have no exposure proof and cannot roll back.
pub(super) fn require_exposed(root: &Path, profile: &Profile) -> anyhow::Result<()> {
    if let Some(record) = read(root, profile)? {
        ensure!(
            record.phase == Phase::Exposed,
            "activation target is not released; use the supervisor recovery workflow"
        );
    }
    Ok(())
}
// Caller holds the exclusive maintenance fence. Commit this irreversible
// marker BEFORE spawning either child, even if its spawn subsequently fails.
pub(super) fn require_retryable(root: &Path, profile: &Profile) -> anyhow::Result<()> {
    if let Some(record) = read(root, profile)? {
        ensure!(
            matches!(record.phase, Phase::Pending | Phase::Exposed),
            "interrupted rollback must be completed or reviewed offline"
        );
    }
    Ok(())
}
pub(super) fn expose(root: &Path, target: &Profile) -> anyhow::Result<()> {
    if let Some(mut record) = read(root, target)? {
        match record.phase {
            Phase::Pending => advance(root, target, &mut record, Phase::Exposed)?,
            Phase::Exposed => {}
            Phase::RollingBack | Phase::RolledBack => {
                anyhow::bail!("activation rollback must be reviewed before starting")
            }
        }
    }
    Ok(())
}
pub(super) fn status(root: &Path, target: Option<&Profile>) -> anyhow::Result<Value> {
    let Some(target) = target else {
        return Ok(json!({"available":false,"reason":"noActiveProfile","rollbackAllowed":false}));
    };
    let Some(record) = read(root, target)? else {
        return Ok(
            json!({"available":false,"reason":"legacyOrBaselineProfile","rollbackAllowed":false,"activeJobId":target.id()}),
        );
    };
    Ok(
        json!({"available":true,"targetJobId":record.target,"phase":record.phase,
        "previousProfile":record.previous.as_ref().map(Profile::public),
        "rollbackAllowed":matches!(record.phase,Phase::Pending|Phase::RollingBack)&&record.previous.is_some(),
        "updatedAt":record.updated_at,"cooperativeOnly":true}),
    )
}
// Caller holds the supervisor ownership lock and exclusive maintenance fence.
// No arbitrary locator input. Never infer that a failed spawn means no writes.
pub(super) async fn rollback(root: &Path, target: &Profile) -> anyhow::Result<Value> {
    let mut record = read(root, target)?.context("no pre-exposure rollback record")?;
    ensure!(
        matches!(record.phase, Phase::Pending | Phase::RollingBack),
        "target may already have accepted writes; rollback forbidden"
    );
    let previous = record
        .previous
        .clone()
        .context("no protected previous profile; manual recovery required")?;
    require_exposed(root, &previous)?;
    let inventory = previous.inspect(root).await?;
    ensure!(
        inventory["rows"]["accounts"]
            .as_i64()
            .is_some_and(|n| n > 0),
        "previous database inventory unavailable or empty"
    );
    // Persist intent first. If interrupted, active locator is either the held
    // target (which cannot be opened), or the previous profile (review before
    // restart). The operator may never restore the target by retrying rollback.
    advance(root, target, &mut record, Phase::RollingBack)?;
    previous.publish(root)?;
    advance(root, target, &mut record, Phase::RolledBack)?;
    Ok(
        json!({"rolledBack":true,"previousProfile":previous.public(),"targetJobId":target.id(),"targetPreserved":true,"servicesStopped":true,"inventory":inventory["rows"]}),
    )
}

#[cfg(test)]
mod tests {
    use super::super::supervisor_profile::Locator;
    use super::*;
    #[test]
    fn exposure_is_irreversible_and_missing_history_is_not_proof() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let target = Profile::prepare(
            root,
            Uuid::new_v4(),
            Locator::sqlite(root.join("target.sqlite")),
        )
        .unwrap();
        let previous = Profile::prepare(
            root,
            Uuid::new_v4(),
            Locator::sqlite(root.join("source.sqlite")),
        )
        .unwrap();
        assert_eq!(
            status(root, Some(&target)).unwrap()["rollbackAllowed"],
            false
        );
        arm(root, &target, Some(previous)).unwrap();
        assert!(require_exposed(root, &target).is_err());
        assert_eq!(
            status(root, Some(&target)).unwrap()["rollbackAllowed"],
            true
        );
        assert!(arm(root, &target, None).is_err());
        expose(root, &target).unwrap();
        assert!(require_exposed(root, &target).is_ok());
        assert_eq!(
            status(root, Some(&target)).unwrap()["rollbackAllowed"],
            false
        );
        expose(root, &target).unwrap();
        assert_eq!(status(root, Some(&target)).unwrap()["phase"], "exposed");
    }
    #[test]
    fn new_profile_cannot_be_opened_when_required_recovery_record_is_missing() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let target = Profile::prepare(
            root,
            Uuid::new_v4(),
            Locator::sqlite(root.join("target.sqlite")),
        )
        .unwrap()
        .with_recovery();
        assert!(status(root, Some(&target)).is_err());
        assert!(require_exposed(root, &target).is_err());
        assert!(expose(root, &target).is_err());
        arm(root, &target, None).unwrap();
        assert!(require_exposed(root, &target).is_err());
        expose(root, &target).unwrap();
        assert!(require_exposed(root, &target).is_ok());
        fs::remove_file(path(root, &target)).unwrap();
        assert!(require_exposed(root, &target).is_err());
        assert!(expose(root, &target).is_err());
    }
}
