//! A task of another computer whose files are still on their way: how it is
//! stored, what it answers meanwhile and when its Agent starts or it ends.
use super::peer_files::{
    is_secret_peer_file, sanitize_peer_filename, simulated_peer_file_path,
    PEER_FILES_PENDING_TTL_HOURS,
};
use super::peer_task::{capacity, check_resend, AttachmentManifest, Task};
use super::ServerActor;
use crate::terminal_host::peer_access::{scope::Catalog, PeerIdentity};
use alera_core::runtime::{
    NewPeerIncomingFile, NewPeerPendingDispatch, PeerIncomingFile, PeerPendingDispatch,
    RoomAttachment,
};
use chrono::{DateTime, Duration, Utc};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::Path;

fn pending_reply(pending: &PeerPendingDispatch, files: &[PeerIncomingFile]) -> Value {
    match pending.state.as_str() {
        "cancelled" => {
            let at = pending.updated_at.to_rfc3339();
            json!({
                "version": 1,
                "events": [{"seq": 1, "state": "stopped", "report": null, "truncated": false, "at": at}],
            })
        }
        "failed" => {
            let at = pending.updated_at.to_rfc3339();
            let mut event =
                json!({"seq": 1, "state": "failed", "report": null, "truncated": false, "at": at});
            if let Some(code) = &pending.problem {
                event["code"] = json!(code);
            }
            json!({"version": 1, "events": [event]})
        }
        _ => {
            json!({
                "version": 0,
                "events": [],
                "awaitingFiles": true,
                "files": files_told(files),
            })
        }
    }
}

/// How far each file is, so that the other computer goes on from there.
pub(super) fn files_told(files: &[PeerIncomingFile]) -> Vec<Value> {
    files
        .iter()
        .map(|file| {
            json!({
                "fileId": file.file_id,
                "name": file.safe_name,
                "size": file.expected_size,
                "receivedBytes": file.received_bytes,
                "state": file.state,
                "image": file.is_image,
            })
        })
        .collect()
}

pub(super) fn build_incoming_entries(
    runtime_dir: &Path,
    assignment_id: &str,
    message_id: &str,
    text: &str,
    manifests: &[AttachmentManifest],
) -> Result<Vec<NewPeerIncomingFile>, &'static str> {
    let mut used = HashSet::new();
    let mut entries = Vec::with_capacity(manifests.len());
    let mut simulated_attachments = Vec::with_capacity(manifests.len());
    for (slot, file) in manifests.iter().enumerate() {
        if is_secret_peer_file(&file.name, None, None) {
            return Err("secret_file");
        }
        let safe_name = sanitize_peer_filename(&file.name, &mut used);
        if is_secret_peer_file(&safe_name, None, None) {
            return Err("secret_file");
        }
        let abs = simulated_peer_file_path(runtime_dir, assignment_id, message_id, &safe_name);
        simulated_attachments.push(RoomAttachment {
            id: Some(file.file_id.clone()),
            name: safe_name.clone(),
            path: abs.to_string_lossy().into_owned(),
            image: false,
            deleted: false,
        });
        entries.push(NewPeerIncomingFile {
            file_id: file.file_id.clone(),
            slot: slot as i64,
            original_name: file.name.clone(),
            safe_name: safe_name.clone(),
            rel_path: format!("{assignment_id}/{message_id}/{safe_name}"),
            expected_size: file.size,
            expected_sha256: file.sha256.clone(),
            is_image: false,
        });
    }
    let with_paths = super::room_attachments::with_files(text, &simulated_attachments);
    if with_paths.len() > super::room_requests::MAX_WORKER_TEXT_BYTES {
        return Err("task_too_large");
    }
    Ok(entries)
}

