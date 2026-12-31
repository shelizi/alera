//! Takes one file from another computer, in parts and over as many
//! connections as it needs.
use super::peer_access_requests::peer_failure;
use super::peer_files::{
    is_reparse_or_symlink, is_secret_peer_file, is_sha256_hex, sanitize_peer_filename,
    write_peer_chunk_and_maybe_finalize, IncomingChunk, PART_LOST, PEER_FILES_SOURCE_QUOTA_BYTES,
    PEER_FILE_CHUNK_BYTES, PEER_FILE_MAX_BYTES,
};
use super::remote_files::ask_turn;
use super::remote_result_files::{local_state, Fetches, Place, Progress};
use super::remote_results::{coded, connect, told_failure, Source};
use super::remote_work::key;
use super::ServerCommand;
use crate::terminal_host::host_error::HostResult;
use crate::terminal_host::peer_access::connection::{PeerConnection, PeerError};
use base64::Engine as _;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::Path;
use std::time::Duration;

/// Connections in a row that brought nothing before the transfer is given up.
const MAX_IDLE_TRIES: u32 = 3;

pub(super) fn stored_bytes(folder: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return 0;
    };
    let size = |entry: std::fs::DirEntry| match std::fs::symlink_metadata(entry.path()) {
        Ok(meta) if is_reparse_or_symlink(&meta) => 0,
        Ok(meta) if meta.is_dir() => stored_bytes(&entry.path()),
        Ok(meta) => meta.len(),
        Err(_) => 0,
    };
    entries.flatten().map(size).sum()
}

/// What one part of the answer holds.
pub(super) struct Part {
    pub(super) name: String,
    pub(super) size: u64,
    pub(super) sha256: Option<String>,
    pub(super) bytes: Vec<u8>,
}

pub(super) fn part_of(told: &Value, result: &str, offset: u64) -> Option<Part> {
    let size = told["size"].as_u64()?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(told["data"].as_str()?)
        .ok()?;
    let sha256 = told["sha256"].as_str().filter(|sha| is_sha256_hex(sha));
    let fits = told["resultId"] == result
        && told["offset"] == offset
        && !bytes.is_empty()
        && bytes.len() <= PEER_FILE_CHUNK_BYTES
        && offset.checked_add(bytes.len() as u64)? <= size;
    let name = sanitize_peer_filename(told["name"].as_str()?, &mut HashSet::new());
    fits.then(|| Part {
        name,
        size,
        sha256: sha256.map(str::to_owned),
        bytes,
    })
}

pub(super) async fn still_paired(source: &Source) -> bool {
    let target = key(&source.account, &source.target);
    let known = source.store.peer_targets(&source.account).await;
    known.is_ok_and(|all| all.iter().any(|it| key(&source.account, it) == target))
}

