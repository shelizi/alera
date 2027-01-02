//! What the user of this computer decides about other computers, and which of
//! them this one asks for work. Only a client on this computer gets here:
//! neither a phone nor another computer nor a Bot can change a permission.
use super::account_push_state::account_error;
use super::deferred_admission::DeferredRequestClass;
use super::remote_files::ask_turn;
use super::dispatch_profiles::{dispatch_profiles, dispatch_profiles_now, is_saved};
use super::request_payloads::parse_payload;
use super::{ClientKind, ServerActor, ServerCommand};
use crate::mobile_access::host_name;
use crate::terminal_host::alera_account::{AleraAccountService, RelayLease};
use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::peer_access::{
    connection::{cloud_error, PeerConnection, PeerError},
    pairing,
    scope::profile_risks,
    shown_name,
};
use crate::terminal_host::protocol::{error_response, event, ok_response};
use alera_core::runtime::{
    PeerAccessSettings, PeerAuditEntry, PeerTarget, RuntimeStore, WaitingPeerWork,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeSet;

const AUDIT_SHOWN: u32 = 200;

/// The number this computer shows while the other one asks its user.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OutgoingQuestion {
    #[serde(skip)]
    account_id: String,
    #[serde(skip)]
    public_key: String,
    runtime_id: String,
    name: String,
    request_id: String,
    code: String,
    expires_at: DateTime<Utc>,
    /// The relay it was asked over. None only in tests.
    #[serde(skip)]
    lease: Option<RelayLease>,
}

