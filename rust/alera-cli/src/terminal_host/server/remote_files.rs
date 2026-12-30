//! Streams outgoing attachments from this computer (A) to another computer (B)
//! in 512 KiB chunks over short encrypted peer connections.
use super::peer_access_requests::peer_failure;
use super::peer_files::{
    prepare_outgoing_peer_file, read_outgoing_peer_chunk, sanitize_peer_filename,
    PEER_FILES_MAX_PER_MESSAGE,
};
use super::peer_work::AttachmentManifest;
use super::remote_work::key;
use super::ServerCommand;
use crate::mobile_access::host_name;
use crate::terminal_host::alera_account::AleraAccountService;
use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::peer_access::connection::{PeerConnection, PeerError};
use alera_core::runtime::{
    NewRemoteOutgoingFile, PeerTarget, RemoteOutgoingFile, RoomAttachment, RuntimeStore,
};
use base64::Engine as _;
use chrono::Utc;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use tokio::sync::mpsc::WeakUnboundedSender;

/// Keep per-connection request counts well below HostPeer's 240-request limit
/// and finish before the 120-second grant expires.
const CHUNKS_PER_CONNECTION: usize = 64;

fn in_flight() -> &'static Mutex<HashSet<String>> {
    static SET: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    SET.get_or_init(|| Mutex::new(HashSet::new()))
}

struct InFlightGuard(String);

impl InFlightGuard {
    fn try_acquire(command: &str) -> Option<Self> {
        let mut set = in_flight().lock().unwrap_or_else(|p| p.into_inner());
        if set.insert(command.to_owned()) {
            Some(Self(command.to_owned()))
        } else {
            None
        }
    }
}

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        let mut set = in_flight().lock().unwrap_or_else(|p| p.into_inner());
        set.remove(&self.0);
    }
}

pub(super) fn file_problem_message(name: &str, code: &str) -> String {
    match code {
        "file_too_large" => format!("{name} is larger than 25 MB and cannot be sent."),
        "empty_file" => format!("{name} is empty and cannot be sent."),
        "secret_file" => format!("{name} looks like a secret file and was not sent."),
        "file_missing" => format!("{name} no longer exists."),
        "file_changed" => format!("{name} changed while it was being sent. Send it again."),
        "storage_full" => {
            format!("The other computer does not have enough storage space for {name}.")
        }
        "hash_mismatch" => format!("{name} could not be verified after transfer."),
        "invalid_path" => format!("{name} is not a regular file that can be sent."),
        "read_failed" => format!("{name} could not be read."),
        _ => format!("{name} could not be sent."),
    }
}

fn is_file_error_code(code: &str) -> bool {
    matches!(
        code,
        "file_too_large"
            | "empty_file"
            | "secret_file"
            | "file_missing"
            | "file_changed"
            | "storage_full"
            | "hash_mismatch"
            | "invalid_path"
            | "read_failed"
            | "file_rejected"
    )
}

fn upload_strip_root(runtime_dir: &Path, upload_id: Option<&str>, path: &Path) -> Option<PathBuf> {
    let _id = upload_id?;
    let bots_root = runtime_dir.join("management_bots");
    if path.starts_with(&bots_root) {
        return Some(bots_root);
    }
    let parent = path.parent()?.parent()?.parent()?;
    if parent.starts_with(runtime_dir) {
        return Some(parent.to_path_buf());
    }
    None
}

/// The same for a repeated request, which is then known as the same message.
fn file_id(command: &str, slot: usize) -> String {
    let digest = Sha256::digest(format!("{command}/{slot}"));
    let bytes = std::array::from_fn(|index| digest[index]);
    uuid::Uuid::from_bytes(bytes).to_string()
}

