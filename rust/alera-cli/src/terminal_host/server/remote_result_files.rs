//! Where the files taken from other computers lie, and how far each one is.
use super::peer_files::{
    delete_peer_assignment_dir, is_reparse_or_symlink, peer_message_dir, read_outgoing_peer_chunk,
    PEER_FILES_DIR_NAME, PEER_FILES_PENDING_TTL_HOURS, PEER_FILES_RETENTION_DAYS,
};
use super::remote_results::coded;
use crate::terminal_host::host_error::HostResult;
use base64::Engine as _;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

const RECEIVED_DIR_NAME: &str = "peer-results";
#[derive(Clone, Default)]
pub(super) struct Progress {
    pub(super) running: bool,
    pub(super) received: u64,
    pub(super) size: u64,
    pub(super) problem: Option<String>,
}

/// The transfers of this run of the Host. What arrived is on the disk and goes
/// on from there after a restart.
#[derive(Clone, Default)]
pub(super) struct Fetches(Arc<Mutex<HashMap<String, Progress>>>);

impl Fetches {
    pub(super) fn entries(&self) -> std::sync::MutexGuard<'_, HashMap<String, Progress>> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// Where the files of one computer are kept here.
pub(super) fn received_base(runtime_dir: &Path, target: &str) -> PathBuf {
    let hash = hex::encode(Sha256::digest(target.as_bytes()));
    runtime_dir.join(RECEIVED_DIR_NAME).join(&hash[..16])
}

#[derive(Clone)]
pub(super) struct Place {
    pub(super) base: PathBuf,
    pub(super) command: String,
    pub(super) result: String,
}

impl Place {
    pub(super) fn key(&self) -> String {
        format!("{}/{}/{}", self.base.display(), self.command, self.result)
    }

    pub(super) fn dir(&self) -> Option<(PathBuf, PathBuf)> {
        peer_message_dir(&self.base, &self.command, &self.result, false).ok()
    }

    /// The whole file, once it arrived and was checked.
    pub(super) fn finished(&self) -> Option<(PathBuf, u64)> {
        let (_, dir) = self.dir()?;
        std::fs::read_dir(dir).ok()?.flatten().find_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let meta = std::fs::symlink_metadata(entry.path()).ok()?;
            let file = meta.is_file() && !is_reparse_or_symlink(&meta);
            (file && !name.starts_with('.')).then(|| (entry.path(), meta.len()))
        })
    }

    pub(super) fn part(&self) -> Option<PathBuf> {
        let (_, dir) = self.dir()?;
        Some(dir.join(format!(".{}.part", self.result)))
    }

    pub(super) fn part_length(&self) -> u64 {
        let meta = self
            .part()
            .and_then(|part| std::fs::symlink_metadata(part).ok());
        meta.filter(|meta| meta.is_file())
            .map_or(0, |meta| meta.len())
    }

    pub(super) fn drop_part(&self) {
        if let Some(part) = self.part() {
            let _ = std::fs::remove_file(part);
        }
    }
}

/// Opening one of these can run it.
const RUNNABLE: [&str; 44] = [
    "exe",
    "com",
    "msi",
    "msp",
    "msix",
    "appx",
    "bat",
    "cmd",
    "ps1",
    "psm1",
    "vbs",
    "vbe",
    "js",
    "jse",
    "wsf",
    "wsh",
    "hta",
    "scr",
    "pif",
    "cpl",
    "jar",
    "lnk",
    "url",
    "scf",
    "inf",
    "reg",
    "application",
    "appref-ms",
    "sh",
    "bash",
    "zsh",
    "command",
    "app",
    "desktop",
    "run",
    "apk",
    "dmg",
    "pkg",
    "appimage",
    "py",
    "pyw",
    "docm",
    "xlsm",
    "pptm",
];

/// Told so that the apps only show it in its folder.
pub(super) fn is_runnable_name(name: &str) -> bool {
    let kind = name.rsplit_once('.').map_or("", |(_, kind)| kind);
    RUNNABLE.contains(&kind.to_ascii_lowercase().as_str())
}

