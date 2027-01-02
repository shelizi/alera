//! Streams outgoing attachments from this computer (A) to another computer (B)
//! in chunks over short encrypted peer connections.
use super::peer_access_requests::peer_failure;
use super::peer_files::{
    prepare_outgoing_peer_file, read_outgoing_peer_chunk, sanitize_peer_filename,
    PEER_FILES_MAX_PER_MESSAGE,
};
use super::peer_task::AttachmentManifest;
use super::remote_work::{checked_page, key, never_came};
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
use std::time::Duration;
use tokio::sync::mpsc::WeakUnboundedSender;
use tokio::time::Instant;

/// Keep per-connection request counts well below HostPeer's 240-request limit
/// and finish before the 120-second grant expires.
const CHUNKS_PER_CONNECTION: usize = 64;

/// Work is asked about by one question after the other for each computer.
const TURN_AFTER: Duration = Duration::from_millis(100);
const TURN_WITHIN: Duration = Duration::from_secs(60);

/// The computers that are being asked about their work right now.
fn asked() -> &'static Mutex<HashSet<String>> {
    static ALL: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    ALL.get_or_init(Mutex::default)
}

pub(super) struct AskTurn(String);

impl Drop for AskTurn {
    fn drop(&mut self) {
        let mut all = asked().lock().unwrap_or_else(|p| p.into_inner());
        all.remove(&self.0);
    }
}

/// None when files are on their way there, because a question would cut them
/// off.
pub(super) async fn ask_turn(target_key: &str) -> Option<AskTurn> {
    let until = Instant::now() + TURN_WITHIN;
    loop {
        {
            // Held while the files are looked at, so both cannot begin at once.
            let mut all = asked().lock().unwrap_or_else(|p| p.into_inner());
            if sends_to(target_key) {
                return None;
            }
            if all.insert(target_key.to_owned()) {
                return Some(AskTurn(target_key.to_owned()));
            }
        }
        if Instant::now() >= until {
            return None;
        }
        tokio::time::sleep(TURN_AFTER).await;
    }
}

/// No new question begins once the files are noted, so this only waits for one
/// that is under way.
async fn questions_ended(target_key: &str) {
    let until = Instant::now() + TURN_WITHIN;
    while Instant::now() < until {
        let busy = {
            let all = asked().lock().unwrap_or_else(|p| p.into_inner());
            all.contains(target_key)
        };
        if !busy {
            return;
        }
        tokio::time::sleep(TURN_AFTER).await;
    }
}

/// Which message has files on their way right now, and to which computer.
fn in_flight() -> &'static Mutex<HashMap<String, String>> {
    static ALL: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    ALL.get_or_init(Mutex::default)
}

/// The relay keeps one connection to each computer, so any other request to it
/// would cut off the files.
pub(super) fn sends_to(target_key: &str) -> bool {
    let all = in_flight().lock().unwrap_or_else(|p| p.into_inner());
    all.values().any(|target| target == target_key)
}

pub(super) struct InFlightGuard(String);

impl InFlightGuard {
    pub(super) fn try_acquire(command: &str, target_key: &str) -> Option<Self> {
        let mut all = in_flight().lock().unwrap_or_else(|p| p.into_inner());
        if all.contains_key(command) {
            return None;
        }
        all.insert(command.to_owned(), target_key.to_owned());
        Some(Self(command.to_owned()))
    }
}

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        let mut all = in_flight().lock().unwrap_or_else(|p| p.into_inner());
        all.remove(&self.0);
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

pub type PreparedFiles = (Vec<AttachmentManifest>, Vec<NewRemoteOutgoingFile>);

