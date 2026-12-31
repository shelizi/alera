//! Files another computer sends. They are written and checked beside the server
//! actor, so a slow disk holds up nobody else. Only the actor stores what came
//! of it and starts the Agent.
use super::peer_files::{
    delete_peer_assignment_dir, is_canonical_uuid, remove_peer_part_file,
    write_peer_chunk_and_maybe_finalize, ChunkWriteOutcome, IncomingChunk, PART_LOST,
    PEER_FILE_CHUNK_BYTES,
};
use super::peer_work::{authorize, task};
use super::{ServerActor, ServerCommand};
use crate::terminal_host::peer_access::{scope::Catalog, PeerIdentity, Standing};
use alera_core::runtime::{PeerAuditEntry, PeerIncomingFile, RoomDelivery};
use base64::Engine as _;
use chrono::Utc;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::PathBuf;
use tokio::sync::oneshot::Sender;

pub type PeerReply = Sender<Result<Value, &'static str>>;

/// The tasks a part is written for right now. The parts of a task are written
/// one after the other, also when its computer connects again in between.
#[derive(Default)]
pub(super) struct PeerWrites(HashSet<String>);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct FileChunk {
    command_id: String,
    file_id: String,
    offset: u64,
    data: String,
}

#[derive(Clone)]
struct WrittenFor {
    peer: PeerIdentity,
    owner: String,
    file: PeerIncomingFile,
}

pub(super) struct PeerFileWrite {
    about: WrittenFor,
    runtime_dir: PathBuf,
    offset: u64,
    bytes: Vec<u8>,
}

pub struct PeerFileWritten {
    about: WrittenFor,
    outcome: Result<ChunkWriteOutcome, &'static str>,
}

pub(super) enum PeerFileStep {
    Told(Value),
    Write(Box<PeerFileWrite>),
}

impl PeerFileWrite {
    pub(super) async fn run(self) -> PeerFileWritten {
        let about = self.about.clone();
        let written = tokio::task::spawn_blocking(move || {
            let file = &self.about.file;
            let outcome = write_peer_chunk_and_maybe_finalize(IncomingChunk {
                runtime_dir: &self.runtime_dir,
                assignment_id: &file.assignment_id,
                message_id: &file.message_id,
                file_id: &file.file_id,
                safe_name: &file.safe_name,
                expected_size: file.expected_size,
                expected_sha256: &file.expected_sha256,
                db_received: file.received_bytes,
                offset: self.offset,
                bytes: &self.bytes,
            });
            if matches!(outcome, Err("hash_mismatch")) {
                remove_peer_part_file(
                    &self.runtime_dir,
                    &file.assignment_id,
                    &file.message_id,
                    &file.file_id,
                );
            }
            outcome
        });
        let outcome = written.await.unwrap_or(Err("storage_unavailable"));
        PeerFileWritten { about, outcome }
    }
}

/// What a file belongs to: a task that has not started, or a later message.
struct Place {
    assignment: String,
    project: String,
    /// Whether anything still waits for the file.
    waits: bool,
    /// Its message here, when it is not the task itself.
    message: Option<String>,
}

