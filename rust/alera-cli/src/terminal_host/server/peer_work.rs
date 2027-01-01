use super::peer_files::{
    cleanup_orphan_peer_dirs, delete_peer_assignment_dir, is_canonical_uuid, is_secret_peer_file,
    is_sha256_hex, sanitize_peer_filename, simulated_peer_file_path, PEER_FILES_MAX_PER_MESSAGE,
    PEER_FILES_PENDING_TTL_HOURS, PEER_FILES_RETENTION_DAYS, PEER_FILE_MAX_BYTES,
};
use super::ServerActor;
use crate::terminal_host::peer_access::{scope::Catalog, PeerIdentity, Standing};
use alera_core::runtime::{
    NewPeerIncomingFile, NewPeerPendingDispatch, PeerActor, PeerIncomingFile, PeerPendingDispatch,
    PeerSourceState, RoomAttachment,
};
use chrono::{Duration, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::Path;

/// What the lead may write about a task, beside the task itself.
pub(super) const MAX_BACKGROUND_BYTES: usize = 4096;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AttachmentManifest {
    pub(super) file_id: String,
    pub(super) name: String,
    pub(super) size: u64,
    pub(super) sha256: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Task {
    pub(super) command_id: String,
    pub(super) project_id: String,
    pub(super) workspace_id: String,
    pub(super) profile_id: String,
    pub(super) text: String,
    #[serde(default)]
    pub(super) attachments: Option<Vec<AttachmentManifest>>,
    /// Who gave it out. An older Alera does not say it.
    #[serde(default)]
    pub(super) origin: Option<PeerActor>,
    /// What the lead of the other computer wrote about it.
    #[serde(default)]
    pub(super) background: Option<String>,
    /// For this start only. Sent only to a computer that says it takes them.
    #[serde(default)]
    pub(super) model: Option<String>,
    #[serde(default)]
    pub(super) effort: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Cursor {
    command_id: String,
    after: i64,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Stop {
    command_id: String,
    version: i64,
    /// Missing from an older Alera, where only the user could stop it.
    #[serde(default)]
    by: Option<PeerActor>,
}
pub(super) fn task(body: Value) -> Result<Task, &'static str> {
    let t: Task = serde_json::from_value(body).map_err(|_| "invalid_request")?;
    if [&t.project_id, &t.workspace_id, &t.profile_id]
        .iter()
        .any(|id| id.is_empty() || id.len() > 256 || id.trim() != id.as_str())
        || t.text.len() > 4096
        || super::room_requests::check_peer_task_text(&t.command_id, &t.text).is_err()
    {
        return Err("invalid_request");
    }
    let plain = |c: char| !c.is_control() || matches!(c, '\n' | '\r' | '\t');
    if t.background.as_ref().is_some_and(|text| {
        t.origin != Some(PeerActor::Lead)
            || text.trim().is_empty()
            || text.len() > MAX_BACKGROUND_BYTES
            || !text.chars().all(plain)
    }) {
        return Err("invalid_request");
    }
    let chosen = [&t.model, &t.effort].into_iter().flatten();
    if !chosen.into_iter().all(|value| is_choice(value)) {
        return Err("invalid_request");
    }
    check_manifests(t.attachments.as_deref().unwrap_or_default())?;
    Ok(t)
}

/// The name of a model or a thinking level, as it may travel.
pub(super) fn is_choice(value: &str) -> bool {
    !value.trim().is_empty() && value.len() <= 256 && !value.chars().any(char::is_control)
}

pub(super) fn check_manifests(files: &[AttachmentManifest]) -> Result<(), &'static str> {
    if files.len() > PEER_FILES_MAX_PER_MESSAGE {
        return Err("too_many_files");
    }
    let mut seen = HashSet::new();
    for file in files {
        if !is_canonical_uuid(&file.file_id)
            || !seen.insert(file.file_id.as_str())
            || !is_sha256_hex(&file.sha256)
            || file.name.trim().is_empty()
            || file.name.len() > 512
        {
            return Err("invalid_request");
        }
        if file.size == 0 {
            return Err("empty_file");
        }
        if file.size > PEER_FILE_MAX_BYTES {
            return Err("file_too_large");
        }
        if is_secret_peer_file(&file.name, None, None) {
            return Err("secret_file");
        }
    }
    Ok(())
}

fn has_attachments(t: &Task) -> bool {
    t.attachments
        .as_ref()
        .is_some_and(|files| !files.is_empty())
}

pub(super) fn authorize(c: &Catalog, t: &Task) -> Result<(), &'static str> {
    let project = c
        .projects
        .iter()
        .find(|p| p.id == t.project_id)
        .ok_or("project_denied")?;
    if !project.worktrees.iter().any(|w| w.id == t.workspace_id) {
        return Err("workspace_denied");
    }
    if !c.profiles.iter().any(|p| p.id == t.profile_id) {
        return Err("profile_denied");
    }
    Ok(())
}

fn capacity(c: &Catalog, (active, today): (i64, i64)) -> Result<(), &'static str> {
    if active >= i64::from(c.max_concurrent) {
        return Err("busy");
    }
    if today >= i64::from(c.daily_limit) {
        return Err("daily_limit");
    }
    Ok(())
}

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