impl OutgoingQuestion {
    fn relay_current(&self) -> bool {
        self.lease.as_ref().is_none_or(RelayLease::is_current)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
enum ActiveWorkAction {
    Stop,
    Keep,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Update {
    /// What the user saw before the change.
    expected: PeerAccessSettings,
    settings: PeerAccessSettings,
    /// Optional explicit decision for running peer tasks when closing access.
    #[serde(default)]
    active_work: Option<ActiveWorkAction>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Reply {
    request_id: String,
    code: String,
    agreed: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Limit {
    runtime_id: String,
    project_ids: Option<BTreeSet<String>>,
    profile_ids: Option<BTreeSet<String>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Which {
    runtime_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Name {
    name: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Revoke {
    runtime_id: String,
    #[serde(default)]
    active_work: Option<ActiveWorkAction>,
}

pub(super) fn stored(error: anyhow::Error) -> HostError {
    HostError::state(error.to_string())
}

fn refused(code: &str, message: &str) -> HostError {
    HostError::conflict(code, message, Value::Null)
}

/// The other computer keeps the work for an earlier key of this one.
pub(super) const SOURCE_CHANGED: &str = "This work began before this computer got a new key, so it cannot be followed or stopped from here. Open Alera on the other computer to see it.";

pub(super) fn peer_failure(error: &PeerError) -> HostError {
    let message = match error {
        PeerError::Offline => "The other computer is not connected.",
        PeerError::Busy => "The other computer is busy. Try again in a moment.",
        PeerError::NotAccepting => "The other computer does not accept work.",
        PeerError::Refused => "The other computer refused the connection or needs a newer Alera.",
        PeerError::NotApprovedHere => "This computer is not approved in the account yet.",
        PeerError::KeyChanged => "The other computer has a new key. Connect to it again.",
        PeerError::ServerOutdated => "The server needs an update for this.",
        PeerError::ServerUnavailable => "The server cannot be reached.",
        PeerError::InvalidAnswer => "The other computer sent an invalid answer.",
        PeerError::RelayChanged => {
            "The server was changed or turned off, so it is not known whether this arrived."
        }
        PeerError::Told(code) => match code.as_str() {
            "revoked" => "The other computer does not accept work from this one any more.",
            "pairing_refused" => "The other computer refused the request.",
            "pairing_busy" => "The other computer is being asked by another one.",
            "too_many_tries" => "Too many requests. Try again in ten minutes.",
            "project_denied" => "The other computer does not offer this project any more.",
            "workspace_denied" => "The other computer does not offer this worktree any more.",
            "profile_denied" => "The other computer does not offer this Agent any more.",
            "busy" => "The other computer already works on as many tasks as it allows.",
            "daily_limit" => "The other computer took as many tasks today as it allows.",
            "start_refused" => {
                "The other computer could not start the Agent. Its worktree may be in use."
            }
            "prompt_not_deliverable" => "The task text cannot be given to this Agent.",
            "command_conflict" => "The other computer has this message with another text.",
            "stop_refused" => "This work cannot be stopped any more.",
            "not_approved" => "The other computer does not accept work from this one any more.",
            "not_found" => "The other computer does not know this work.",
            "source_changed" => SOURCE_CHANGED,
            "unavailable" => "The other computer could not answer. Try again in a moment.",
            "invalid_request" | "unknown_request" => "The other computer needs a newer Alera.",
            "attachments_not_supported" => {
                "The other computer does not support receiving files yet. Update Alera there."
            }
            "file_too_large" => "A file is larger than 25 MB and cannot be sent.",
            "empty_file" => "An empty file cannot be sent.",
            "too_many_files" => "A message can send at most 20 files to another computer.",
            "storage_full" => {
                "The other computer does not have enough storage space for these files."
            }
            "secret_file" => "A file looks like a secret and was not sent.",
            "hash_mismatch" => "A file could not be verified after transfer.",
            "attachments_expired" => "The files did not finish arriving within 24 hours.",
            "task_too_large" => "The message and attached file paths exceed 4096 bytes.",
            "offset_mismatch" => "The file transfer is out of sync. Try again.",
            "not_waiting" => "This work is no longer waiting for files.",
            "file_changed" => "A file changed while it was being sent. Send it again.",
            "file_missing" => "A file no longer exists.",
            "file_rejected" => "The other computer rejected a file.",
            "invalid_path" | "invalid_storage_path" => "A file path is not allowed.",
            _ => "The other computer refused the request.",
        },
    };
    refused(&error.to_string(), message)
}

/// Asks the other computer to show its user the same number.
async fn ask(service: &AleraAccountService, target: &str) -> Result<OutgoingQuestion, PeerError> {
    let lease = service.relay.lease();
    let hosts = service.peer_hosts().await.map_err(cloud_error)?;
    let host = hosts.into_iter().find(|host| host.id == target);
    let host = host.ok_or(PeerError::Refused)?;
    let own_key = service.relay_identity().await.map_err(cloud_error)?;
    let own_key = own_key.public_bytes();
    let mut peer = PeerConnection::open(service, target, None).await?;
    let name = host_name();
    peer.hello(&name).await?;
    let told = peer.told_name.clone();
    let nonce = pairing::random();
    let body = json!({"name":name,"commitment":pairing::commitment(&nonce)});
    let started = peer.request("peer.pair.start", body).await?;
    let request_id = started["requestId"].as_str().unwrap_or_default().to_owned();
    let theirs = started["nonce"].as_str().unwrap_or_default();
    let theirs = crate::terminal_host::relay_runtime_auth::decode_fixed(theirs)
        .map_err(|_| PeerError::InvalidAnswer)?;
    // Only now, so the other side could not choose its part to fit.
    let encode = crate::terminal_host::relay_runtime_auth::encode;
    let body = json!({"requestId":request_id,"nonce":encode(nonce)});
    let revealed = peer.request("peer.pair.reveal", body).await?;
    let question = OutgoingQuestion {
        lease: Some(lease),
        code: pairing::code(
            &peer.account_id,
            (service.runtime_id(), &encode(own_key)),
            (target, &peer.public_key),
            &nonce,
            &theirs,
        ),
        account_id: peer.account_id.clone(),
        public_key: peer.public_key.clone(),
        runtime_id: target.to_owned(),
        name: told.unwrap_or_else(|| shown_name(&host.name)),
        request_id,
        expires_at: serde_json::from_value(revealed["expiresAt"].clone())
            .map_err(|_| PeerError::InvalidAnswer)?,
    };
    peer.close().await;
    Ok(question)
}

/// Reads again what a confirmed computer offers.
pub(super) async fn look(
    service: &AleraAccountService,
    store: &RuntimeStore,
    account: &str,
    target: PeerTarget,
) -> HostResult<Value> {
    let (id, key) = (target.runtime_id.as_str(), target.public_key.as_str());
    // The apps look by themselves, and a question would cut off files that are
    // on their way there.
    let turn = ask_turn(&super::remote_work::key(account, &target)).await;
    if turn.is_none() {
        let state = if target.catalog.is_some() {
            "allowed"
        } else {
            "busy"
        };
        return Ok(json!({"runtimeId":id,"state":state,"catalog":target.catalog,
            "catalogAt":target.catalog_at}));
    }
    let looked = async {
        let mut peer = PeerConnection::open(service, id, Some(key)).await?;
        let state = peer.hello(&host_name()).await?;
        let features = peer.features.clone();
        let renamed_to = peer
            .told_name
            .as_deref()
            .filter(|name| *name != target.name)
            .map(str::to_owned);
        let catalog = match state.as_str() {
            "allowed" => Some(json!(peer.catalog().await?)),
            _ => None,
        };
        peer.close().await;
        Ok((state, catalog, features, renamed_to))
    };
    let (state, catalog, at) = match looked.await {
        Ok((_, Some(catalog), features, renamed_to)) => {
            if let Some(name) = renamed_to {
                store
                    .rename_peer_target(account, id, key, &name)
                    .await
                    .map_err(stored)?;
            }
            let saved = store.save_peer_catalog(account, id, key, Some(&catalog));
            saved.await.map_err(stored)?;
            let _ = store
                .save_peer_target_features(account, id, key, &features)
                .await;
            ("allowed".into(), Some(catalog), Some(Utc::now()))
        }
        // The user over there did not agree yet, or not any more.
        Ok((state, None, _, renamed_to)) => {
            if let Some(name) = renamed_to {
                store
                    .rename_peer_target(account, id, key, &name)
                    .await
                    .map_err(stored)?;
            }
            let saved = store.save_peer_catalog(account, id, key, None);
            saved.await.map_err(stored)?;
            let _ = store.save_peer_target_features(account, id, key, &[]).await;
            let state = if state == "new" {
                unanswered_state(target.pairing_expires_at, target.confirmed_at, Utc::now())
            } else {
                "keyChanged"
            };
            (state.to_owned(), None, None)
        }
        Err(PeerError::Told(code)) => {
            let saved = store.save_peer_catalog(account, id, key, None);
            saved.await.map_err(stored)?;
            let _ = store.save_peer_target_features(account, id, key, &[]).await;
            (code, None, None)
        }
        Err(error) => (error.to_string(), target.catalog.clone(), target.catalog_at),
    };
    Ok(json!({"runtimeId":id,"state":state,"catalog":catalog,"catalogAt":at}))
}

/// A computer that still does not know this one: the request is open for a
/// short time only, and it started before it was confirmed here.
/// `expires_at` is what the other computer said. A pairing stored before it
/// was kept is counted from its confirmation.
fn unanswered_state(
    expires_at: Option<DateTime<Utc>>,
    confirmed_at: DateTime<Utc>,
    now: DateTime<Utc>,
) -> &'static str {
    let open_for = crate::terminal_host::peer_access::pairing::LIFETIME;
    let expired = match expires_at {
        Some(expires_at) => now >= expires_at,
        None => now
            .signed_duration_since(confirmed_at)
            .to_std()
            .is_ok_and(|age| age > open_for),
    };
    if expired {
        "pairingExpired"
    } else {
        "waiting"
    }
}

/// The other computers of the account and what is known of them.
async fn hosts(
    service: &AleraAccountService,
    store: &RuntimeStore,
    account: &str,
) -> HostResult<Value> {
    let mut known = store.peer_targets(account).await.map_err(stored)?;
    let (server, listed) = match service.peer_hosts().await.map_err(cloud_error) {
        Ok(hosts) => ("ok".to_owned(), hosts),
        Err(error) => (error.to_string(), Vec::new()),
    };
    let mut hosts = Vec::new();
    for host in listed {
        let target = known.iter().position(|t| t.runtime_id == host.id);
        let target = target.map(|at| known.remove(at));
        let state = match &target {
            None => "new",
            Some(target) if target.public_key == host.relay_public_key => "confirmed",
            Some(_) => "keyChanged",
        };
        let target = target.filter(|_| state == "confirmed");
        // What a paired computer said itself is newer than the server's list.
        let name = match &target {
            Some(target) => target.name.clone(),
            None => shown_name(&host.name),
        };
        hosts.push(json!({
            "runtimeId": host.id,
            "name": name,
            "online": host.online,
            "lastSeenAt": host.last_seen_at,
            "state": state,
            "catalog": target.as_ref().and_then(|t| t.catalog.clone()),
            "catalogAt": target.and_then(|t| t.catalog_at),
        }));
    }
    // Not in the list of the server: removed there, or it cannot be asked.
    for target in known {
        hosts.push(json!({
            "runtimeId": target.runtime_id,
            "name": target.name,
            "online": false,
            "lastSeenAt": null,
            "state": if server == "ok" { "removed" } else { "confirmed" },
            "catalog": target.catalog,
            "catalogAt": target.catalog_at,
        }));
    }
    Ok(json!({"server":server,"hosts":hosts}))
}

pub(super) fn is_peer_request(request_type: &str) -> bool {
    request_type.starts_with("peerAccess.") || request_type.starts_with("peerHosts.")
}

impl ServerActor {
    pub(super) async fn handle_peer_request(
        &mut self,
        client_id: u64,
        request_id: i64,
        request_type: &str,
        payload: &Value,
    ) -> HostResult<()> {
        self.require_auth(client_id)?;
        let client = self.clients.get(&client_id);
        if !client.is_some_and(|client| client.kind == ClientKind::Local) {
            return Err(HostError::unauthorized(
                "Other computers can be managed only in the desktop app.",
            ));
        }
        if request_type.starts_with("peerHosts.") {
            return self
                .handle_peer_hosts(client_id, request_id, request_type, payload)
                .await;
        }
        let result = self.handle_peer_access(request_type, payload).await?;
        self.client_write(client_id, ok_response(request_id, result));
        Ok(())
    }

    pub(super) async fn peer_account(&self) -> HostResult<String> {
        let account = self.account_push.service.local_account().await;
        let account = account.map_err(account_error)?;
        account
            .map(|account| account.account_id)
            .ok_or_else(|| HostError::state("Sign in to Alera first."))
    }

    async fn peer_access_status(&self) -> HostResult<Value> {
        let store = &self.runtime_store;
        let settings = store.peer_access_settings().await.map_err(stored)?;
        let account = self.account_push.service.local_account().await;
        let account = account.map_err(account_error)?.map(|a| a.account_id);
        let sources = match &account {
            Some(account) => store.peer_sources(account).await.map_err(stored)?,
            None => Vec::new(),
        };
        let projects = store.list_projects().await.map_err(stored)?;
        let projects = projects.iter().map(|p| json!({"id":p.id,"name":p.name}));
        let profiles = dispatch_profiles(store).await?;
        let profiles = profiles.iter().map(|p| {
            json!({"id":p.id,"name":p.name,"agentType":p.agent_type,"risks":profile_risks(p),
                "saved":is_saved(p)})
        });
        Ok(json!({
            "settings": settings,
            "open": settings.is_open(),
            "cloudEnabled": self.account_push.private_cloud_enabled,
            "signedIn": account.is_some(),
            "relay": self.account_push.relay_status,
            "projects": projects.collect::<Vec<_>>(),
            "profiles": profiles.collect::<Vec<_>>(),
            "sources": sources,
            "question": self.account_push.peer_access.question(),
            "computerName": crate::computer_name::current(),
            "customName": crate::computer_name::chosen(),
            "systemName": crate::computer_name::system(),
        }))
    }

    async fn check_peer_settings(&self, settings: &PeerAccessSettings) -> HostResult<()> {
        let projects = self.runtime_store.list_projects().await.map_err(stored)?;
        let profiles = dispatch_profiles_now(&self.runtime_store).await?;
        let mut chosen = settings.project_ids.iter();
        if !chosen.all(|id| projects.iter().any(|p| p.id == *id)) {
            return Err(refused("project_not_found", "A chosen project is gone."));
        }
        for (id, agreed) in &settings.profiles {
            let Some(profile) = profiles.iter().find(|p| p.id == *id) else {
                // A CLI that was removed is not offered and may stay chosen.
                if id.starts_with("installed:") {
                    continue;
                }
                return Err(refused("profile_not_found", "A chosen profile is gone."));
            };
            // With all Agents allowed, one that gained a risk only stops by
            // itself until it is confirmed.
            if !settings.all_agents && !profile_risks(profile).is_subset(agreed) {
                return Err(refused(
                    "profile_risks_not_confirmed",
                    "Confirm what this profile can do without asking.",
                ));
            }
        }
        Ok(())
    }

    pub(super) async fn handle_peer_access(
        &mut self,
        request: &str,
        payload: &Value,
    ) -> HostResult<Value> {
        let store = self.runtime_store.clone();
        // The name of the computer it is about, for the record.
        let mut about = (String::new(), String::new());
        let mut active_scope: Option<(Option<String>, Option<String>, Option<ActiveWorkAction>)> =
            None;
        match request {
            "peerAccess.status" => return self.peer_access_status().await,
            "peerAccess.audit" => {
                let items = store.peer_audit(AUDIT_SHOWN).await.map_err(stored)?;
                return Ok(json!({"items":items}));
            }
            "peerAccess.update" => {
                let update: Update = parse_payload(payload)?;
                let current = store.peer_access_settings().await.map_err(stored)?;
                if current != update.expected {
                    return Err(refused(
                        "peer_settings_changed",
                        "The settings changed in the meantime. Check them again.",
                    ));
                }
                let closing = current.enabled && !update.settings.enabled;
                // Turning it off always works, whatever became of a project.
                if update.settings.enabled {
                    self.check_peer_settings(&update.settings).await?;
                } else {
                    self.account_push.peer_access.forget_question();
                }
                let saved = store.set_peer_access_settings(&update.settings).await;
                saved.map_err(stored)?;
                if closing {
                    // Check every account when closing the switch so signed-out
                    // Hosts still find running tasks dispatched earlier.
                    active_scope = Some((None, None, update.active_work));
                }
            }
            "peerAccess.setName" => {
                let chosen: Name = parse_payload(payload)?;
                let saved = crate::computer_name::choose(&store, chosen.name.as_deref()).await;
                saved.map_err(stored)?;
                // The server's list of computers carries the name.
                let service = self.account_push.service.clone();
                if self.account_push.private_cloud_enabled {
                    tokio::spawn(async move {
                        if let Err(error) = service.publish_computer_name().await {
                            tracing::warn!("the new name was not sent to the server: {error}");
                        }
                    });
                }
            }
            "peerAccess.answer" => {
                let reply: Reply = parse_payload(payload)?;
                let access = &self.account_push.peer_access;
                let answered = access.answer_question(&reply.request_id, &reply.code, reply.agreed);
                let Some((peer, name)) = answered else {
                    return Err(refused(
                        "pairing_expired",
                        "This request is gone. Start again on the other computer.",
                    ));
                };
                if reply.agreed {
                    let (account, id) = (&peer.account_id, &peer.runtime_id);
                    let saved = store.approve_peer_source(account, id, &name, &peer.public_key);
                    saved.await.map_err(stored)?;
                }
                about = (peer.runtime_id, name);
            }
            "peerAccess.limitSource" => {
                let limit: Limit = parse_payload(payload)?;
                let account = self.peer_account().await?;
                about = self.peer_source_name(&account, &limit.runtime_id).await?;
                let (projects, profiles) = (limit.project_ids.as_ref(), limit.profile_ids.as_ref());
                let saved =
                    store.limit_peer_source(&account, &limit.runtime_id, projects, profiles);
                saved.await.map_err(stored)?;
            }
            "peerAccess.revoke" | "peerAccess.forgetSource" => {
                let which: Revoke = parse_payload(payload)?;
                let account = self.peer_account().await?;
                about = self.peer_source_name(&account, &which.runtime_id).await?;
                if request == "peerAccess.revoke" {
                    store.revoke_peer_source(&account, &which.runtime_id).await
                } else {
                    store.forget_peer_source(&account, &which.runtime_id).await
                }
                .map_err(stored)?;
                active_scope = Some((Some(account), Some(which.runtime_id), which.active_work));
            }
            _ => return Err(HostError::state("Unknown request about other computers.")),
        }
        let access = self.account_push.peer_access.clone();
        access.permissions_changed();
        let outcome = match payload.get("agreed") {
            Some(Value::Bool(false)) => "refused",
            _ => "ok",
        };
        access
            .audit(PeerAuditEntry {
                runtime_id: about.0.clone(),
                name: about.1.clone(),
                action: request.to_owned(),
                outcome: outcome.into(),
                ..Default::default()
            })
            .await;
        // Cut connections and notify apps before querying or stopping work so
        // revocation still takes effect even if active-work handling is slow or fails.
        self.follow_peer_access().await;
        self.peer_access_changed();
        let mut cancelled_waiting = None;
        let active_result = if let Some((account_filter, runtime_filter, action)) = active_scope {
            cancelled_waiting = Some(
                self.cancel_waiting_peer_work(
                    account_filter.as_deref(),
                    runtime_filter.as_deref(),
                    &about.1,
                )
                .await,
            );
            let mut found = store
                .active_peer_work(account_filter.as_deref(), runtime_filter.as_deref())
                .await;
            // An Agent that has no task yet must not get it while the user is
            // still asked. Only `keep` lets it go on.
            if let (Ok(active), None) = (&mut found, &action) {
                let waiting: Vec<String> = active
                    .iter()
                    .filter(|item| self.waits_for_peer_task(&item.assignment_id))
                    .map(|item| item.assignment_id.clone())
                    .collect();
                let (stopped, _) = self.stop_peer_work_ids(&waiting, &about.0, &about.1).await;
                active.retain(|item| !stopped.contains(&item.assignment_id));
            }
            match found {
                Err(error) => {
                    tracing::warn!(%error, "failed to list active peer work after closing access");
                    access
                        .audit(PeerAuditEntry {
                            runtime_id: about.0.clone(),
                            name: about.1.clone(),
                            action: "peerAccess.activeWork".into(),
                            outcome: "failed".into(),
                            reason: Some("active_work_lookup_failed".into()),
                            ..Default::default()
                        })
                        .await;
                    Some(json!({"activeWork": [], "activeWorkAction": "failed"}))
                }
                Ok(active) if active.is_empty() => {
                    Some(json!({"activeWork": active, "activeWorkAction": null}))
                }
                Ok(active) => match action {
                    Some(ActiveWorkAction::Stop) => {
                        let ids: Vec<String> = active
                            .iter()
                            .map(|item| item.assignment_id.clone())
                            .collect();
                        let (stopped, had_failure) =
                            self.stop_peer_work_ids(&ids, &about.0, &about.1).await;
                        let outcome = if had_failure { "failed" } else { "stop" };
                        Some(json!({
                            "activeWork": active,
                            "activeWorkAction": outcome,
                            "stoppedAssignmentIds": stopped,
                        }))
                    }
                    Some(ActiveWorkAction::Keep) => {
                        for item in &active {
                            self.keep_peer_start(&item.assignment_id);
                        }
                        Some(json!({
                            "activeWork": active,
                            "activeWorkAction": "keep",
                        }))
                    }
                    None => {
                        let ids: Vec<String> = active
                            .iter()
                            .map(|item| item.assignment_id.clone())
                            .collect();
                        match store
                            .ask_to_stop_peer_work(&ids, &about.0, &about.1, Utc::now())
                            .await
                        {
                            Ok((question_id, is_new)) => {
                                if is_new {
                                    self.announce_question(&question_id).await;
                                }
                                self.notice_room(None);
                                Some(json!({
                                    "activeWork": active,
                                    "activeWorkAction": "asked",
                                    "activeWorkQuestionId": question_id,
                                }))
                            }
                            Err(error) => {
                                tracing::warn!(%error, "failed to ask whether to stop active peer work");
                                access
                                    .audit(PeerAuditEntry {
                                        runtime_id: about.0.clone(),
                                        name: about.1.clone(),
                                        action: "peerAccess.activeWork".into(),
                                        outcome: "failed".into(),
                                        reason: Some("active_work_question_failed".into()),
                                        ..Default::default()
                                    })
                                    .await;
                                Some(json!({"activeWork": active, "activeWorkAction": "failed"}))
                            }
                        }
                    }
                },
            }
        } else {
            None
        };
        let mut status = self.peer_access_status().await?;
        if let (Some(extra), Some(target)) = (active_result, status.as_object_mut()) {
            if let Some(map) = extra.as_object() {
                for (key, value) in map {
                    target.insert(key.clone(), value.clone());
                }
            }
        }
        if let Some((cancelled, had_failure)) = cancelled_waiting {
            status["cancelledWaiting"] = json!(cancelled);
            if had_failure {
                status["activeWorkAction"] = json!("failed");
            }
        }
        Ok(status)
    }

    /// A task that still waits for its files never began, so it ends whatever
    /// the user decides about running work, and its place and space are free.
    async fn cancel_waiting_peer_work(
        &mut self,
        account: Option<&str>,
        runtime_id: Option<&str>,
        source_name: &str,
    ) -> (Vec<WaitingPeerWork>, bool) {
        let store = self.runtime_store.clone();
        let access = self.account_push.peer_access.clone();
        let waiting = match store.waiting_peer_work(account, runtime_id).await {
            Ok(waiting) => waiting,
            Err(error) => {
                tracing::warn!(%error, "failed to list waiting peer work after closing access");
                access
                    .audit(PeerAuditEntry {
                        runtime_id: runtime_id.unwrap_or_default().to_owned(),
                        name: source_name.to_owned(),
                        action: "peerAccess.activeWork".into(),
                        outcome: "failed".into(),
                        reason: Some("waiting_work_lookup_failed".into()),
                        ..Default::default()
                    })
                    .await;
                return (Vec::new(), true);
            }
        };
        let mut cancelled = Vec::new();
        let mut had_failure = false;
        for item in waiting {
            let (source, command) = (&item.source, &item.command_id);
            let ended = store
                .end_peer_pending_dispatch(
                    source,
                    command,
                    "cancelled",
                    Some("access_closed"),
                    Utc::now(),
                )
                .await;
            let (outcome, reason) = match ended {
                Ok(Some((assignment_id, _))) => {
                    self.discard_peer_files(assignment_id);
                    self.notice_room(Some(&item.project_id));
                    ("ok", None)
                }
                Ok(None) => continue,
                Err(error) => {
                    tracing::warn!(%error, "failed to cancel waiting peer work");
                    had_failure = true;
                    ("failed", Some("waiting_work_not_cancelled".into()))
                }
            };
            access
                .audit(PeerAuditEntry {
                    runtime_id: item.runtime_id.clone(),
                    name: source_name.to_owned(),
                    action: "peerAccess.stopWork".into(),
                    work_id: Some(item.assignment_id.clone()),
                    outcome: outcome.into(),
                    reason,
                })
                .await;
            if outcome == "ok" {
                cancelled.push(item);
            }
        }
        (cancelled, had_failure)
    }

    pub(super) async fn stop_peer_work_ids(
        &mut self,
        assignment_ids: &[String],
        runtime_id: &str,
        source_name: &str,
    ) -> (Vec<String>, bool) {
        let mut stopped = Vec::new();
        let mut had_failure = false;
        let access = self.account_push.peer_access.clone();
        for assignment_id in assignment_ids {
            match self.stop_worker(assignment_id).await {
                Ok(_) => {
                    stopped.push(assignment_id.clone());
                    access
                        .audit(PeerAuditEntry {
                            runtime_id: runtime_id.to_owned(),
                            name: source_name.to_owned(),
                            action: "peerAccess.stopWork".into(),
                            work_id: Some(assignment_id.clone()),
                            outcome: "ok".into(),
                            reason: None,
                        })
                        .await;
                }
                Err(error) => {
                    let message = error.to_string();
                    if message.contains("not active any more") {
                        continue;
                    }
                    had_failure = true;
                    tracing::warn!(%error, assignment_id, "failed to stop revoked peer work");
                    access
                        .audit(PeerAuditEntry {
                            runtime_id: runtime_id.to_owned(),
                            name: source_name.to_owned(),
                            action: "peerAccess.stopWork".into(),
                            work_id: Some(assignment_id.clone()),
                            outcome: "failed".into(),
                            reason: error.error_code().map(str::to_owned),
                        })
                        .await;
                }
            }
        }
        (stopped, had_failure)
    }

    async fn peer_source_name(&self, account: &str, id: &str) -> HostResult<(String, String)> {
        let sources = self.runtime_store.peer_sources(account).await;
        let sources = sources.map_err(stored)?;
        let source = sources.into_iter().find(|s| s.runtime_id == id);
        source
            .map(|s| (s.runtime_id, s.name))
            .ok_or_else(|| HostError::state("This computer is not in the list."))
    }

    /// The relay runs only while it serves phones or other computers.
    async fn follow_peer_access(&mut self) {
        let open = self.account_push.peer_access.is_open().await;
        let needed = self.mobile_gateway.is_some() || open;
        if needed != self.account_push.relay_task.is_some() {
            Box::pin(self.restart_remote_relay()).await;
            self.schedule_shutdown_if_idle();
        }
    }

    pub(super) fn peer_access_changed(&mut self) {
        self.broadcast_authenticated(event("peerAccessChanged", json!({})));
    }

    async fn handle_peer_hosts(
        &mut self,
        client_id: u64,
        request_id: i64,
        request: &str,
        payload: &Value,
    ) -> HostResult<()> {
        if !self.account_push.private_cloud_enabled {
            return Err(HostError::state(
                "Private cloud is disabled. Explicitly enable your own server first.",
            ));
        }
        let account = self.peer_account().await?;
        let store = self.runtime_store.clone();
        let service = self.account_push.service.clone();
        let inbox = self.inbox.clone();
        let done = move |result| {
            let _ = inbox.send(ServerCommand::DeferredRequestFinished {
                client_id,
                request_id,
                result,
            });
        };
        let admission = self.deferred_admission.clone();
        let class = DeferredRequestClass::Bulk;
        match request {
            "peerHosts.dispatch" | "peerHosts.stop" | "peerHosts.events" | "peerHosts.work" => {
                let kind = request.to_owned();
                let body = payload.clone();
                admission.schedule(class, request, Some(client_id), async move {
                    done(super::remote_work::local(&service, &store, &account, &kind, body).await);
                })
            }
            "peerHosts.list" => admission.schedule(class, request, Some(client_id), async move {
                done(hosts(&service, &store, &account).await);
            }),
            "peerHosts.connect" => {
                let which: Which = parse_payload(payload)?;
                self.account_push.peer_question = None;
                let inbox = self.inbox.clone();
                admission.schedule(class, request, Some(client_id), async move {
                    let asked = ask(&service, &which.runtime_id).await;
                    let _ = inbox.send(ServerCommand::PeerHostAsked {
                        client_id,
                        request_id,
                        result: asked.map_err(|error| peer_failure(&error)),
                    });
                })
            }
            "peerHosts.refresh" => {
                let which: Which = parse_payload(payload)?;
                let targets = store.peer_targets(&account).await.map_err(stored)?;
                let target = targets
                    .into_iter()
                    .find(|t| t.runtime_id == which.runtime_id);
                let Some(target) = target else {
                    return Err(refused("not_confirmed", "Connect to this computer first."));
                };
                admission.schedule(class, request, Some(client_id), async move {
                    done(look(&service, &store, &account, target).await);
                })
            }
            "peerHosts.confirm" => {
                let reply: Reply = parse_payload(payload)?;
                let asked = self.account_push.peer_question.take().filter(|asked| {
                    asked.request_id == reply.request_id
                        && asked.code == reply.code
                        && asked.account_id == account
                        && asked.expires_at > Utc::now()
                        && asked.relay_current()
                });
                let Some(asked) = asked else {
                    return Err(refused(
                        "pairing_expired",
                        "This request is gone. Start again.",
                    ));
                };
                if reply.agreed {
                    let key = &asked.public_key;
                    let saved = store.confirm_peer_pairing(
                        &account,
                        &asked.runtime_id,
                        &asked.name,
                        key,
                        Some(asked.expires_at),
                    );
                    saved.await.map_err(stored)?;
                }
                self.account_push
                    .peer_access
                    .audit(PeerAuditEntry {
                        runtime_id: asked.runtime_id.clone(),
                        name: asked.name.clone(),
                        action: "peerHosts.confirm".into(),
                        outcome: if reply.agreed { "ok" } else { "refused" }.into(),
                        ..Default::default()
                    })
                    .await;
                self.client_write(client_id, ok_response(request_id, json!({})));
                self.peer_access_changed();
                Ok(())
            }
            "peerHosts.forget" => {
                let which: Which = parse_payload(payload)?;
                let known_name = store
                    .peer_targets(&account)
                    .await
                    .map_err(stored)?
                    .into_iter()
                    .find(|t| t.runtime_id == which.runtime_id)
                    .map(|t| t.name)
                    .unwrap_or_default();
                let gone = store.forget_peer_target(&account, &which.runtime_id).await;
                gone.map_err(stored)?;
                self.account_push
                    .peer_access
                    .audit(PeerAuditEntry {
                        runtime_id: which.runtime_id,
                        name: known_name,
                        action: "peerHosts.forget".into(),
                        outcome: "ok".into(),
                        ..Default::default()
                    })
                    .await;
                self.client_write(client_id, ok_response(request_id, json!({})));
                self.peer_access_changed();
                Ok(())
            }
            _ => Err(HostError::state("Unknown request about other computers.")),
        }
    }

    pub(super) fn peer_host_asked(
        &mut self,
        client_id: u64,
        request_id: i64,
        result: HostResult<OutgoingQuestion>,
    ) {
        // An answer from a server that is not used any more puts no card back.
        let result = result.and_then(|question| match question.relay_current() {
            true => Ok(question),
            false => Err(peer_failure(&PeerError::RelayChanged)),
        });
        let response = match result {
            Ok(question) => {
                let response = ok_response(request_id, json!(question));
                self.account_push.peer_question = Some(question);
                response
            }
            Err(error) => error_response(request_id, &error),
        };
        self.client_write(client_id, response);
        self.schedule_shutdown_if_idle();
    }
}

#[cfg(all(test, feature = "isolated-host-conformance"))]
mod confirm_audit_tests {
    use super::*;
    use crate::terminal_host::alera_account::cloud_base_url::{
        PRIVATE_CLOUD_CONSENT_KEY, SERVER_ORIGIN_KEY,
    };
    use crate::terminal_host::server::actor_test_harness::test_actor;
    use crate::terminal_host::server::ClientState;
    use alera_core::runtime::RuntimeStore;
    use std::collections::HashMap;

    const ORIGIN: &str = "http://127.0.0.1:9";

    fn question(expires_at: DateTime<Utc>) -> OutgoingQuestion {
        OutgoingQuestion {
            lease: None,
            account_id: "account".into(),
            public_key: "key".into(),
            runtime_id: "other".into(),
            name: "Other".into(),
            request_id: "request".into(),
            code: "123456".into(),
            expires_at,
        }
    }

    async fn actor_with_account(
        signed_in: bool,
    ) -> (
        tempfile::TempDir,
        super::super::ServerActor,
        tokio::sync::mpsc::UnboundedReceiver<crate::terminal_host::client::ClientFrame>,
    ) {
        let _isolated = crate::test_environment::set(&[("ALERA_TEST_ISOLATED_HOST", "1")]);
        let dir = tempfile::tempdir().unwrap();
        {
            let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
            store.set_metadata(SERVER_ORIGIN_KEY, ORIGIN).await.unwrap();
            store
                .set_metadata(PRIVATE_CLOUD_CONSENT_KEY, ORIGIN)
                .await
                .unwrap();
        }
        let (client, output) = super::super::ClientHandle::test_channels();
        let clients = HashMap::from([(1, ClientState::local(client, true))]);
        let actor = test_actor(&dir, clients, HashMap::new()).await;
        assert!(actor.account_push.private_cloud_enabled);
        if signed_in {
            actor
                .account_push
                .service
                .install_isolated_account("account")
                .await
                .unwrap();
        }
        drop(_isolated);
        (dir, actor, output)
    }

    async fn actor() -> (
        tempfile::TempDir,
        super::super::ServerActor,
        tokio::sync::mpsc::UnboundedReceiver<crate::terminal_host::client::ClientFrame>,
    ) {
        actor_with_account(true).await
    }

    #[tokio::test]
    async fn peer_dispatch_confirm_records_both_answers() {
        let (_dir, mut actor, _output) = actor().await;
        actor.account_push.peer_question =
            Some(question(Utc::now() + chrono::Duration::minutes(5)));
        actor
            .handle_peer_request(
                1,
                1,
                "peerHosts.confirm",
                &json!({"requestId":"request","code":"123456","agreed":true}),
            )
            .await
            .unwrap();
        let audit = actor.runtime_store.peer_audit(10).await.unwrap();
        assert_eq!(audit.len(), 1);
        assert_eq!(audit[0].entry.action, "peerHosts.confirm");
        assert_eq!(audit[0].entry.outcome, "ok");
        assert_eq!(audit[0].entry.runtime_id, "other");
        let targets = actor.runtime_store.peer_targets("account").await.unwrap();
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0].runtime_id, "other");

        actor.account_push.peer_question =
            Some(question(Utc::now() + chrono::Duration::minutes(5)));
        actor
            .handle_peer_request(
                1,
                2,
                "peerHosts.confirm",
                &json!({"requestId":"request","code":"123456","agreed":false}),
            )
            .await
            .unwrap();
        let audit = actor.runtime_store.peer_audit(10).await.unwrap();
        assert!(audit.iter().any(|row| row.entry.outcome == "refused"));
        assert_eq!(
            actor
                .runtime_store
                .peer_targets("account")
                .await
                .unwrap()
                .len(),
            1
        );

        actor.account_push.peer_question =
            Some(question(Utc::now() - chrono::Duration::minutes(5)));
        let expired = actor
            .handle_peer_request(
                1,
                3,
                "peerHosts.confirm",
                &json!({"requestId":"request","code":"123456","agreed":true}),
            )
            .await
            .unwrap_err();
        assert_eq!(expired.error_code(), Some("pairing_expired"));
        assert_eq!(actor.runtime_store.peer_audit(10).await.unwrap().len(), 2);

        actor
            .handle_peer_request(1, 4, "peerHosts.forget", &json!({"runtimeId":"other"}))
            .await
            .unwrap();
        let audit = actor.runtime_store.peer_audit(10).await.unwrap();
        assert_eq!(audit[0].entry.action, "peerHosts.forget");
        assert_eq!(audit[0].entry.outcome, "ok");
        assert_eq!(audit[0].entry.name, "Other");
    }

    async fn seed_peer_assignment(
        store: &RuntimeStore,
        account: &str,
        runtime: &str,
        command: &str,
        title: &str,
    ) -> String {
        let now = Utc::now().to_rfc3339();
        let id = uuid::Uuid::new_v4().to_string();
        let source = json!([account, runtime, "key"]).to_string();
        sqlx::query("INSERT INTO projects(id,name,repoPath,createdAt,updatedAt,kind) VALUES('project','Project','/tmp/project',?,?,'git') ON CONFLICT(id) DO NOTHING")
            .bind(&now)
            .bind(&now)
            .execute(store.pool())
            .await
            .unwrap();
        sqlx::query("INSERT INTO workspaces(id,instanceId,hostId,projectId,name,path,createdAt,updatedAt,kind,status) VALUES('workspace','ws-inst','local','project','Main','/tmp/project',?,?,'primary','active') ON CONFLICT(id) DO NOTHING")
            .bind(&now)
            .bind(&now)
            .execute(store.pool())
            .await
            .unwrap();
        // Match bot_assignment_store: insert peerCommands before botAssignments so the peerStart trigger writes seq=1.
        sqlx::query("INSERT INTO peerCommands(source,command,body,assignment,day) VALUES(?,?, '{}', ?, date('now'))")
            .bind(&source)
            .bind(command)
            .bind(&id)
            .execute(store.pool())
            .await
            .unwrap();
        sqlx::query("INSERT INTO botAssignments(id,botId,chatId,title,task,projectId,workspaceId,workspaceInstanceId,workspaceName,profileId,profileName,agentType,state,reportTruncated,createdAt,updatedAt) VALUES(?,'user','peer-chat',?,'task','project','workspace','ws-inst','Main','worker','Worker','codex','running',0,?,?)")
            .bind(&id)
            .bind(title)
            .bind(&now)
            .bind(&now)
            .execute(store.pool())
            .await
            .unwrap();
        id
    }

    #[tokio::test]
    async fn revoke_and_disable_handle_only_affected_active_peer_work() {
        let (_dir, mut actor, _output) = actor().await;
        let store = actor.runtime_store.clone();
        let settings = PeerAccessSettings {
            enabled: true,
            project_ids: ["project".to_owned()].into_iter().collect(),
            ..Default::default()
        };
        store.set_peer_access_settings(&settings).await.unwrap();
        store
            .approve_peer_source("account", "source-a", "Laptop A", "key")
            .await
            .unwrap();
        store
            .approve_peer_source("account", "source-b", "Desktop B", "key")
            .await
            .unwrap();
        let task_a = seed_peer_assignment(&store, "account", "source-a", "cmd-a", "Task A").await;
        let task_b = seed_peer_assignment(&store, "account", "source-b", "cmd-b", "Task B").await;

        // 1) Revoking source-a without activeWork revokes immediately and posts a room question.
        let status = actor
            .handle_peer_access("peerAccess.revoke", &json!({"runtimeId":"source-a"}))
            .await
            .unwrap();
        assert_eq!(status["activeWorkAction"], "asked");
        assert_eq!(status["activeWork"].as_array().unwrap().len(), 1);
        assert_eq!(status["activeWork"][0]["assignmentId"], task_a);
        let qid = status["activeWorkQuestionId"].as_str().unwrap().to_owned();
        let sources = store.peer_sources("account").await.unwrap();
        assert_eq!(
            sources
                .iter()
                .find(|s| s.runtime_id == "source-a")
                .unwrap()
                .state,
            alera_core::runtime::PeerSourceState::Revoked
        );
        // Answering Stop stops only source-a's task, leaving source-b running.
        actor
            .answer_room_question(
                serde_json::from_value(json!({
                    "messageId": uuid::Uuid::new_v4().to_string(),
                    "questionId": qid,
                    "choices": [[0]],
                }))
                .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            store.bot_assignment(&task_a).await.unwrap().unwrap().state,
            alera_core::runtime::BotAssignmentState::Stopped
        );
        assert_eq!(
            store.bot_assignment(&task_b).await.unwrap().unwrap().state,
            alera_core::runtime::BotAssignmentState::Running
        );

        // 2) Explicit activeWork: "keep" removes source-b without stopping its task or asking.
        let keep = actor
            .handle_peer_access(
                "peerAccess.forgetSource",
                &json!({"runtimeId":"source-b","activeWork":"keep"}),
            )
            .await
            .unwrap();
        assert_eq!(keep["activeWorkAction"], "keep");
        assert!(keep.get("activeWorkQuestionId").is_none());
        assert_eq!(
            store.bot_assignment(&task_b).await.unwrap().unwrap().state,
            alera_core::runtime::BotAssignmentState::Running
        );

        // 3) Turning off the whole switch with activeWork: "stop" stops remaining active peer work.
        let mut off = settings.clone();
        off.enabled = false;
        let disabled = actor
            .handle_peer_access(
                "peerAccess.update",
                &json!({"expected": settings, "settings": off, "activeWork": "stop"}),
            )
            .await
            .unwrap();
        assert_eq!(disabled["activeWorkAction"], "stop");
        assert_eq!(disabled["stoppedAssignmentIds"], json!([task_b]));
        assert_eq!(
            store.bot_assignment(&task_b).await.unwrap().unwrap().state,
            alera_core::runtime::BotAssignmentState::Stopped
        );
    }

    #[tokio::test]
    async fn active_work_failure_still_cuts_connections_and_audits() {
        let (_dir, mut actor, _output) = actor().await;
        let store = actor.runtime_store.clone();
        let settings = PeerAccessSettings {
            enabled: true,
            project_ids: ["project".to_owned()].into_iter().collect(),
            ..Default::default()
        };
        store.set_peer_access_settings(&settings).await.unwrap();
        store
            .approve_peer_source("account", "source-a", "Laptop A", "key")
            .await
            .unwrap();
        seed_peer_assignment(&store, "account", "source-a", "cmd-a", "Task A").await;
        let sub = actor.account_push.peer_access.subscribe();
        actor.account_push.relay_task = Some(tokio::spawn(std::future::pending()));
        // Force ask_to_stop_peer_work to fail after closing access.
        sqlx::query("DROP TABLE roomPeerStopQuestions")
            .execute(store.pool())
            .await
            .unwrap();
        let mut off = settings.clone();
        off.enabled = false;
        let status = actor
            .handle_peer_access(
                "peerAccess.update",
                &json!({"expected": settings, "settings": off}),
            )
            .await
            .unwrap();
        assert_eq!(status["open"], false);
        assert_eq!(status["activeWorkAction"], "failed");
        assert!(sub.has_changed().unwrap());
        assert!(actor.account_push.relay_task.is_none());
        let audit = store.peer_audit(10).await.unwrap();
        assert!(audit
            .iter()
            .any(|row| row.entry.action == "peerAccess.activeWork"
                && row.entry.outcome == "failed"
                && row.entry.reason.as_deref() == Some("active_work_question_failed")));
    }

    #[tokio::test]
    async fn signed_out_close_still_finds_active_peer_work() {
        let (_dir, mut actor, _output) = actor_with_account(false).await;
        let store = actor.runtime_store.clone();
        let settings = PeerAccessSettings {
            enabled: true,
            project_ids: ["project".to_owned()].into_iter().collect(),
            ..Default::default()
        };
        store.set_peer_access_settings(&settings).await.unwrap();
        let task_a = seed_peer_assignment(&store, "account", "source-a", "cmd-a", "Task A").await;
        let mut off = settings.clone();
        off.enabled = false;
        let status = actor
            .handle_peer_access(
                "peerAccess.update",
                &json!({"expected": settings, "settings": off}),
            )
            .await
            .unwrap();
        assert_eq!(status["signedIn"], false);
        assert_eq!(status["activeWorkAction"], "asked");
        assert_eq!(status["activeWork"].as_array().unwrap().len(), 1);
        assert_eq!(status["activeWork"][0]["assignmentId"], task_a);
    }

    #[tokio::test]
    async fn stale_generation_pairing_reply_does_not_restore_card() {
        let (_dir, mut actor, mut output) = actor().await;
        let generation = crate::terminal_host::alera_account::RelayGeneration::default();
        let mut stale = question(Utc::now() + chrono::Duration::minutes(5));
        stale.lease = Some(generation.lease());
        generation.retire();
        assert!(!stale.relay_current());

        actor.peer_host_asked(1, 7, Ok(stale));
        assert!(actor.account_push.peer_question.is_none());

        let frame = output.try_recv().expect("expected error reply frame");
        let value = frame
            .as_json()
            .unwrap_or_else(|| panic!("expected json frame, got {frame:?}"));
        assert_eq!(value["id"], 7);
        assert_eq!(value["ok"], false);
        assert_eq!(
            value["error"],
            peer_failure(&PeerError::RelayChanged).wire_message()
        );
    }
}

#[cfg(test)]
mod unanswered_state_tests {
    use super::*;

    #[test]
    fn a_request_without_an_answer_expires() {
        let now = Utc::now();
        let ago = |minutes| now - chrono::Duration::minutes(minutes);
        assert_eq!(unanswered_state(None, ago(4), now), "waiting");
        assert_eq!(unanswered_state(None, ago(6), now), "pairingExpired");
        // Confirmed just before the other computer dropped the request.
        assert_eq!(
            unanswered_state(Some(ago(1)), ago(2), now),
            "pairingExpired"
        );
        let later = now + chrono::Duration::minutes(1);
        assert_eq!(unanswered_state(Some(later), ago(1), now), "waiting");
    }
}