pub(super) async fn prepare_outgoing_manifest(
    runtime_dir: PathBuf,
    command_id: String,
    attachments: Vec<RoomAttachment>,
) -> HostResult<PreparedFiles> {
    if attachments.len() > PEER_FILES_MAX_PER_MESSAGE {
        return Err(HostError::state(
            "A message can send at most 20 files to another computer.",
        ));
    }
    let prepared = tokio::task::spawn_blocking(move || {
        let mut used = HashSet::new();
        let mut manifests = Vec::with_capacity(attachments.len());
        let mut records = Vec::with_capacity(attachments.len());
        for (slot, attachment) in attachments.into_iter().enumerate() {
            let source_path = PathBuf::from(&attachment.path);
            let strip_root =
                upload_strip_root(&runtime_dir, attachment.id.as_deref(), &source_path);
            let info =
                prepare_outgoing_peer_file(&attachment.name, &source_path, strip_root.as_deref())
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
    // The apps show the user only a reason that comes without a code.
    prepared.map_err(|(name, code)| HostError::state(file_problem_message(&name, code)))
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

/// Whether the same files can go on later from where they stopped.
fn can_go_on(error: &PeerError) -> bool {
    match error {
        PeerError::Offline | PeerError::Busy | PeerError::ServerUnavailable => true,
        PeerError::Told(code) => matches!(code.as_str(), "unavailable" | "offset_mismatch"),
        _ => false,
    }
}

async fn open_file_peer(
    service: &AleraAccountService,
    store: &RuntimeStore,
    account: &str,
    target: &PeerTarget,
    target_key: &str,
) -> Result<PeerConnection, PeerError> {
    let mut peer =
        PeerConnection::open(service, &target.runtime_id, Some(&target.public_key)).await?;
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
        .is_some_and(|targets| {
            targets
                .iter()
                .any(|current| key(account, current) == target_key)
        });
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
/// chunks until B verifies all hashes and starts the Agent. `accepted`
/// is for a message B already waits for. Only that one goes on by itself.
#[allow(clippy::too_many_arguments)]
pub(super) async fn stream_remote_files(
    service: &AleraAccountService,
    store: &RuntimeStore,
    runtime_dir: PathBuf,
    account: &str,
    target: &PeerTarget,
    command_id: &str,
    body_json: &str,
    accepted: bool,
    inbox: &WeakUnboundedSender<ServerCommand>,
) {
    let target_key = key(account, target);
    let Some(_guard) = InFlightGuard::try_acquire(command_id, &target_key) else {
        return;
    };
    let body: Value = match serde_json::from_str(body_json) {
        Ok(body) => body,
        Err(_) => return,
    };
    let Ok(Some(work)) = store.remote_room_work(command_id).await else {
        return;
    };
    let mut attempt = work.attempt;
    questions_ended(&target_key).await;
    let mut peer = match open_file_peer(service, store, account, target, &target_key).await {
        Ok(peer) => peer,
        Err(error) => {
            // Before B accepts `peer.dispatch`, never queue a new dispatch (spec decision 5).
            if accepted && can_go_on(&error) {
                pause(store, command_id, None, inbox).await;
            } else {
                let message = (command_id, attempt);
                fail(store, &target_key, message, None, &error, inbox).await;
            }
            return;
        }
    };
    // Stopped before it left, so the other computer must not get it now.
    let stopped = store.remote_room_work(command_id).await;
    if stopped.ok().flatten().is_none_or(|work| work.stopping) {
        peer.close().await;
        let _ = store.settle_remote_room_work(command_id, None, None).await;
        notify(inbox);
        return;
    }
    attempt = match store.begin_remote_send(&target_key, command_id).await {
        Ok(attempt) => attempt,
        Err(error) => {
            tracing::warn!("files for another computer were not sent: {error}");
            peer.close().await;
            return;
        }
    };
    let message = (command_id, attempt);
    let dispatch_reply = match peer.request("peer.dispatch", body).await {
        Ok(reply) if reply["modelRefused"].is_string() => {
            peer.close().await;
            let why = reply["modelRefused"].as_str().unwrap_or_default();
            let why = super::remote_agent_models::refusal_words(why);
            fail_message(store, &target_key, message, &why).await;
            notify(inbox);
            return;
        }
        Ok(reply) => reply,
        Err(error) => {
            peer.close().await;
            let refused = match &error {
                PeerError::Told(code) => never_came("peer.dispatch", code),
                _ => false,
            };
            if matches!(&error, PeerError::Told(code) if code == "source_changed") {
                let _ = store.remote_out_of_reach(&target_key, command_id).await;
            }
            if refused {
                fail(store, &target_key, message, None, &error, inbox).await;
            } else if accepted && can_go_on(&error) {
                pause(store, command_id, None, inbox).await;
            } else {
                // It may have arrived. The next look at B tells.
                let problem = words(&peer_failure(&error));
                settle(store, command_id, &problem).await;
                notify(inbox);
            }
            return;
        }
    };
    // If B already started or ended this command, sync events and finish.
    if dispatch_reply["awaitingFiles"] != true {
        let Some((events, _)) = checked_page(&dispatch_reply, 0) else {
            peer.close().await;
            let problem = words(&peer_failure(&PeerError::InvalidAnswer));
            settle(store, command_id, &problem).await;
            notify(inbox);
            return;
        };
        let _ = store
            .save_remote_events(&target_key, command_id, 0, events)
            .await;
        let _ = store.set_remote_room_contact(command_id, None, None).await;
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

    let _ = store.set_remote_room_contact(command_id, None, None).await;
    let upload = Upload {
        service,
        store,
        runtime_dir: &runtime_dir,
        account,
        target,
        target_key: &target_key,
        message,
        work: command_id,
        inbox,
    };
    upload.all(&dispatch_reply, &mut peer).await;
    peer.close().await;
    notify(inbox);
}

pub(super) struct Upload<'a> {
    pub(super) service: &'a AleraAccountService,
    pub(super) store: &'a RuntimeStore,
    pub(super) runtime_dir: &'a Path,
    pub(super) account: &'a str,
    pub(super) target: &'a PeerTarget,
    pub(super) target_key: &'a str,
    /// The ID the files were sent under, and how often it was sent.
    pub(super) message: (&'a str, i64),
    /// The work, which is another ID for a later message.
    pub(super) work: &'a str,
    pub(super) inbox: &'a WeakUnboundedSender<ServerCommand>,
}

impl Upload<'_> {
    /// Sends what `reply` says is missing. False when it stopped before the
    /// end. The files say why.
    pub(super) async fn all(&self, reply: &Value, peer: &mut PeerConnection) -> bool {
        let Self {
            service,
            store,
            runtime_dir,
            account,
            target,
            target_key,
            message,
            work,
            inbox,
        } = *self;
        let command_id = message.0;
        let progress = parse_remote_progress(reply);
        let mut files = match store.remote_outgoing_files(command_id).await {
            Ok(files) => files,
            Err(_) => return false,
        };
        let mut sent_on_conn = 0usize;
        let mut retried_hashes: HashSet<String> = HashSet::new();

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
            if offset >= file.expected_size {
                let error = PeerError::InvalidAnswer;
                interrupted(store, target_key, message, file, 0, &error, inbox).await;
                return false;
            }
            if !upload_one_file(
                service,
                store,
                runtime_dir,
                account,
                target,
                target_key,
                message,
                work,
                file,
                &mut offset,
                peer,
                &mut sent_on_conn,
                &mut retried_hashes,
                inbox,
            )
            .await
            {
                return false;
            }
        }
        true
    }
}

/// An answer that goes back would have the same part sent forever, and one that
/// goes too far would call a file sent that is not.
fn next_offset(reply: &Value, sent: u64, size: u64) -> Option<u64> {
    let received = reply["receivedBytes"].as_u64()?;
    (received == sent && received < size).then_some(received)
}

#[allow(clippy::too_many_arguments)]
async fn upload_one_file(
    service: &AleraAccountService,
    store: &RuntimeStore,
    runtime_dir: &Path,
    account: &str,
    target: &PeerTarget,
    target_key: &str,
    message: (&str, i64),
    work: &str,
    file: &RemoteOutgoingFile,
    offset: &mut u64,
    peer: &mut PeerConnection,
    sent_on_conn: &mut usize,
    retried_hashes: &mut HashSet<String>,
    inbox: &WeakUnboundedSender<ServerCommand>,
) -> bool {
    let (command_id, _) = message;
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
        // Nothing more leaves, and nothing reconnects, once the server was
        // changed or turned off.
        if !peer.relay_current() {
            let error = PeerError::RelayChanged;
            fail(
                store,
                target_key,
                message,
                Some((file, *offset)),
                &error,
                inbox,
            )
            .await;
            return false;
        }
        // Stop streaming promptly if the user cancelled locally.
        let stopped = store
            .remote_room_work(work)
            .await
            .ok()
            .flatten()
            .is_some_and(|work| work.stopping || work.state == "stopped");
        let given_up = work != command_id
            && store
                .remote_message_given_up(command_id)
                .await
                .unwrap_or(false);
        if stopped || given_up {
            // A later message goes on when the work could not be stopped.
            let state = if given_up || work == command_id {
                "cancelled"
            } else {
                "pending"
            };
            let _ = store
                .update_remote_outgoing_file(
                    command_id,
                    &file.file_id,
                    *offset,
                    state,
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
                        interrupted(store, target_key, message, file, *offset, &error, inbox).await;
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
            read_outgoing_peer_chunk(
                &name,
                &local_path,
                strip.as_deref(),
                expected_size,
                current_offset,
            )
        })
        .await;
        let data = match chunk {
            Ok(Ok(data)) => data,
            Ok(Err(code)) => {
                let problem = file_problem_message(&file.name, code);
                fail_file(store, target_key, message, file, &problem, *offset).await;
                return false;
            }
            Err(_) => {
                let problem = file_problem_message(&file.name, "read_failed");
                fail_file(store, target_key, message, file, &problem, *offset).await;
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
                interrupted(store, target_key, message, file, *offset, &error, inbox).await;
                return false;
            }
        };
        *sent_on_conn += 1;
        let ready = reply["state"] == "ready";
        if !ready {
            match next_offset(&reply, *offset + data.len() as u64, file.expected_size) {
                Some(next) => *offset = next,
                None => {
                    let error = PeerError::InvalidAnswer;
                    interrupted(store, target_key, message, file, *offset, &error, inbox).await;
                    return false;
                }
            }
        }
        if ready {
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
                // The next look asks for what is missing here.
                if let Some((events, _)) = checked_page(&reply, 0) {
                    let _ = store
                        .save_remote_events(target_key, command_id, 0, events)
                        .await;
                }
                let _ = store.set_remote_room_contact(command_id, None, None).await;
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

async fn settle(store: &RuntimeStore, command_id: &str, message: &str) {
    let settled = store.settle_remote_room_work(command_id, None, Some(message));
    if let Err(error) = settled.await {
        tracing::error!("a message to another computer was not settled: {error}");
    }
}

/// Only a message that waits for nothing any more can be sent again.
async fn fail_message(
    store: &RuntimeStore,
    target_key: &str,
    (command_id, attempt): (&str, i64),
    problem: &str,
) {
    let _ = store
        .remote_never_arrived(target_key, command_id, attempt)
        .await;
    settle(store, command_id, problem).await;
}

async fn fail_file(
    store: &RuntimeStore,
    target_key: &str,
    message: (&str, i64),
    file: &RemoteOutgoingFile,
    problem: &str,
    sent_bytes: u64,
) {
    let _ = store
        .update_remote_outgoing_file(
            message.0,
            &file.file_id,
            sent_bytes,
            "failed",
            Some(problem),
            Utc::now(),
        )
        .await;
    fail_message(store, target_key, message, problem).await;
}

async fn fail(
    store: &RuntimeStore,
    target_key: &str,
    message: (&str, i64),
    file: Option<(&RemoteOutgoingFile, u64)>,
    error: &PeerError,
    inbox: &WeakUnboundedSender<ServerCommand>,
) {
    if matches!(error, PeerError::Told(code) if super::remote_work::no_longer_accepted(code)) {
        let problem = words(&peer_failure(error));
        match store
            .refuse_remote_files(message.0, &problem, Utc::now())
            .await
        {
            Ok(true) => return notify(inbox),
            Ok(false) => {}
            Err(error) => tracing::warn!("files for another computer were not given up: {error}"),
        }
    }
    let problem = match (file, error) {
        (Some((file, _)), PeerError::Told(code)) if is_file_error_code(code) => {
            file_problem_message(&file.name, code)
        }
        _ => words(&peer_failure(error)),
    };
    match file {
        Some((file, sent)) => {
            fail_file(store, target_key, message, file, &problem, sent).await;
        }
        None => fail_message(store, target_key, message, &problem).await,
    }
    notify(inbox);
}

async fn pause(
    store: &RuntimeStore,
    command_id: &str,
    file: Option<(&RemoteOutgoingFile, u64)>,
    inbox: &WeakUnboundedSender<ServerCommand>,
) {
    if let Some((file, sent)) = file {
        let _ = store
            .update_remote_outgoing_file(
                command_id,
                &file.file_id,
                sent,
                "pending",
                None,
                Utc::now(),
            )
            .await;
    }
    let note = "The other computer is not connected. File transfer paused.";
    let _ = store
        .set_remote_room_contact(command_id, None, Some(note))
        .await;
    notify(inbox);
}

async fn interrupted(
    store: &RuntimeStore,
    target_key: &str,
    message: (&str, i64),
    file: &RemoteOutgoingFile,
    sent: u64,
    error: &PeerError,
    inbox: &WeakUnboundedSender<ServerCommand>,
) {
    if can_go_on(error) {
        pause(store, message.0, Some((file, sent)), inbox).await;
    } else {
        fail(store, target_key, message, Some((file, sent)), error, inbox).await;
    }
}

#[cfg(test)]
#[path = "remote_files_tests.rs"]
mod tests;
