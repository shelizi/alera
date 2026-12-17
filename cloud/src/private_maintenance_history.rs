//! Immutable, bounded history of completed or reviewed maintenance jobs.
//! The current record is archived before its CAS replacement, never after.
use super::live_diagnostics;
use anyhow::{ensure, Context};
use serde_json::Value;
use std::{
    fs::{self, File},
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
};
use uuid::Uuid;

const DIRECTORY: &str = "maintenance-history";
const MAX: usize = 128;
const MAX_RECORD: u64 = 65536;

fn directory(root: &Path, create: bool) -> anyhow::Result<Option<PathBuf>> {
    let dir = root.join(DIRECTORY);
    match fs::symlink_metadata(&dir) {
        Ok(_) => {}
        Err(e) if e.kind() == ErrorKind::NotFound && !create => return Ok(None),
        Err(e) if e.kind() == ErrorKind::NotFound => {
            let mut builder = fs::DirBuilder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                builder.mode(0o700);
            }
            builder.recursive(false).create(&dir)?;
        }
        Err(e) => return Err(e.into()),
    }
    live_diagnostics::private_directory(&dir)?;
    Ok(Some(dir))
}
fn read(path: &Path, id: Uuid) -> anyhow::Result<Value> {
    live_diagnostics::regular_file(path)?;
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MAX_RECORD + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= MAX_RECORD,
        "maintenance history record exceeds limit"
    );
    let value: Value = serde_json::from_slice(&bytes)?;
    ensure!(
        value["id"] == id.to_string()
            && matches!(
                value["stage"].as_str(),
                Some("prepared" | "cancelled" | "reviewed")
            )
            && value["updatedAt"].as_i64().is_some(),
        "invalid archived maintenance job"
    );
    Ok(value)
}
fn list(dir: &Path) -> anyhow::Result<Vec<Value>> {
    let mut rows = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(id) = name
            .to_str()
            .and_then(|s| s.strip_suffix(".json"))
            .and_then(|s| Uuid::parse_str(s).ok())
        else {
            continue;
        };
        ensure!(
            !id.is_nil() && name.to_str() == Some(&format!("{id}.json")),
            "invalid archived maintenance identifier"
        );
        ensure!(
            rows.len() < MAX,
            "maintenance history limit exceeded; archive offline"
        );
        rows.push(read(&entry.path(), id)?);
    }
    rows.sort_by(|a, b| {
        (b["updatedAt"].as_i64(), b["id"].as_str())
            .cmp(&(a["updatedAt"].as_i64(), a["id"].as_str()))
    });
    Ok(rows)
}
pub(super) fn archive(root: &Path, id: Uuid, value: &Value) -> anyhow::Result<()> {
    ensure!(
        !id.is_nil()
            && value["id"] == id.to_string()
            && matches!(
                value["stage"].as_str(),
                Some("prepared" | "cancelled" | "reviewed")
            ),
        "only terminal jobs can be archived"
    );
    let dir = directory(root, true)?.context("maintenance history unavailable")?;
    let path = dir.join(format!("{id}.json"));
    match fs::symlink_metadata(&path) {
        Ok(_) => {
            ensure!(
                read(&path, id)? == *value,
                "archived maintenance job differs"
            );
            return Ok(());
        }
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    ensure!(
        list(&dir)?.len() < MAX,
        "maintenance history full; archive offline"
    );
    let bytes = serde_json::to_vec(value)?;
    ensure!(
        bytes.len() as u64 + 1 <= MAX_RECORD,
        "maintenance history record too large"
    );
    let mut file = tempfile::NamedTempFile::new_in(&dir)?;
    file.write_all(&bytes)?;
    file.write_all(b"\n")?;
    file.as_file().sync_all()?;
    file.persist_noclobber(path).map_err(|e| e.error)?;
    #[cfg(unix)]
    File::open(&dir)?.sync_all()?;
    Ok(())
}
pub(super) fn recent(root: &Path, current: Option<Uuid>) -> anyhow::Result<Value> {
    let mut rows = match directory(root, false)? {
        Some(dir) => list(&dir)?,
        None => Vec::new(),
    };
    // A crash between archiving and replacing the current record leaves an
    // idempotent duplicate. Display it only in the current-job section.
    rows.retain(|row| current.is_none_or(|id| row["id"] != id.to_string()));
    Ok(
        serde_json::json!({"entries":rows,"limit":MAX,"retention":"operatorArchive","immutable":true}),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn immutable_archive_and_duplicate_suppression() {
        let root = tempfile::tempdir().unwrap();
        let id = Uuid::new_v4();
        let job = serde_json::json!({"id":id,"stage":"cancelled","updatedAt":42});
        archive(root.path(), id, &job).unwrap();
        archive(root.path(), id, &job).unwrap();
        assert_eq!(
            recent(root.path(), None).unwrap()["entries"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert!(recent(root.path(), Some(id)).unwrap()["entries"]
            .as_array()
            .unwrap()
            .is_empty());
        let mut changed = job.clone();
        changed["updatedAt"] = serde_json::json!(43);
        assert!(archive(root.path(), id, &changed).is_err());
        let mut queued = job;
        queued["stage"] = serde_json::json!("queued");
        assert!(archive(root.path(), id, &queued).is_err());
    }
}