pub(super) async fn prepare_outgoing_manifest(
    runtime_dir: PathBuf,
    command_id: String,
    attachments: Vec<RoomAttachment>,
) -> HostResult<(Vec<AttachmentManifest>, Vec<NewRemoteOutgoingFile>)> {
    if attachments.len() > PEER_FILES_MAX_PER_MESSAGE {
        return Err(HostError::conflict(
            "too_many_files",
            "A message can send at most 20 files to another computer.",
            Value::Null,
        ));
    }
    let prepared = tokio::task::spawn_blocking(move || {
        let mut used = HashSet::new();
        let mut manifests = Vec::with_capacity(attachments.len());
        let mut records = Vec::with_capacity(attachments.len());
        for (slot, attachment) in attachments.into_iter().enumerate() {
            let source_path = PathBuf::from(&attachment.path);
            let strip_root = upload_strip_root(
                &runtime_dir,
                attachment.id.as_deref(),
                &source_path,
            );
            let info = prepare_outgoing_peer_file(
                &attachment.name,
                &source_path,
                strip_root.as_deref(),
            )
            .map_err(|code| (attachment.name.clone(), code))?;
            let safe_name = sanitize_peer_filename(&info.name, &mut used);
            let file_id = file_id(&command_id, slot);
            manifests.push(AttachmentManifest {
                file_id: file_id.clone(),
                name: safe_name.clone(),
                size: info.size,
                sha256: info.sha256.clone(),
            });
            records.push(NewRemoteOutgoingFile {
                command: command_id.clone(),
                file_id,
                slot: slot as i64,
                name: safe_name,
                local_path: info.path.to_string_lossy().into_owned(),
                upload_id: attachment.id,
                expected_size: info.size,
                expected_sha256: info.sha256,
                is_image: info.is_image,
            });
        }
        Ok::<_, (String, &'static str)>((manifests, records))
    })
    .await
    .map_err(|_| HostError::state("Files could not be prepared."))?;
    prepared.map_err(|(name, code)| {
        HostError::conflict(code, file_problem_message(&name, code), Value::Null)
    })
}

fn words(error: &HostError) -> String {
    match error {
        HostError::State(text)
        | HostError::Unauthorized(text)
        | HostError::Timeout(text)
        | HostError::Format(text)
        | HostError::Conflict { message: text, .. } => text.clone(),
    }
}

fn notify(inbox: &WeakUnboundedSender<ServerCommand>) {
    if let Some(inbox) = inbox.upgrade() {
        let _ = inbox.send(ServerCommand::RemoteWorkChanged);
    }
}

fn is_transient_peer_error(error: &PeerError) -> bool {
    matches!(
        error,
        PeerError::Offline | PeerError::Busy | PeerError::ServerUnavailable
    )
}

async fn open_file_peer(
    service: &AleraAccountService,
    store: &RuntimeStore,
    account: &str,
    target: &PeerTarget,
    target_key: &str,
) -> Result<PeerConnection, PeerError> {
    let mut peer = PeerConnection::open(service, &target.runtime_id, Some(&target.public_key)).await?;
    if peer.account_id != account || peer.hello(&host_name()).await? != "allowed" {
        peer.close().await;
        return Err(PeerError::Refused);
    }
    if !peer.supports_files() {
        peer.close().await;
        return Err(PeerError::Told("attachments_not_supported".into()));
    }
    let still_paired = store
        .peer_targets(account)
        .await
        .ok()
        .is_some_and(|targets| targets.iter().any(|current| key(account, current) == target_key));
    if !still_paired {
        peer.close().await;
        return Err(PeerError::Refused);
    }
    Ok(peer)
}

fn parse_remote_progress(reply: &Value) -> HashMap<String, (u64, String)> {
    let mut map = HashMap::new();
    for item in reply["files"].as_array().into_iter().flatten() {
        if let (Some(id), Some(bytes), Some(state)) = (
            item["fileId"].as_str(),
            item["receivedBytes"].as_u64(),
            item["state"].as_str(),
        ) {
            map.insert(id.to_owned(), (bytes, state.to_owned()));
        }
    }
    map
}

/// Sends `peer.dispatch` (idempotent) and streams every unfinished file in
/// 512 KiB chunks until B verifies all hashes and starts the Agent.
#[allow(clippy::too_many_arguments)]
pub(super) async fn stream_remote_files(
    service: &AleraAccountService,
    store: &RuntimeStore,
    runtime_dir: PathBuf,
    account: &str,
    target: &PeerTarget,
    command_id: &str,
    body_json: &str,
    inbox: &WeakUnboundedSender<ServerCommand>,
) {
    let Some(_guard) = InFlightGuard::try_acquire(command_id) else {
        return;
    };
    let target_key = key(account, target);
    let body: Value = match serde_json::from_str(body_json) {
        Ok(body) => body,
        Err(_) => return,
    };
    let mut peer = match open_file_peer(service, store, account, target, &target_key).await {
        Ok(peer) => peer,
        Err(error) => {
            // Before B accepts `peer.dispatch`, never queue a new dispatch (spec decision 5).
            handle_stream_error(store, command_id, &error, None, 0, false, inbox).await;
            return;
        }
    };
    let _ = store.remote_pending_state(&target_key, command_id, true).await;
    let dispatch_reply = match peer.request("peer.dispatch", body).await {
        Ok(reply) => reply,
        Err(error) => {
            peer.close().await;
            if is_transient_peer_error(&error) {
                let _ = store.remote_pending_state(&target_key, command_id, false).await;
            }
            handle_stream_error(store, command_id, &error, None, 0, false, inbox).await;
            return;
        }
    };
    // If B already started or ended this command, sync events and finish.
    if dispatch_reply["awaitingFiles"] != true {
        if let Some(events) = dispatch_reply["events"].as_array() {
            let _ = store.save_remote_events(&target_key, command_id, 0, events).await;
        }
        let _ = store.set_remote_room_contact(command_id, None).await;
        if let Ok(files) = store.remote_outgoing_files(command_id).await {
            for file in files {
                if file.state != "sent" {
                    let _ = store
                        .update_remote_outgoing_file(
                            command_id,
                            &file.file_id,
                            file.expected_size,
                            "sent",
                            None,
                            Utc::now(),
                        )
                        .await;
                }
            }
        }
        peer.close().await;
        notify(inbox);
        return;
    }

    let progress = parse_remote_progress(&dispatch_reply);
    let mut files = match store.remote_outgoing_files(command_id).await {
        Ok(files) => files,
        Err(_) => {
            peer.close().await;
            return;
        }
    };
    let mut sent_on_conn = 0usize;
    let mut retried_hashes: HashSet<String> = HashSet::new();
    let _ = store.set_remote_room_contact(command_id, None).await;

    for file in &mut files {
        if file.state == "sent" || file.state == "cancelled" {
            continue;
        }
        let (mut offset, remote_state) = progress
            .get(&file.file_id)
            .cloned()
            .unwrap_or((file.sent_bytes, file.state.clone()));
        if remote_state == "ready" {
            let _ = store
                .update_remote_outgoing_file(
                    command_id,
                    &file.file_id,
                    file.expected_size,
                    "sent",
                    None,
                    Utc::now(),
                )
                .await;
            notify(inbox);
            continue;
        }
        if !upload_one_file(
            service,
            store,
            &runtime_dir,
            account,
            target,
            &target_key,
            command_id,
            file,
            &mut offset,
            &mut peer,
            &mut sent_on_conn,
            &mut retried_hashes,
            inbox,
        )
        .await
        {
            peer.close().await;
            notify(inbox);
            return;
        }
    }
    peer.close().await;
    notify(inbox);
}

#[allow(clippy::too_many_arguments)]
async fn upload_one_file(
    service: &AleraAccountService,
    store: &RuntimeStore,
    runtime_dir: &Path,
    account: &str,
    target: &PeerTarget,
    target_key: &str,
    command_id: &str,
    file: &RemoteOutgoingFile,
    offset: &mut u64,
    peer: &mut PeerConnection,
    sent_on_conn: &mut usize,
    retried_hashes: &mut HashSet<String>,
    inbox: &WeakUnboundedSender<ServerCommand>,
) -> bool {
    let _ = store
        .update_remote_outgoing_file(
            command_id,
            &file.file_id,
            *offset,
            "sending",
            None,
            Utc::now(),
        )
        .await;
    notify(inbox);

    while *offset < file.expected_size {
        // Stop streaming promptly if the user cancelled locally.
        if store
            .remote_room_work(command_id)
            .await
            .ok()
            .flatten()
            .is_some_and(|work| work.stopping || work.state == "stopped")
        {
            let _ = store
                .update_remote_outgoing_file(
                    command_id,
                    &file.file_id,
                    *offset,
                    "cancelled",
                    None,
                    Utc::now(),
                )
                .await;
            return false;
        }
        if *sent_on_conn >= CHUNKS_PER_CONNECTION {
            let old = std::mem::replace(
                peer,
                match open_file_peer(service, store, account, target, target_key).await {
                    Ok(next) => next,
                    Err(error) => {
                        handle_stream_error(store, command_id, &error, Some(file), *offset, true, inbox).await;
                        return false;
                    }
                },
            );
            old.close().await;
            *sent_on_conn = 0;
        }
        let runtime = runtime_dir.to_path_buf();
        let name = file.name.clone();
        let local_path = PathBuf::from(&file.local_path);
        let upload_id = file.upload_id.clone();
        let expected_size = file.expected_size;
        let current_offset = *offset;
        let chunk = tokio::task::spawn_blocking(move || {
            let strip = upload_strip_root(&runtime, upload_id.as_deref(), &local_path);
            read_outgoing_peer_chunk(&name, &local_path, strip.as_deref(), expected_size, current_offset)
        })
        .await;
        let data = match chunk {
            Ok(Ok(data)) => data,
            Ok(Err(code)) => {
                let message = file_problem_message(&file.name, code);
                fail_file_and_message(store, command_id, file, &message, *offset).await;
                return false;
            }
            Err(_) => {
                let message = file_problem_message(&file.name, "read_failed");
                fail_file_and_message(store, command_id, file, &message, *offset).await;
                return false;
            }
        };
        let encoded = base64::engine::general_purpose::STANDARD.encode(&data);
        let payload = json!({
            "commandId": command_id,
            "fileId": file.file_id,
            "offset": *offset,
            "data": encoded,
        });
        let reply = match peer.request("peer.file", payload).await {
            Ok(reply) => reply,
            Err(PeerError::Told(code))
                if code == "hash_mismatch" && retried_hashes.insert(file.file_id.clone()) =>
            {
                // Retry once from offset 0 when B reports a hash mismatch.
                *offset = 0;
                let _ = store
                    .update_remote_outgoing_file(
                        command_id,
                        &file.file_id,
                        0,
                        "sending",
                        None,
                        Utc::now(),
                    )
                    .await;
                notify(inbox);
                continue;
            }
            Err(error) => {
                handle_stream_error(store, command_id, &error, Some(file), *offset, true, inbox).await;
                return false;
            }
        };
        *sent_on_conn += 1;
        let received = reply["receivedBytes"].as_u64().unwrap_or(*offset + data.len() as u64);
        *offset = received;
        if reply["state"] == "ready" {
            let _ = store
                .update_remote_outgoing_file(
                    command_id,
                    &file.file_id,
                    file.expected_size,
                    "sent",
                    None,
                    Utc::now(),
                )
                .await;
            if reply["started"] == true {
                if let Some(events) = reply["events"].as_array() {
                    let _ = store
                        .save_remote_events(target_key, command_id, 0, events)
                        .await;
                }
                let _ = store.set_remote_room_contact(command_id, None).await;
            }
            notify(inbox);
            return true;
        }
        let _ = store
            .update_remote_outgoing_file(
                command_id,
                &file.file_id,
                *offset,
                "sending",
                None,
                Utc::now(),
            )
            .await;
        notify(inbox);
    }
    true
}

async fn fail_file_and_message(
    store: &RuntimeStore,
    command_id: &str,
    file: &RemoteOutgoingFile,
    message: &str,
    sent_bytes: u64,
) {
    let _ = store
        .update_remote_outgoing_file(
            command_id,
            &file.file_id,
            sent_bytes,
            "failed",
            Some(message),
            Utc::now(),
        )
        .await;
    let _ = store
        .settle_remote_room_work(command_id, Some(message))
        .await;
}

async fn handle_stream_error(
    store: &RuntimeStore,
    command_id: &str,
    error: &PeerError,
    file: Option<&RemoteOutgoingFile>,
    current_offset: u64,
    pause_on_disconnect: bool,
    inbox: &WeakUnboundedSender<ServerCommand>,
) {
    if pause_on_disconnect && is_transient_peer_error(error) {
        let note = "The other computer is not connected. File transfer paused.";
        if let Some(file) = file {
            let _ = store
                .update_remote_outgoing_file(
                    command_id,
                    &file.file_id,
                    current_offset,
                    "pending",
                    None,
                    Utc::now(),
                )
                .await;
        }
        let _ = store.set_remote_room_contact(command_id, Some(note)).await;
        notify(inbox);
        return;
    }
    let message = match (file, error) {
        (Some(file), PeerError::Told(code)) if is_file_error_code(code) => {
            file_problem_message(&file.name, code)
        }
        _ => words(&peer_failure(error)),
    };
    if let Some(file) = file {
        fail_file_and_message(store, command_id, file, &message, current_offset).await;
    } else {
        let _ = store
            .settle_remote_room_work(command_id, Some(&message))
            .await;
    }
    notify(inbox);
}