/// Takes parts over one connection until the file is there.
pub(super) async fn take(
    source: &Source,
    peer: &mut PeerConnection,
    place: &Place,
    fetches: &Fetches,
    expected: &mut Option<(String, u64, String)>,
) -> Result<(), PeerError> {
    let refused = |code: &str| PeerError::Told(code.to_owned());
    let mut first = true;
    loop {
        if !still_paired(source).await {
            return Err(refused("not_approved"));
        }
        let offset = place.part_length();
        let body = json!({"commandId":place.command,"resultId":place.result,
            "offset":offset,"hash":first});
        let told = peer.request("peer.fetch", body).await;
        // What is here is longer than the file, so it is not a start of it.
        if offset > 0 && matches!(&told, Err(PeerError::Told(code)) if code == "invalid_request") {
            place.drop_part();
            continue;
        }
        let part = part_of(&told?, &place.result, offset).ok_or(PeerError::InvalidAnswer)?;
        if first {
            let sha256 = part.sha256.clone().ok_or(PeerError::InvalidAnswer)?;
            if part.size > PEER_FILE_MAX_BYTES {
                return Err(refused("file_too_large"));
            }
            if is_secret_peer_file(&part.name, None, None) {
                return Err(refused("secret_file"));
            }
            let base = place.base.clone();
            let used = tokio::task::spawn_blocking(move || stored_bytes(&base)).await;
            let used = used.map_err(|_| refused("storage_unavailable"))?;
            if used.saturating_add(part.size - offset) > PEER_FILES_SOURCE_QUOTA_BYTES {
                return Err(refused("storage_full"));
            }
            *expected = Some((part.name.clone(), part.size, sha256));
            first = false;
        }
        let (name, size, sha256) = expected.clone().ok_or(PeerError::InvalidAnswer)?;
        if part.size != size {
            return Err(refused("file_changed"));
        }
        let at = place.clone();
        let written = tokio::task::spawn_blocking(move || {
            write_peer_chunk_and_maybe_finalize(IncomingChunk {
                runtime_dir: &at.base,
                assignment_id: &at.command,
                message_id: &at.result,
                file_id: &at.result,
                safe_name: &name,
                expected_size: size,
                expected_sha256: &sha256,
                db_received: offset,
                offset,
                bytes: &part.bytes,
            })
        });
        let written = written.await.map_err(|_| refused("storage_unavailable"))?;
        let outcome = match written {
            Ok(outcome) => outcome,
            Err(PART_LOST) => continue,
            Err(code) => return Err(refused(code)),
        };
        fetches.entries().insert(
            place.key(),
            Progress {
                running: true,
                received: outcome.received_bytes,
                size,
                problem: None,
            },
        );
        if outcome.ready {
            return Ok(());
        }
    }
}

/// Goes on over new connections, because one lasts two minutes and can be lost.
pub(super) async fn transfer(source: &Source, place: &Place, fetches: &Fetches) -> HostResult<()> {
    let mut idle = 0;
    let mut wrong = 0;
    let mut expected = None;
    loop {
        let before = place.part_length();
        let result = match ask_turn(&key(&source.account, &source.target)).await {
            Some(_turn) => match connect(&source.service, &source.account, &source.target).await {
                Ok(mut peer) => {
                    let taken = take(source, &mut peer, place, fetches, &mut expected).await;
                    peer.close().await;
                    taken
                }
                Err(error)
                    if !matches!(
                        error.error_code(),
                        Some("offline" | "busy" | "serverUnavailable")
                    ) =>
                {
                    return Err(error)
                }
                Err(_) => Err(PeerError::Offline),
            },
            None => Err(PeerError::Busy),
        };
        let error = match result {
            Ok(()) => return Ok(()),
            Err(error) => error,
        };
        match &error {
            PeerError::Offline | PeerError::Busy => {
                idle = if place.part_length() > before {
                    0
                } else {
                    idle + 1
                };
                if idle == MAX_IDLE_TRIES {
                    return Err(peer_failure(&error));
                }
            }
            // The parts did not make the file it said. Once from the start.
            PeerError::Told(code) if code == "hash_mismatch" && wrong == 0 => wrong += 1,
            _ => return Err(told_failure(&error)),
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
}

/// Answers at once with how far it is.
pub(super) fn start_transfer(
    source: Source,
    place: Place,
    fetches: Fetches,
    inbox: tokio::sync::mpsc::UnboundedSender<ServerCommand>,
    phone: bool,
) -> Value {
    if place.finished().is_some() {
        return local_state(&place, &fetches, phone);
    }
    {
        let mut entries = fetches.entries();
        if entries.get(&place.key()).is_some_and(|it| it.running) {
            drop(entries);
            return local_state(&place, &fetches, phone);
        }
        let received = place.part_length();
        entries.insert(
            place.key(),
            Progress {
                running: true,
                received,
                ..Default::default()
            },
        );
    }
    let told = local_state(&place, &fetches, phone);
    tokio::spawn(async move {
        let done = transfer(&source, &place, &fetches).await;
        {
            let mut entries = fetches.entries();
            let entry = entries.entry(place.key()).or_default();
            entry.running = false;
            entry.problem = done.err().map(|error| {
                error
                    .error_code()
                    .map_or_else(|| error.to_string(), str::to_owned)
            });
        }
        let _ = inbox.send(ServerCommand::RemoteWorkChanged);
    });
    told
}