impl ServerActor {
    pub(super) async fn begin_pending_peer_dispatch(
        &mut self,
        peer: &PeerIdentity,
        owner: &str,
        t: &Task,
        raw_body: &str,
    ) -> Result<Value, &'static str> {
        let manifests = t.attachments.as_deref().unwrap_or_default();
        self.check_peer_space(owner, manifests).await?;
        // Fail early if the chosen profile cannot accept peer terminal input.
        let profile =
            super::dispatch_profiles::dispatch_profile(&self.runtime_store, &t.profile_id)
                .await
                .map_err(|_| "unavailable")?
                .ok_or("profile_denied")?;
        let settings = self
            .runtime_store
            .peer_access_settings()
            .await
            .map_err(|_| "unavailable")?;
        if !crate::terminal_host::peer_access::scope::profile_allowed(&settings, &profile) {
            return Err("profile_denied");
        }
        // The list of this computer is asked before a place or room for files
        // is taken, and again when the files are there.
        let body = serde_json::from_str(raw_body).map_err(|_| "unavailable")?;
        let mut choice = crate::management_actions::WorkerChoice::of(&body)
            .map_err(|_| "profile_denied")?;
        self.enforce_dispatch(None, &profile.agent_type, &mut choice, &Default::default())
            .await
            .map_err(|_| "profile_denied")?;
        let assignment_id = uuid::Uuid::new_v4().to_string();
        let message_id = uuid::Uuid::new_v4().to_string();
        let entries = build_incoming_entries(
            &self.runtime_dir,
            &assignment_id,
            &message_id,
            &t.text,
            manifests,
        )?;
        // Counted once here. When its files are there, it starts without being
        // counted again.
        self.runtime_store
            .note_peer_start(&peer.account_id, &peer.runtime_id)
            .await
            .map_err(|_| "unavailable")?;
        let now = Utc::now();
        let new = NewPeerPendingDispatch {
            source: owner.to_owned(),
            command: t.command_id.clone(),
            assignment_id,
            message_id,
            project_id: t.project_id.clone(),
            workspace_id: t.workspace_id.clone(),
            profile_id: t.profile_id.clone(),
            text: t.text.clone(),
            body: raw_body.to_owned(),
            expires_at: now + Duration::hours(PEER_FILES_PENDING_TTL_HOURS),
            files: entries,
        };
        let (pending, first) = self
            .runtime_store
            .create_peer_pending_dispatch(&new, now)
            .await
            .map_err(|_| "unavailable")?;
        if !first {
            let saved: Value = serde_json::from_str(&pending.body).map_err(|_| "unavailable")?;
            let requested: Value = serde_json::from_str(raw_body).map_err(|_| "unavailable")?;
            if saved != requested {
                return Err("command_conflict");
            }
        }
        let files = self
            .runtime_store
            .peer_incoming_files(owner, &t.command_id)
            .await
            .map_err(|_| "unavailable")?;
        if first {
            self.notice_room(Some(&t.project_id));
        }
        Ok(pending_reply(&pending, &files))
    }

    pub(super) async fn handle_pending_peer_request(
        &mut self,
        kind: &str,
        owner: &str,
        command_id: &str,
        catalog: Option<&Catalog>,
        payload: Value,
        mut pending: PeerPendingDispatch,
    ) -> Result<Value, &'static str> {
        check_resend(kind, catalog, &pending.body, &payload)?;
        let now = Utc::now();
        if pending.state == "waiting" && pending.expires_at <= now {
            let expired = "attachments_expired";
            pending = self
                .end_waiting_peer_dispatch(owner, command_id, ("failed", expired), pending, now)
                .await;
        }
        if kind == "peer.stop" && pending.state == "waiting" {
            let cancelled = ("cancelled", "stopped");
            pending = self
                .end_waiting_peer_dispatch(owner, command_id, cancelled, pending, now)
                .await;
        }
        if let Some(catalog) = catalog.filter(|_| pending.state == "waiting") {
            // The reason of a refusal is in the answer below.
            let started = self
                .start_ready_peer_dispatch(owner, command_id, catalog)
                .await
                .unwrap_or(false);
            let store = &self.runtime_store;
            if started {
                let (assignment, _) = store
                    .peer_command(owner, command_id)
                    .await
                    .map_err(|_| "unavailable")?
                    .ok_or("unavailable")?;
                return store
                    .peer_events(&assignment, 0)
                    .await
                    .map_err(|_| "unavailable");
            }
            pending = store
                .peer_pending_dispatch(owner, command_id)
                .await
                .map_err(|_| "unavailable")?
                .ok_or("not_found")?;
        }
        let files = self
            .runtime_store
            .peer_incoming_files(owner, command_id)
            .await
            .map_err(|_| "unavailable")?;
        Ok(pending_reply(&pending, &files))
    }

    /// Ends a task that still waits for its files, drops them and gives what is
    /// stored now. Where that fails, the next request tries again.
    async fn end_waiting_peer_dispatch(
        &mut self,
        owner: &str,
        command_id: &str,
        (state, problem): (&str, &str),
        pending: PeerPendingDispatch,
        now: DateTime<Utc>,
    ) -> PeerPendingDispatch {
        if let Ok(Some((assignment_id, _))) = self
            .runtime_store
            .end_peer_pending_dispatch(owner, command_id, state, Some(problem), now)
            .await
        {
            self.discard_peer_files(assignment_id);
            self.notice_room(Some(&pending.project_id));
        }
        match self
            .runtime_store
            .peer_pending_dispatch(owner, command_id)
            .await
        {
            Ok(Some(updated)) => updated,
            _ => pending,
        }
    }

    /// Starts the Agent as soon as every file is there and the limits allow it.
    /// False while it still waits, so each later request of the other computer
    /// tries again. This also finishes what a Host that ended left behind.
    pub(super) async fn start_ready_peer_dispatch(
        &mut self,
        owner: &str,
        command_id: &str,
        catalog: &Catalog,
    ) -> Result<bool, &'static str> {
        let store = self.runtime_store.clone();
        let unavailable = |_| "unavailable";
        let pending = store
            .peer_pending_dispatch(owner, command_id)
            .await
            .map_err(unavailable)?
            .ok_or("not_found")?;
        if pending.state != "waiting" {
            return Ok(pending.state == "started");
        }
        let files = store
            .peer_incoming_files(owner, command_id)
            .await
            .map_err(unavailable)?;
        if files.is_empty() || files.iter().any(|file| file.state != "ready") {
            return Ok(false);
        }
        // It is counted itself, today only when it came today.
        let (account, runtime, _): (String, String, String) =
            serde_json::from_str(owner).map_err(|_| "unavailable")?;
        let counts = store.peer_counts(&account, &runtime).await;
        let (active, today) = counts.map_err(unavailable)?;
        let own_day = pending.created_at.date_naive() == Utc::now().date_naive();
        let others = (active - 1, today - i64::from(own_day));
        if capacity(catalog, others).is_err() {
            return Ok(false);
        }
        let attachments = store
            .room_attachments(&[pending.message_id.as_str()])
            .await
            .map_err(unavailable)?
            .remove(&pending.message_id)
            .unwrap_or_default();
        let Err(error) = self
            .start_peer_ready_worker(pending.clone(), owner, attachments)
            .await
        else {
            return Ok(true);
        };
        let code = match error.error_code() {
            Some(super::peer_dispatch_shell::PROMPT_NOT_DELIVERABLE) => {
                super::peer_dispatch_shell::PROMPT_NOT_DELIVERABLE
            }
            Some("task_too_large") => "task_too_large",
            Some("profile_denied") => "profile_denied",
            _ => "start_refused",
        };
        let ended = store
            .end_peer_pending_dispatch(owner, command_id, "failed", Some(code), Utc::now())
            .await
            .map_err(unavailable)?;
        self.notice_room(Some(&pending.project_id));
        let Some((assignment_id, _)) = ended else {
            // The Agent runs and reads the files. Only what came after failed.
            tracing::warn!("a started task of another computer was not updated: {error}");
            return Ok(true);
        };
        self.discard_peer_files(assignment_id);
        Err(code)
    }
}