/// The computer whose task may not be given to an Agent any more.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct RefusedSource {
    pub runtime_id: String,
    pub name: String,
}

impl ServerActor {
    /// Asked again right before the Agent gets the task, because everything can
    /// change while it starts. What cannot be read is refused.
    pub(super) async fn check_peer_task(&self, assignment: &str) -> Result<(), RefusedSource> {
        let mut about = RefusedSource::default();
        match self.peer_task_allowed(assignment, &mut about).await {
            Ok(true) => Ok(()),
            Ok(false) => Err(about),
            Err(error) => {
                tracing::warn!("the permission of a peer task was not read: {error}");
                Err(about)
            }
        }
    }

    async fn peer_task_allowed(
        &self,
        assignment: &str,
        about: &mut RefusedSource,
    ) -> anyhow::Result<bool> {
        let store = &self.runtime_store;
        let Some((source, body)) = store.peer_command_of(assignment).await? else {
            return Ok(false);
        };
        let (account, runtime, key): (String, String, String) = serde_json::from_str(&source)?;
        about.runtime_id = runtime;
        // `standing` would take the old key of this work for a changed one and
        // turn a newer approval off, so the approval is only read here.
        let sources = store.peer_sources(&account).await?;
        let source = sources
            .into_iter()
            .find(|source| source.runtime_id == about.runtime_id);
        let Some(source) = source else {
            return Ok(false);
        };
        about.name.clone_from(&source.name);
        let signed_in = store.alera_account().await?;
        if !self.account_push.private_cloud_enabled
            || signed_in.is_none_or(|own| own.account_id != account)
            || source.public_key != key
            || source.state != PeerSourceState::Allowed
        {
            return Ok(false);
        }
        let asked = task(serde_json::from_str(&body)?).map_err(anyhow::Error::msg)?;
        // Also fails while the whole list is closed.
        let catalog = self.account_push.peer_access.catalog(&source).await?;
        Ok(authorize(&catalog, &asked).is_ok())
    }

    /// Periodically runs `cleanup_peer_files` without touching disk on every 15s poll.
    pub(super) async fn cleanup_peer_files_if_due(&self) {
        use std::sync::atomic::{AtomicI64, Ordering};
        static LAST_CLEANUP_SECS: AtomicI64 = AtomicI64::new(0);
        let now = Utc::now().timestamp();
        let last = LAST_CLEANUP_SECS.load(Ordering::Relaxed);
        if now.saturating_sub(last) < 600 {
            return;
        }
        if LAST_CLEANUP_SECS
            .compare_exchange(last, now, Ordering::SeqCst, Ordering::Relaxed)
            .is_ok()
        {
            self.cleanup_peer_files().await;
        }
    }

    /// Removes expired pending uploads, retained files older than 7 days
    /// (keeping filenames with `deleted: true`), and orphaned folders.
    pub(super) async fn cleanup_peer_files(&self) {
        let now = Utc::now();
        let store = self.runtime_store.clone();
        let runtime_dir = self.runtime_dir.clone();
        let expired = store
            .expire_peer_pending_dispatches(now)
            .await
            .unwrap_or_default();
        let mut to_remove: Vec<String> = expired.into_iter().map(|(id, _)| id).collect();
        let pruned = store
            .prune_expired_peer_incoming_files(now - Duration::days(PEER_FILES_RETENTION_DAYS), now)
            .await
            .unwrap_or_default();
        to_remove.extend(pruned);
        // Without this list every folder would look like a leftover.
        let live = match store.active_peer_file_assignment_ids().await {
            Ok(live) => Some(live),
            Err(error) => {
                tracing::warn!("folders of received files were not looked at: {error}");
                None
            }
        };
        let changed = !to_remove.is_empty();
        let _ = tokio::task::spawn_blocking(move || {
            super::remote_result_files::cleanup_received(&runtime_dir);
            for assignment_id in to_remove {
                delete_peer_assignment_dir(&runtime_dir, &assignment_id);
            }
            if let Some(live) = live {
                cleanup_orphan_peer_dirs(&runtime_dir, &live);
            }
        })
        .await;
        if changed {
            self.notice_room(None);
        }
    }