/// Also a program or a script under another name.
fn is_runnable(path: &Path) -> bool {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    if is_runnable_name(&name) {
        return true;
    }
    let mut start = [0; 4];
    let read = std::fs::File::open(path)
        .and_then(|mut file| std::io::Read::read(&mut file, &mut start))
        .unwrap_or(0);
    let start = &start[..read];
    start.starts_with(b"MZ") || start.starts_with(b"#!") || start == b"\x7fELF"
}

/// `path` is told to the apps of this computer only.
pub(super) fn local_state(place: &Place, fetches: &Fetches, phone: bool) -> Value {
    let running = fetches.entries().get(&place.key()).cloned();
    if let Some((path, size)) = place.finished() {
        let mut told = json!({"state":"ready","receivedBytes":size,"size":size,
            "name":path.file_name().map(|name| name.to_string_lossy().into_owned()),
            "problem":null,"runnable":is_runnable(&path)});
        if !phone {
            told["path"] = json!(path.to_string_lossy());
        }
        return told;
    }
    match running {
        Some(progress) => {
            let state = match (progress.running, &progress.problem) {
                (true, _) => "fetching",
                (false, Some(_)) => "failed",
                (false, None) => "none",
            };
            json!({"state":state,"receivedBytes":progress.received,"size":progress.size,
                "problem":progress.problem})
        }
        None => json!({"state":"none","receivedBytes":place.part_length(),"problem":null}),
    }
}

pub(super) fn read_here(place: &Place, offset: u64) -> HostResult<Value> {
    let (path, size) = place.finished().ok_or_else(|| coded("not_fetched"))?;
    let path = dunce::canonicalize(path).map_err(|_| coded("not_fetched"))?;
    let root = dunce::canonicalize(&place.base).map_err(|_| coded("not_fetched"))?;
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned());
    let name = name.ok_or_else(|| coded("not_fetched"))?;
    let bytes = read_outgoing_peer_chunk(&name, &path, Some(&root), size, offset).map_err(coded)?;
    Ok(json!({"name":name,"size":size,"offset":offset,
        "data":base64::engine::general_purpose::STANDARD.encode(bytes)}))
}

/// Where the folder truly lies, when it is one and no link.
fn plain_folder(path: &Path) -> Option<PathBuf> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    let plain = meta.is_dir() && !is_reparse_or_symlink(&meta);
    plain.then(|| dunce::canonicalize(path).ok())?
}

/// Folders of files copied here go after seven days, one without a whole file
/// after a day.
pub(super) fn cleanup_received(runtime_dir: &Path) {
    let day = Duration::from_secs(60 * 60 * 24);
    // Nothing is deleted through a link, which may lead anywhere.
    let Some(received) = plain_folder(&runtime_dir.join(RECEIVED_DIR_NAME)) else {
        return;
    };
    let Ok(computers) = std::fs::read_dir(&received) else {
        return;
    };
    for computer in computers.flatten() {
        let Some(base) = plain_folder(&computer.path()) else {
            continue;
        };
        if !base.starts_with(&received) {
            continue;
        }
        let Ok(works) = std::fs::read_dir(base.join(PEER_FILES_DIR_NAME)) else {
            continue;
        };
        for work in works.flatten() {
            let (newest, whole) = newest_file(&work.path());
            let keep = match whole {
                true => day * PEER_FILES_RETENTION_DAYS as u32,
                false => Duration::from_secs(PEER_FILES_PENDING_TTL_HOURS as u64 * 60 * 60),
            };
            let age = SystemTime::now().duration_since(newest);
            if age.is_ok_and(|age| age > keep) {
                delete_peer_assignment_dir(&base, &work.file_name().to_string_lossy());
            }
        }
    }
}

/// The newest change below, and whether any file there is whole.
fn newest_file(folder: &Path) -> (SystemTime, bool) {
    let mut newest = SystemTime::UNIX_EPOCH;
    let mut whole = false;
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let Ok(meta) = std::fs::symlink_metadata(entry.path()) else {
            continue;
        };
        let (at, finished) = if meta.is_dir() && !is_reparse_or_symlink(&meta) {
            newest_file(&entry.path())
        } else {
            let part = entry.file_name().to_string_lossy().starts_with('.');
            (meta.modified().unwrap_or(SystemTime::UNIX_EPOCH), !part)
        };
        newest = newest.max(at);
        whole |= finished;
    }
    (newest, whole)
}

#[cfg(test)]
#[path = "remote_result_files_tests.rs"]
mod tests;