impl ServerActor {
    /// Looks at the permission as well, which may have changed since the last
    /// part.
    async fn peer_file_place(
        &self,
        owner: &str,
        command: &str,
        catalog: &Catalog,
    ) -> Result<Place, &'static str> {
        let store = &self.runtime_store;
        let unavailable = |_| "unavailable";
        let pending = store.peer_pending_dispatch(owner, command).await;
        if let Some(pending) = pending.map_err(unavailable)? {
            authorize_body(catalog, &pending.body)?;
            return Ok(Place {
                waits: pending.state == "waiting",
                assignment: pending.assignment_id,
                project: pending.project_id,
                message: None,
            });
        }
        let message = store.peer_message(owner, command).await;
        let message = message.map_err(unavailable)?.ok_or("not_found")?;
        let work = store.peer_command_of(&message.assignment).await;
        let (_, body) = work.map_err(unavailable)?.ok_or("not_found")?;
        authorize_body(catalog, &body)?;
        let shown = store.peer_message_in_room(&message.room).await;
        let shown = shown.map_err(unavailable)?.ok_or("not_found")?;
        Ok(Place {
            assignment: message.assignment,
            project: shown.project_id.unwrap_or_default(),
            waits: shown.delivery == Some(RoomDelivery::Queued),
            message: Some(message.room),
        })
    }

    pub(super) async fn take_peer_request(
        &mut self,
        peer: PeerIdentity,
        kind: &str,
        payload: Value,
        reply: PeerReply,
    ) {
        if kind == "peer.models" {
            self.answer_peer_models(peer, payload, reply).await;
            return;
        }
        if super::peer_results::is_result_request(kind) {
            self.answer_peer_results(peer, kind, payload, reply).await;
            return;
        }
        let (peer, payload, reply) = if kind == "peer.dispatch" {
            let Some(held) = self.hold_peer_dispatch(peer, payload, reply).await else {
                return;
            };
            held
        } else {
            (peer, payload, reply)
        };
        if kind != "peer.file" {
            let _ = reply.send(self.peer_work(peer, kind, payload).await);
            return;
        }
        match self.begin_peer_file(peer, payload).await {
            Err(code) => {
                let _ = reply.send(Err(code));
            }
            Ok(PeerFileStep::Told(told)) => {
                let _ = reply.send(Ok(told));
            }
            Ok(PeerFileStep::Write(write)) => {
                let inbox = self.inbox.clone();
                tokio::spawn(async move {
                    let written = Box::new(write.run().await);
                    let _ = inbox.send(ServerCommand::PeerFileWritten { written, reply });
                });
            }
        }
    }

    /// Nobody waits for it. What is left over goes with the next cleanup.
    pub(super) fn discard_peer_files(&self, assignment_id: String) {
        let runtime_dir = self.runtime_dir.clone();
        tokio::task::spawn_blocking(move || {
            delete_peer_assignment_dir(&runtime_dir, &assignment_id);
        });
    }

    /// The name of the computer and what it may do now.
    async fn peer_file_scope(
        &self,
        peer: &PeerIdentity,
    ) -> Result<(String, Catalog), &'static str> {
        self.peer_account_matches(peer).await?;
        let access = &self.account_push.peer_access;
        let Standing::Allowed(source) = access.standing(peer).await else {
            return Err("not_approved");
        };
        let catalog = access.catalog(&source).await.map_err(|_| "unavailable")?;
        Ok((source.name, catalog))
    }

    /// Checks one part. What it has to write is noted until `end_peer_file`.
    pub(super) async fn begin_peer_file(
        &mut self,
        peer: PeerIdentity,
        payload: Value,
    ) -> Result<PeerFileStep, &'static str> {
        let (_, catalog) = self.peer_file_scope(&peer).await?;
        let owner = json!([peer.account_id, peer.runtime_id, peer.public_key]).to_string();
        let chunk: FileChunk = serde_json::from_value(payload).map_err(|_| "invalid_request")?;
        if !is_canonical_uuid(&chunk.command_id) || !is_canonical_uuid(&chunk.file_id) {
            return Err("invalid_request");
        }
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(&chunk.data)
            .map_err(|_| "invalid_request")?;
        if bytes.is_empty() || bytes.len() > PEER_FILE_CHUNK_BYTES {
            return Err("invalid_request");
        }
        let store = self.runtime_store.clone();
        let place = self
            .peer_file_place(&owner, &chunk.command_id, &catalog)
            .await?;
        let now = Utc::now();
        let pending = store
            .peer_pending_dispatch(&owner, &chunk.command_id)
            .await
            .map_err(|_| "unavailable")?;
        let late = pending.filter(|it| it.state == "waiting" && it.expires_at <= now);
        if let Some(pending) = late {
            let expired = Some("attachments_expired");
            let ended = store
                .end_peer_pending_dispatch(&owner, &chunk.command_id, "failed", expired, now)
                .await;
            if let Ok(Some((assignment_id, _))) = ended {
                self.discard_peer_files(assignment_id);
                self.notice_room(Some(&pending.project_id));
            }
            return Err("attachments_expired");
        }
        let file = store
            .peer_incoming_file(&owner, &chunk.command_id, &chunk.file_id)
            .await
            .map_err(|_| "unavailable")?
            .ok_or("not_found")?;
        if file.state == "ready" {
            let told = self.answer_ready_file(&owner, &file, &catalog).await?;
            return Ok(PeerFileStep::Told(told));
        }
        if !place.waits {
            return Err("not_waiting");
        }
        if file.state != "receiving" {
            return Err("file_rejected");
        }
        // The other computer goes on later from what is stored then.
        let writes = &mut self.rooms.peer_writes.0;
        if !writes.insert(place.assignment) {
            return Err("unavailable");
        }
        Ok(PeerFileStep::Write(Box::new(PeerFileWrite {
            about: WrittenFor { peer, owner, file },
            runtime_dir: self.runtime_dir.clone(),
            offset: chunk.offset,
            bytes,
        })))
    }

    /// Everything may have changed while the disk was busy, so the task and the
    /// permission are looked at again before anything is stored or started.
    pub(super) async fn end_peer_file(
        &mut self,
        written: PeerFileWritten,
    ) -> Result<Value, &'static str> {
        let PeerFileWritten { about, outcome } = written;
        let WrittenFor { peer, owner, file } = about;
        self.rooms.peer_writes.0.remove(&file.assignment_id);
        let store = self.runtime_store.clone();
        // It may have ended, and this part may have made its folder again.
        let pending = store
            .peer_pending_dispatch(&owner, &file.command)
            .await
            .map_err(|_| "unavailable")?;
        if pending.is_some_and(|it| it.state != "waiting" && it.state != "started") {
            self.discard_peer_files(file.assignment_id);
            return Err("not_waiting");
        }
        let (source_name, catalog) = self.peer_file_scope(&peer).await?;
        let place = self
            .peer_file_place(&owner, &file.command, &catalog)
            .await?;
        if !place.waits {
            if let Some(message) = place.message {
                self.discard_peer_message_files(file.assignment_id, message);
            }
            return Err("not_waiting");
        }
        let restart = match &outcome {
            Err("hash_mismatch") => Some((Some("hash_mismatch"), "hash_mismatch")),
            // The other computer asks again where to go on.
            Err(code) if *code == PART_LOST => Some((None, "offset_mismatch")),
            _ => None,
        };
        if let Some((problem, code)) = restart {
            let now = Utc::now();
            store
                .reset_peer_incoming_file(&owner, &file.command, &file.file_id, problem, now)
                .await
                .map_err(|_| "unavailable")?;
            return Err(code);
        }
        let outcome = outcome?;
        if !outcome.ready {
            let received = outcome.received_bytes;
            store
                .update_peer_incoming_progress(
                    &owner,
                    &file.command,
                    &file.file_id,
                    received,
                    Utc::now(),
                )
                .await
                .map_err(|_| "unavailable")?;
            return Ok(json!({
                "fileId": file.file_id,
                "receivedBytes": received,
                "state": "receiving",
                "image": false,
                "allReady": false,
                "started": false,
            }));
        }
        let path = outcome.abs_path.ok_or("storage_unavailable")?;
        store
            .mark_peer_incoming_file_ready(
                &owner,
                &file.command,
                &file.file_id,
                &path.to_string_lossy(),
                outcome.is_image,
                Utc::now(),
            )
            .await
            .map_err(|_| "unavailable")?;
        self.account_push
            .peer_access
            .audit(PeerAuditEntry {
                runtime_id: peer.runtime_id.clone(),
                name: source_name,
                action: "peer.file".into(),
                work_id: Some(file.command.clone()),
                outcome: "ok".into(),
                reason: None,
            })
            .await;
        self.notice_room(
            Some(&place.project)
                .filter(|id| !id.is_empty())
                .map(|id| &**id),
        );
        let file = PeerIncomingFile {
            is_image: outcome.is_image,
            ..file
        };
        self.answer_ready_file(&owner, &file, &catalog).await
    }

    /// The last file starts the Agent. The same part again tries it again.
    async fn answer_ready_file(
        &mut self,
        owner: &str,
        file: &PeerIncomingFile,
        catalog: &Catalog,
    ) -> Result<Value, &'static str> {
        let store = self.runtime_store.clone();
        let files = store.peer_incoming_files(owner, &file.command).await;
        let files = files.map_err(|_| "unavailable")?;
        let all_ready = files.iter().all(|file| file.state == "ready");
        let later = store.peer_message(owner, &file.command).await;
        if later.map_err(|_| "unavailable")?.is_some() {
            if all_ready {
                self.look_at_rooms();
            }
            return Ok(json!({
                "fileId": file.file_id,
                "receivedBytes": file.expected_size,
                "state": "ready",
                "image": file.is_image,
                "allReady": all_ready,
                "started": false,
            }));
        }
        let started = all_ready
            && self
                .start_ready_peer_dispatch(owner, &file.command, catalog)
                .await?;
        let mut reply = json!({
            "fileId": file.file_id,
            "receivedBytes": file.expected_size,
            "state": "ready",
            "image": file.is_image,
            "allReady": all_ready,
            "started": started,
        });
        if started {
            if let Ok(Some((assignment, _))) = store.peer_command(owner, &file.command).await {
                if let Ok(page) = store.peer_events(&assignment, 0).await {
                    reply["version"] = page["version"].clone();
                    reply["events"] = page["events"].clone();
                }
            }
        }
        Ok(reply)
    }
}

fn authorize_body(catalog: &Catalog, body: &str) -> Result<(), &'static str> {
    let saved: Value = serde_json::from_str(body).map_err(|_| "unavailable")?;
    authorize(catalog, &task(saved)?)
}