    pub(super) async fn peer_work(
        &mut self,
        peer: PeerIdentity,
        kind: &str,
        payload: Value,
    ) -> Result<Value, &'static str> {
        self.peer_account_matches(&peer).await?;
        Box::pin(self.authorized_peer_work(peer, kind, payload)).await
    }

    pub(super) async fn peer_account_matches(
        &self,
        peer: &PeerIdentity,
    ) -> Result<(), &'static str> {
        let account = self.peer_account().await;
        if !self.account_push.private_cloud_enabled
            || account.as_deref().ok() != Some(peer.account_id.as_str())
        {
            return Err("not_approved");
        }
        Ok(())
    }

    async fn authorized_peer_work(
        &mut self,
        peer: PeerIdentity,
        kind: &str,
        payload: Value,
    ) -> Result<Value, &'static str> {
        let access = &self.account_push.peer_access;
        let source = match access.standing(&peer).await {
            Standing::Allowed(source) => source,
            Standing::Closed if kind == "peer.stop" => match access.approved_source(&peer).await {
                Some(source) => source,
                None => return Err("not_approved"),
            },
            _ => return Err("not_approved"),
        };
        let catalog = if kind == "peer.stop" {
            None
        } else {
            Some(access.catalog(&source).await.map_err(|_| "unavailable")?)
        };
        let owner = json!([peer.account_id, peer.runtime_id, peer.public_key]).to_string();
        let store = self.runtime_store.clone();
        if super::peer_lead_work::is_lead_request(kind) {
            let catalog = catalog.as_ref().ok_or("unavailable")?;
            return self
                .peer_lead_request(&peer, &owner, catalog, kind, payload)
                .await;
        }
        let mut by = PeerActor::User;
        let (id, after, stop) = match kind {
            "peer.dispatch" => {
                let t = task(payload.clone())?;
                let catalog = catalog.as_ref().ok_or("unavailable")?;
                authorize(catalog, &t)?;
                (t.command_id, 0, None)
            }
            "peer.events" => {
                let c: Cursor =
                    serde_json::from_value(payload.clone()).map_err(|_| "invalid_request")?;
                if c.after < 0 {
                    return Err("invalid_request");
                }
                (c.command_id, c.after, None)
            }
            "peer.stop" => {
                let s: Stop =
                    serde_json::from_value(payload.clone()).map_err(|_| "invalid_request")?;
                if s.version < 0 {
                    return Err("invalid_request");
                }
                by = s.by.unwrap_or(by);
                (s.command_id, s.version, Some(s.version))
            }
            _ => return Err("unknown_request"),
        };
        let lookup = || store.peer_command(&owner, &id);
        let existing = lookup().await.map_err(|_| "unavailable")?;
        if existing.is_none() {
            if let Some(pending) = store
                .peer_pending_dispatch(&owner, &id)
                .await
                .map_err(|_| "unavailable")?
            {
                // Sent again by a computer that is approved again: nothing of
                // it ever began here, so it starts like a new one.
                let again = kind == "peer.dispatch"
                    && pending.problem.as_deref() == Some("access_closed")
                    && serde_json::from_str::<Value>(&pending.body).is_ok_and(|it| it == payload);
                if !again {
                    return self
                        .handle_pending_peer_request(
                            kind,
                            &owner,
                            &id,
                            catalog.as_ref(),
                            payload,
                            pending,
                        )
                        .await;
                }
                store
                    .reopen_peer_pending_dispatch(&owner, &id)
                    .await
                    .map_err(|_| "unavailable")?;
            }
        }
        let assignment = if let Some((assignment, body)) = existing {
            if kind != "peer.stop" {
                let saved: Value = serde_json::from_str(&body).map_err(|_| "unavailable")?;
                let catalog = catalog.as_ref().ok_or("unavailable")?;
                authorize(catalog, &task(saved.clone())?)?;
                if kind == "peer.dispatch" && saved != payload {
                    return Err("command_conflict");
                }
            }
            assignment
        } else {
            let rekeyed = store
                .peer_command_rekeyed(&peer.account_id, &peer.runtime_id, &peer.public_key, &id)
                .await
                .map_err(|_| "unavailable")?;
            // "not_found" allows the source to send it again, so it is said
            // only of work that never came.
            match (kind, rekeyed) {
                ("peer.dispatch", false) => {}
                ("peer.dispatch", true) => return Err("command_conflict"),
                (_, true) => return Err("source_changed"),
                (_, false) => return Err("not_found"),
            }
            let catalog = catalog.as_ref().ok_or("unavailable")?;
            let (account, runtime) = (&peer.account_id, &peer.runtime_id);
            let counts = store.peer_counts(account, runtime).await;
            capacity(catalog, counts.map_err(|_| "unavailable")?)?;
            let t = task(payload.clone())?;
            if let Some(why) = self.peer_choice_refusal(&t).await? {
                return Ok(json!({"modelRefused":why}));
            }
            if has_attachments(&t) {
                return self
                    .begin_pending_peer_dispatch(&peer, &owner, &t, &payload.to_string())
                    .await;
            }
            // Work that is stored never comes here, so this is always a start.
            // One that fails counts too, or it could be tried without end.
            store
                .note_peer_start(account, runtime)
                .await
                .map_err(|_| "unavailable")?;
            let request = serde_json::from_value(json!({
                "messageId":uuid::Uuid::new_v4().to_string(),
                "projectId":t.project_id,
                "workspaceId":t.workspace_id,
                "profileId":t.profile_id,
                "text":t.text,
                "model":t.model,
                "effort":t.effort
            }))
            .map_err(|_| "invalid_request")?;
            self.start_scoped_worker(request, Some((&owner, &id, &payload.to_string())))
                .await
                .map_err(|error| {
                    if error.error_code()
                        == Some(super::peer_dispatch_shell::PROMPT_NOT_DELIVERABLE)
                    {
                        super::peer_dispatch_shell::PROMPT_NOT_DELIVERABLE
                    } else {
                        "start_refused"
                    }
                })?;
            lookup()
                .await
                .map_err(|_| "unavailable")?
                .ok_or("unavailable")?
                .0
        };
        let page = store
            .peer_events(&assignment, after)
            .await
            .map_err(|_| "unavailable")?;
        if stop == page["version"].as_i64() && stop.is_some() {
            let control = store.peer_control(&assignment).await;
            let control = control.map_err(|_| "unavailable")?;
            if control.is_some_and(|control| !super::peer_lead_work::may_order(&control, by)) {
                return Err("not_in_charge");
            }
            self.stop_worker(&assignment)
                .await
                .map_err(|_| "stop_refused")?;
            self.end_peer_messages(&assignment).await;
            return store
                .peer_events(&assignment, after)
                .await
                .map_err(|_| "unavailable");
        }
        Ok(page)
    }

    async fn begin_pending_peer_dispatch(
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
        if !super::dispatch_profiles::is_saved(&profile)
            || !crate::terminal_host::peer_access::scope::profile_allowed(&settings, &profile)
        {
            return Err("profile_denied");
        }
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

    async fn handle_pending_peer_request(
        &mut self,
        kind: &str,
        owner: &str,
        command_id: &str,
        catalog: Option<&Catalog>,
        payload: Value,
        mut pending: PeerPendingDispatch,
    ) -> Result<Value, &'static str> {
        if kind != "peer.stop" {
            let saved: Value = serde_json::from_str(&pending.body).map_err(|_| "unavailable")?;
            let catalog = catalog.ok_or("unavailable")?;
            authorize(catalog, &task(saved.clone())?)?;
            if kind == "peer.dispatch" && saved != payload {
                return Err("command_conflict");
            }
        }
        let now = Utc::now();
        if pending.state == "waiting" && pending.expires_at <= now {
            if let Ok(Some((assignment_id, _))) = self
                .runtime_store
                .end_peer_pending_dispatch(
                    owner,
                    command_id,
                    "failed",
                    Some("attachments_expired"),
                    now,
                )
                .await
            {
                self.discard_peer_files(assignment_id);
                self.notice_room(Some(&pending.project_id));
            }
            if let Ok(Some(updated)) = self
                .runtime_store
                .peer_pending_dispatch(owner, command_id)
                .await
            {
                pending = updated;
            }
        }
        if kind == "peer.stop" && pending.state == "waiting" {
            if let Ok(Some((assignment_id, _))) = self
                .runtime_store
                .end_peer_pending_dispatch(owner, command_id, "cancelled", Some("stopped"), now)
                .await
            {
                self.discard_peer_files(assignment_id);
                self.notice_room(Some(&pending.project_id));
            }
            if let Ok(Some(updated)) = self
                .runtime_store
                .peer_pending_dispatch(owner, command_id)
                .await
            {
                pending = updated;
            }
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

#[cfg(test)]
#[path = "peer_work_security_tests.rs"]
pub(super) mod security_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal_host::peer_access::scope::*;
    #[cfg(feature = "isolated-host-conformance")]
    #[tokio::test]
    async fn peer_dispatch_checks_scope_replay_and_version_before_effects() {
        Box::pin(exercise_dispatch()).await;
    }

    #[cfg(feature = "isolated-host-conformance")]
    async fn exercise_dispatch() {
        use crate::terminal_host::peer_access::scope::profile_risks;
        let _environment = crate::test_environment::set(&[("ALERA_TEST_ISOLATED_HOST", "1")]);
        let mut fixture = super::super::bot_worker_dispatch_tests::Fixture::new(true).await;
        let actor = &mut fixture.actor;
        let store = actor.runtime_store.clone();
        let p = PeerIdentity {
            account_id: "account".into(),
            runtime_id: "source".into(),
            public_key: "key".into(),
        };
        let id = uuid::Uuid::new_v4().to_string();
        let body = json!({"commandId":id,"projectId":"project","workspaceId":"workspace","profileId":"worker","text":"hello"});
        assert_eq!(
            actor
                .peer_work(p.clone(), "peer.dispatch", body.clone())
                .await,
            Err("not_approved")
        );
        let mut settings = store.peer_access_settings().await.unwrap();
        settings.enabled = true;
        settings.project_ids.insert("project".into());
        let profile = store.find_agent_profile("worker").await.unwrap().unwrap();
        settings
            .profiles
            .insert("worker".into(), profile_risks(&profile));
        store.set_peer_access_settings(&settings).await.unwrap();
        for source in ["source", "other"] {
            store
                .approve_peer_source("account", source, "Name", "key")
                .await
                .unwrap();
        }
        let start = actor
            .authorized_peer_work(p.clone(), "peer.dispatch", body.clone())
            .await
            .unwrap();
        assert_eq!(start["events"][0]["state"], "preparing");
        assert_eq!(start["version"], 1, "{start}");
        assert_eq!(
            actor
                .authorized_peer_work(p.clone(), "peer.dispatch", body.clone())
                .await
                .unwrap(),
            start
        );
        let mut changed = body.clone();
        changed["text"] = json!("other");
        assert_eq!(
            actor
                .authorized_peer_work(p.clone(), "peer.dispatch", changed)
                .await,
            Err("command_conflict")
        );
        let other = PeerIdentity {
            runtime_id: "other".into(),
            ..p.clone()
        };
        let read = json!({"commandId":id,"after":0});
        let stop = json!({"commandId":id,"version":1});
        assert_eq!(
            actor
                .authorized_peer_work(other.clone(), "peer.events", read.clone())
                .await,
            Err("not_found")
        );
        assert_eq!(
            actor
                .authorized_peer_work(other, "peer.stop", stop.clone())
                .await,
            Err("not_found")
        );
        let stale = actor
            .authorized_peer_work(p.clone(), "peer.stop", json!({"commandId":id,"version":2}))
            .await
            .unwrap();
        assert_eq!(stale["version"], 1);
        let stopped = actor
            .authorized_peer_work(p.clone(), "peer.stop", stop.clone())
            .await
            .unwrap();
        assert_eq!(stopped["events"][0]["state"], "stopped");
        assert_eq!(
            actor
                .authorized_peer_work(p.clone(), "peer.stop", stop)
                .await
                .unwrap(),
            stopped
        );
        assert_eq!(
            actor
                .authorized_peer_work(p.clone(), "peer.dispatch", body)
                .await
                .unwrap()["version"],
            2
        );
        assert_eq!(actor.sessions.len(), 1);
        for (_, mut session) in actor.sessions.drain() {
            let _ = session.terminate(true, &actor.history, 1024).await;
        }
        store
            .limit_peer_source("account", "source", Some(&Default::default()), None)
            .await
            .unwrap();
        assert_eq!(
            actor.authorized_peer_work(p, "peer.events", read).await,
            Err("project_denied")
        );
    }
    fn request() -> Value {
        json!({"commandId":uuid::Uuid::new_v4().to_string(),"projectId":"p","workspaceId":"w","profileId":"a","text":"task"})
    }
    #[test]
    fn peer_rejects_extra_authority_and_invalid_attachments() {
        for field in ["projectId", "workspaceId", "profileId"] {
            let mut body = request();
            body[field] = json!(" id ");
            assert!(task(body).is_err());
        }
        for field in [
            "accountId",
            "source",
            "runtimeId",
            "publicKey",
            "model",
            "effort",
            "command",
            "path",
            "profileRevision",
            "approved",
        ] {
            let mut body = request();
            body[field] = json!(true);
            assert!(task(body).is_err());
        }
        let valid_file = json!({
            "fileId": uuid::Uuid::new_v4().to_string(),
            "name": "shot.png",
            "size": 128,
            "sha256": "a".repeat(64),
        });
        let mut ok = request();
        ok["attachments"] = json!([valid_file.clone()]);
        assert!(task(ok).is_ok());

        let mut with_path = request();
        let mut bad = valid_file.clone();
        bad["path"] = json!("/etc/passwd");
        with_path["attachments"] = json!([bad]);
        assert!(task(with_path).is_err());

        let mut secret = request();
        let mut bad = valid_file.clone();
        bad["name"] = json!(".env.local");
        secret["attachments"] = json!([bad]);
        assert_eq!(task(secret).err(), Some("secret_file"));

        let mut too_big = request();
        let mut bad = valid_file.clone();
        bad["size"] = json!(PEER_FILE_MAX_BYTES + 1);
        too_big["attachments"] = json!([bad]);
        assert_eq!(task(too_big).err(), Some("file_too_large"));

        let mut empty = request();
        let mut bad = valid_file.clone();
        bad["size"] = json!(0);
        empty["attachments"] = json!([bad]);
        assert_eq!(task(empty).err(), Some("empty_file"));

        let mut too_many = request();
        let many: Vec<Value> = (0..=PEER_FILES_MAX_PER_MESSAGE)
            .map(|_| {
                json!({
                    "fileId": uuid::Uuid::new_v4().to_string(),
                    "name": "a.txt",
                    "size": 1,
                    "sha256": "b".repeat(64),
                })
            })
            .collect();
        too_many["attachments"] = json!(many);
        assert_eq!(task(too_many).err(), Some("too_many_files"));

        for text in ["".to_string(), "x".repeat(4097)] {
            let mut body = request();
            body["text"] = json!(text);
            assert!(task(body).is_err());
        }
        assert!(serde_json::from_value::<Stop>(
            json!({"commandId":"x","version":1,"assignmentId":"other"})
        )
        .is_err());
        assert!(serde_json::from_value::<Cursor>(
            json!({"commandId":"x","after":0,"source":"other"})
        )
        .is_err());
    }
    #[test]
    fn peer_requires_all_three_grants_and_both_limits() {
        let mut c = Catalog {
            max_concurrent: 2,
            daily_limit: 20,
            ..Default::default()
        };
        let t = task(request()).unwrap();
        assert_eq!(authorize(&c, &t), Err("project_denied"));
        c.projects.push(CatalogProject {
            id: "p".into(),
            name: String::new(),
            worktrees: vec![],
        });
        assert_eq!(authorize(&c, &t), Err("workspace_denied"));
        c.projects[0].worktrees.push(CatalogWorktree {
            id: "w".into(),
            name: String::new(),
        });
        assert_eq!(authorize(&c, &t), Err("profile_denied"));
        c.profiles.push(CatalogProfile {
            id: "a".into(),
            name: String::new(),
            agent_type: "codex".into(),
        });
        assert!(authorize(&c, &t).is_ok());
        assert_eq!(capacity(&c, (2, 3)), Err("busy"));
        assert_eq!(capacity(&c, (1, 20)), Err("daily_limit"));
        assert!(capacity(&c, (1, 19)).is_ok());
    }
}
