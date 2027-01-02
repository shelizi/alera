//! Work the user sends to another computer from the group chat, and what is
//! shown of it. The other computer checks every request itself and owns the
//! work. This one never guesses how it stands there.
use super::peer_access_requests::{look, peer_failure, SOURCE_CHANGED};
use super::remote_files::{ask_turn, prepare_outgoing_manifest, sends_to, PreparedFiles};
use super::remote_lead_work::check_in_charge;
use super::remote_work::{follow, key, to_target};
use super::room_attachments::check_worker_text;
use super::room_page::{start_of, MAX_START};
use super::room_requests::{check_text, parse, stored};
use super::{ServerActor, ServerCommand};
use crate::management_actions::WorkerChoice;
use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::peer_access::PEER_MODEL_CHOICE_FEATURE;
use crate::terminal_host::peer_access::{
    connection::PeerError, scope::Catalog, shown_name, PEER_LEAD_WORK_FEATURE,
};
use alera_core::runtime::{
    BotAssignmentState, NewRemoteRoomWork, PeerActor, PeerOwner, PeerTarget, RemoteRoomWork,
    RoomAttachment, RoomDelivery, RoomMessage, RuntimeStore, USER_ASSIGNMENTS,
};
use chrono::Utc;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use tokio::time::Instant;

/// A list that was just read is not read again for the next letter.
const FRESH: Duration = Duration::from_secs(30);
/// An answer that takes longer does not come any more.
const LOOKS_FOR: Duration = Duration::from_secs(60);
/// How long a request of the lead waits for a newer list.
const LOOK_FIRST: Duration = Duration::from_secs(20);
/// A computer that did not answer is not waited for again within this time.
const FAILED_FOR: Duration = Duration::from_secs(60);
/// The work may go on while the wish to stop it is on its way.
const STOP_TRIES: usize = 3;
const MAX_OPEN: i64 = 200;

const SIGNED_OUT: &str = "Sign in to Alera to reach the other computer.";
const NOT_PAIRED: &str = "This computer is not connected to the other one any more.";
const NOT_FOLLOWED: &str = "This computer is not connected to the other one any more. Connect to it again to follow this work.";
/// Another key may be another computer, which must never get hold of the work.
pub(super) const OTHER_KEY: &str = "This work began before the other computer got a new key, so it cannot be followed or stopped from here. Open Alera there to see it.";
const WRITTEN_FOR_OTHER_KEY: &str =
    "The other computer got a new key after this was written. Send it as a new message.";

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StartRemote {
    pub(super) message_id: String,
    pub(super) runtime_id: String,
    pub(super) project_id: String,
    pub(super) workspace_id: String,
    pub(super) profile_id: String,
    pub(super) text: String,
    pub(super) attachments: Option<Value>,
    /// Like those of `startRoomWorker`, for this start only.
    pub(super) model: Option<String>,
    pub(super) effort: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct RemoteProjects {
    /// Also asks the other computers what they offer now.
    #[serde(default)]
    pub(super) refresh: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct CheckRemote {
    assignment_id: String,
}

/// A message that may be sent, without its files.
pub(super) struct RemoteStart {
    account: String,
    target: PeerTarget,
    pub(super) new: NewRemoteRoomWork,
    pub(super) body: Value,
}

struct Seen {
    at: Instant,
    /// None while the answer is awaited.
    state: Option<String>,
    /// The last look that found it not answering, kept while it is asked again.
    failed_at: Option<Instant>,
}

/// By account and computer.
#[derive(Default)]
pub(super) struct RemoteHosts(HashMap<(String, String), Seen>);

/// The work the other computer is asked about because the user wants to know.
#[derive(Default)]
pub(super) struct RemoteChecks(Arc<Mutex<HashSet<String>>>);

impl RemoteChecks {
    /// None while it is asked already.
    pub(super) fn begin(&self, id: &str) -> Option<RemoteCheck> {
        let mut asked = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        asked.insert(id.to_owned()).then(|| RemoteCheck {
            all: self.0.clone(),
            id: id.to_owned(),
        })
    }

    pub(super) fn all(&self) -> HashSet<String> {
        let asked = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        asked.clone()
    }
}

/// Ends with the task that asks, however that ends.
pub(super) struct RemoteCheck {
    all: Arc<Mutex<HashSet<String>>>,
    id: String,
}

impl Drop for RemoteCheck {
    fn drop(&mut self) {
        let mut asked = self.all.lock().unwrap_or_else(PoisonError::into_inner);
        asked.remove(&self.id);
    }
}

/// The computers this one may ask, as the user knows them.
struct Known {
    signed_in: bool,
    targets: Vec<PeerTarget>,
    names: HashMap<String, String>,
    keys: HashSet<String>,
    checks: HashSet<String>,
}

/// Its lead does not look by itself. Ignored for work of the user.
pub(super) async fn tell_lead_of_failure(store: &RuntimeStore, command: &str) {
    let told = async {
        let message = store.room_message(command).await?;
        let failed = message.filter(|it| it.delivery == Some(RoomDelivery::Failed));
        if let Some(message) = failed {
            let problem = message.problem.unwrap_or_default();
            let key = format!("dispatch:{}", Utc::now().timestamp());
            let news = format!("It could not be sent with its files: {problem}");
            store
                .tell_remote_problem(command, &key, &news, Utc::now())
                .await?;
        }
        anyhow::Ok(())
    };
    if let Err(error) = told.await {
        tracing::warn!("a lead was not told about a task: {error}");
    }
}

pub(super) fn words(error: &HostError) -> String {
    match error {
        HostError::State(text)
        | HostError::Unauthorized(text)
        | HostError::Timeout(text)
        | HostError::Format(text)
        | HostError::Conflict { message: text, .. } => text.clone(),
    }
}

/// Two computers can have the same name. Then the ID tells them apart.
fn names(targets: &[PeerTarget]) -> HashMap<String, String> {
    let name = |target: &PeerTarget| shown_name(&target.name);
    let named = targets.iter().map(|target| {
        let own = name(target);
        let same = targets.iter().filter(|other| name(other) == own).count() > 1;
        let start: String = target.runtime_id.chars().take(4).collect();
        let shown = if same {
            format!("{own} ({start})")
        } else {
            own
        };
        (target.runtime_id.clone(), shown)
    });
    named.collect()
}

fn active(state: &str) -> bool {
    serde_json::from_value::<BotAssignmentState>(json!(state)).is_ok_and(|state| state.is_active())
}

/// Why nothing can be sent to a computer in this state, or None.
fn state_problem(state: &str) -> Option<String> {
    let error = match state {
        "allowed" => return None,
        "waiting" => return Some("The other computer did not approve this one yet.".into()),
        "offline" => PeerError::Offline,
        // The connection was not possible, unlike a computer with enough work.
        "busy" => PeerError::Busy,
        "notAccepting" => PeerError::NotAccepting,
        "refusedOrOutdated" => PeerError::Refused,
        "thisDeviceNotApproved" => PeerError::NotApprovedHere,
        "keyChanged" => PeerError::KeyChanged,
        "serverOutdated" => PeerError::ServerOutdated,
        "serverUnavailable" => PeerError::ServerUnavailable,
        "invalidAnswer" => PeerError::InvalidAnswer,
        code => PeerError::Told(code.to_owned()),
    };
    Some(words(&peer_failure(&error)))
}

/// Keeps what became of one look at work on another computer. True when the
/// group chat shows something else now.
pub(super) async fn remote_work_followed(
    store: &RuntimeStore,
    command: &str,
    before: i64,
    attempt: Option<i64>,
    result: &HostResult<Value>,
) -> bool {
    let followed = async {
        let Some(work) = store.remote_room_work(command).await? else {
            return Ok(false);
        };
        let mut changed = work.version != before;
        let problem = result.as_ref().err().map(words);
        let missing = matches!(result, Err(error) if error.error_code() == Some("not_found"));
        let refusal = result.as_ref().err().filter(|error| {
            error
                .error_code()
                .is_some_and(super::remote_work::no_longer_accepted)
        });
        if let Some(refusal) = refusal {
            if store
                .refuse_remote_files(command, &words(refusal), Utc::now())
                .await?
            {
                tell_lead_of_failure(store, command).await;
                return Ok(true);
            }
        }
        if missing && work.version == 0 {
            changed |= store
                .settle_remote_room_work(command, attempt, None)
                .await?;
        }
        changed |= store
            .set_remote_room_contact(command, attempt, problem.as_deref())
            .await?;
        anyhow::Ok(changed)
    };
    followed.await.unwrap_or_else(|error| {
        tracing::warn!("work on another computer was not updated: {error}");
        false
    })
}

/// Whether there is something to ask for. What is being sent right now may not
/// be there yet, and what surely never arrived is not asked for.
fn follows(work: &RemoteRoomWork) -> bool {
    work.open && !work.out_of_reach && !(work.version == 0 && work.state == "preparing")
}

fn show(
    work: &RemoteRoomWork,
    known: &Known,
    outgoing: &[alera_core::runtime::RemoteOutgoingFile],
) -> Value {
    let host = known.names.get(&work.runtime_id).unwrap_or(&work.host_name);
    let contact = if !work.open {
        None
    } else if work.out_of_reach {
        Some(SOURCE_CHANGED)
    } else if !known.signed_in {
        Some(SIGNED_OUT)
    } else if !known.keys.contains(&work.target) {
        Some(if known.names.contains_key(&work.runtime_id) {
            OTHER_KEY
        } else {
            NOT_FOLLOWED
        })
    } else {
        work.contact_problem.as_deref()
    };
    let checking = known.checks.contains(&work.command);
    let unsure = contact.is_some() || work.state == "uncertain";
    let can_check = unsure
        && !checking
        && follows(work)
        && known.signed_in
        && known.keys.contains(&work.target)
        && !sends_to(&work.target);
    // What it did last is not what it does while nobody can ask.
    let activity = match work.state.as_str() {
        "running" => "working",
        "needsInput" => "waiting",
        _ => "",
    };
    let activity = match contact {
        None if !activity.is_empty() => json!({"state":activity,"since":work.changed_at}),
        _ => Value::Null,
    };
    let updated = work.changed_at.as_ref().unwrap_or(&work.created_at);
    let files: Vec<Value> = outgoing
        .iter()
        .map(|file| {
            json!({
                "messageId": file.command,
                "fileId": file.file_id,
                "name": file.name,
                "size": file.expected_size,
                "sentBytes": file.sent_bytes,
                "state": file.state,
                "problem": file.problem,
            })
        })
        .collect();
    // An older app shows the title and does not know the rest.
    // Without an owner the other computer takes no orders but a stop.
    let ended = matches!(
        work.state.as_str(),
        "accepted" | "stopped" | "failed" | "lost"
    );
    let ordered = work.owner.is_some() && !ended && !work.out_of_reach;
    let taken_over = work.owner.is_some_and(PeerOwner::is_here);
    let mut remote = json!({"runtimeId":work.runtime_id,"hostName":host,
        "projectName":work.project_name,"title":work.title,"contact":contact,
        "arrived":work.version > 0,"checking":checking,"canCheck":can_check,
        "stopping":work.stopping,"stopProblem":work.stop_problem,
        "owner":work.owner,"ownerSince":work.owner_since,"takenOver":taken_over,
        "leadBotId":work.bot_id,"background":work.background,"acceptedBy":work.accepted_by,
        "canAccept":ordered && work.state == "reported",
        "canTakeBack":ordered && taken_over});
    if !files.is_empty() {
        remote["files"] = json!(files);
    }
    // What the other computer was asked for, which it takes or refuses.
    remote["model"] = json!(work.model);
    remote["effort"] = json!(work.effort);
    let note = work.model_note.as_deref();
    remote["modelNote"] = json!(note.map(super::remote_agent_models::refusal_words));
    json!({"id":work.command,"botId":USER_ASSIGNMENTS,"chatId":"",
        "title":format!("{host} / {}", work.title),"workerBotId":null,
        "state":work.state,"projectId":work.project,"workspaceId":"",
        "workspaceInstanceId":"","createdAt":work.created_at,
        "workspaceName":work.workspace_name,"profileName":work.profile_name,
        "followed":false,"agentType":work.agent_type,"tabId":null,"sessionId":null,
        "canBeTold":ordered,"canClose":false,"canReopen":false,
        "updatedAt":updated,"reportedAt":work.reported_at,"endedAt":null,
        "lastError":null,"acceptedBy":null,"acceptedEvidence":null,"approval":null,
        "activity":activity,"cache":null,"reportMessageId":work.report_message_id,
        "remote":remote})
}

impl ServerActor {
    /// The account, unless this Host may not reach other computers at all.
    async fn remote_account(&self) -> HostResult<Option<String>> {
        if !self.account_push.private_cloud_enabled {
            return Ok(None);
        }
        let account = self.runtime_store.alera_account().await.map_err(stored)?;
        Ok(account.map(|account| account.account_id))
    }

    async fn known_hosts(&self) -> HostResult<Known> {
        let account = self.remote_account().await?;
        let targets = match &account {
            Some(account) => self.runtime_store.peer_targets(account).await,
            None => Ok(Vec::new()),
        }
        .map_err(stored)?;
        let account = account.as_deref();
        let keys = targets.iter().map(|t| key(account.unwrap_or_default(), t));
        Ok(Known {
            signed_in: account.is_some(),
            names: names(&targets),
            keys: keys.collect(),
            checks: self.rooms.remote_checks.all(),
            targets,
        })
    }

    pub(super) async fn is_remote_work(&self, id: &str) -> HostResult<bool> {
        let found = self.runtime_store.remote_room_work(id).await;
        Ok(found.map_err(stored)?.is_some())
    }

    async fn show_remote(&self, found: &[RemoteRoomWork]) -> HostResult<Vec<Value>> {
        if found.is_empty() {
            return Ok(Vec::new());
        }
        let known = self.known_hosts().await?;
        let ids: Vec<&str> = found.iter().map(|work| work.command.as_str()).collect();
        let files = self
            .runtime_store
            .remote_outgoing_files_named(&ids)
            .await
            .map_err(stored)?;
        Ok(found
            .iter()
            .map(|work| {
                let outgoing = files.get(&work.command).map(Vec::as_slice).unwrap_or(&[]);
                show(work, &known, outgoing)
            })
            .collect())
    }

    /// What these messages speak of, and what still runs.
    pub(super) async fn remote_work_in_room(
        &self,
        messages: &[RoomMessage],
        project: Option<&str>,
    ) -> HostResult<Vec<Value>> {
        let store = &self.runtime_store;
        let ids: Vec<&str> = messages
            .iter()
            .map(|message| message.assignment_id.as_deref().unwrap_or(&message.id))
            .collect();
        let mut found = store.remote_room_work_named(&ids).await.map_err(stored)?;
        let open = store.latest_remote_room_work(project, true, MAX_OPEN).await;
        for work in open.map_err(stored)? {
            if found.iter().all(|known| known.command != work.command) {
                found.push(work);
            }
        }
        self.show_remote(&found).await
    }

    pub(super) async fn add_remote_board(
        &self,
        shown: &mut Vec<Value>,
        project: Option<&str>,
        limit: i64,
    ) -> HostResult<()> {
        let store = &self.runtime_store;
        let found = store.latest_remote_room_work(project, false, limit).await;
        let found = found.map_err(stored)?;
        let mut remote = self.show_remote(&found).await?;
        for (value, work) in remote.iter_mut().zip(&found) {
            let report = work.report.as_deref();
            value["report"] = json!(report.map(|text| start_of(text, MAX_START)));
        }
        shown.append(&mut remote);
        Ok(())
    }

    /// With one computer only, nothing is added.
    pub(super) async fn add_remote_work(&self, room: &mut Value) -> HostResult<()> {
        let known = self.known_hosts().await?;
        if !known.targets.is_empty() {
            let peers = known.targets.iter();
            let peers =
                peers.map(|t| json!({"runtimeId":t.runtime_id,"name":known.names[&t.runtime_id]}));
            room["peers"] = peers.collect();
        }
        let projects = self.runtime_store.remote_room_projects().await;
        let projects = projects.map_err(stored)?;
        if !projects.is_empty() {
            let projects = projects.iter().map(|item| {
                let host = known.names.get(&item.runtime_id).unwrap_or(&item.host_name);
                json!({"projectId":item.project,"runtimeId":item.runtime_id,"hostName":host,
                    "name":item.name})
            });
            room["remoteProjects"] = projects.collect();
        }
        Ok(())
    }

    /// Answers at once with what is known. Whoever asked reads it again after
    /// the next change of the group chat.
    pub(super) async fn remote_projects(&mut self, request: RemoteProjects) -> HostResult<Value> {
        let Some(account) = self.remote_account().await? else {
            return Ok(json!({"hosts":[]}));
        };
        let known = self.known_hosts().await?;
        let seen = &mut self.rooms.remote_hosts.0;
        seen.retain(|(of, _), _| *of == account);
        if request.refresh {
            for target in &known.targets {
                let id = (account.clone(), target.runtime_id.clone());
                let recent = seen.get(&id).is_some_and(|seen| {
                    let long = if seen.state.is_some() {
                        FRESH
                    } else {
                        LOOKS_FOR
                    };
                    seen.at.elapsed() < long
                });
                if recent {
                    continue;
                }
                let waits = Seen {
                    at: Instant::now(),
                    state: None,
                    failed_at: seen.get(&id).and_then(|seen| seen.failed_at),
                };
                seen.insert(id, waits);
                let service = self.account_push.service.clone();
                let store = self.runtime_store.clone();
                let inbox = self.inbox.downgrade();
                let (account, target) = (account.clone(), target.clone());
                tokio::spawn(async move {
                    let runtime_id = target.runtime_id.clone();
                    let state = match look(&service, &store, &account, target).await {
                        Ok(seen) => seen["state"].as_str().unwrap_or("offline").to_owned(),
                        Err(error) => {
                            tracing::warn!("another computer was not looked at: {error}");
                            "offline".to_owned()
                        }
                    };
                    if let Some(inbox) = inbox.upgrade() {
                        let _ = inbox.send(ServerCommand::RemoteHostSeen {
                            account,
                            runtime_id,
                            state,
                        });
                    }
                });
            }
        }
        let hosts = known.targets.iter().map(|target| {
            let id = (account.clone(), target.runtime_id.clone());
            let seen = self.rooms.remote_hosts.0.get(&id);
            let answer = seen.and_then(|seen| seen.state.as_deref());
            let state = match (seen, answer) {
                (None, _) => "unknown",
                (Some(_), None) => "looking",
                (Some(_), Some("allowed")) => "ready",
                (Some(_), Some(state)) => state,
            };
            let catalog = target.catalog.clone().unwrap_or_default();
            let supports_attachments = target
                .features
                .iter()
                .any(|feature| feature == crate::terminal_host::peer_access::PEER_FILES_FEATURE);
            json!({"runtimeId":target.runtime_id,"name":known.names[&target.runtime_id],
                "state":state,"problem":answer.and_then(state_problem),
                "catalogAt":target.catalog_at,
                "supportsAttachments":supports_attachments,
                "supportsResults":target.features.iter()
                    .any(|feature| feature == crate::terminal_host::peer_access::PEER_RESULTS_FEATURE),
                "supportsModelChoice":target.features.iter()
                    .any(|feature| feature == PEER_MODEL_CHOICE_FEATURE),
                "projects":catalog.get("projects").cloned().unwrap_or(json!([])),
                "moreProjects":catalog["moreProjects"] == true,
                "profiles":catalog.get("profiles").cloned().unwrap_or(json!([]))})
        });
        Ok(json!({"hosts":hosts.collect::<Vec<_>>()}))
    }

    /// Holds what the lead asks about another computer until its list was read
    /// again, when that was a while ago. The work happens beside the actor.
    pub(super) async fn hold_for_peer_list(
        &mut self,
        client_id: u64,
        request_id: i64,
        request_type: &str,
        payload: &Value,
    ) -> HostResult<bool> {
        let tool = payload["tool"].as_str().unwrap_or_default();
        if request_type != "managementMcp.call"
            || !matches!(tool, "alera.list_projects" | "alera.propose_worker")
        {
            return Ok(false);
        }
        let Some(host) = payload["arguments"]["hostId"].as_str() else {
            return Ok(false);
        };
        let (Some(generation), Some(token)) = (
            payload["generation"].as_str(),
            payload["capability"].as_str(),
        ) else {
            return Ok(false);
        };
        // Everything is checked again when the request is answered.
        if !self.account_push.private_cloud_enabled
            || !self.management_agent.authorize_mcp(generation, token, true)
        {
            return Ok(false);
        }
        let Ok((account, target, _)) = self.remote_target(host).await else {
            return Ok(false);
        };
        let age = target.catalog_at.map(|at| Utc::now() - at);
        if age.is_some_and(|age| age.to_std().is_ok_and(|age| age < FRESH))
            || self.peer_failed_lately(&account, host)
        {
            return Ok(false);
        }
        let service = self.account_push.service.clone();
        let store = self.runtime_store.clone();
        let inbox = self.inbox.clone();
        let payload = payload.clone();
        let key = json!([
            self.runtime_dir,
            service.base_url(),
            account,
            target.runtime_id,
            target.public_key
        ])
        .to_string();
        let seen = inbox.clone();
        let looked = super::peer_list_refresh::shared_look(key, async move {
            let runtime_id = target.runtime_id.clone();
            let looked = look(&service, &store, &account, target);
            // Without an answer in time the request goes on with what is known.
            let state = match tokio::time::timeout(LOOK_FIRST, looked).await {
                Ok(Ok(seen)) => seen["state"].as_str().unwrap_or("offline").to_owned(),
                _ => "offline".to_owned(),
            };
            let _ = seen.send(ServerCommand::RemoteHostSeen {
                account,
                runtime_id,
                state: state.clone(),
            });
            state
        });
        tokio::spawn(async move {
            looked.await;
            let _ = inbox.send(ServerCommand::HeldPeerListRequest {
                client_id,
                request_id,
                payload,
            });
        });
        Ok(true)
    }

    /// What was asked about another computer goes on after its list was read,
    /// or not. Its files are still read beside the actor first.
    pub(super) async fn answer_held_peer_list(
        &mut self,
        client_id: u64,
        request_id: i64,
        payload: Value,
    ) {
        // Whoever asked may have gone meanwhile.
        if self.require_auth(client_id).is_err() {
            return;
        }
        let kind = "managementMcp.call";
        let result = match self
            .hold_lead_files(client_id, request_id, kind, &payload)
            .await
        {
            Ok(true) => return,
            Ok(false) => {
                Box::pin(self.handle_management_mcp_request(client_id, kind, &payload)).await
            }
            Err(error) => Err(error),
        };
        self.finish_deferred_request(client_id, request_id, result);
    }

    pub(super) fn peer_failed_lately(&self, account: &str, runtime_id: &str) -> bool {
        let id = (account.to_owned(), runtime_id.to_owned());
        let seen = self.rooms.remote_hosts.0.get(&id);
        seen.and_then(|seen| seen.failed_at)
            .is_some_and(|at| at.elapsed() < FAILED_FOR)
    }

    pub(super) fn remote_host_seen(&mut self, account: String, runtime_id: String, state: String) {
        let seen = Seen {
            at: Instant::now(),
            failed_at: (state != "allowed").then(Instant::now),
            state: Some(state),
        };
        self.rooms
            .remote_hosts
            .0
            .insert((account, runtime_id), seen);
        self.notice_room(None);
    }

    pub(super) async fn remote_target(
        &self,
        runtime_id: &str,
    ) -> HostResult<(String, PeerTarget, String)> {
        let account = self.remote_account().await?;
        let account = account.ok_or_else(|| HostError::state(SIGNED_OUT))?;
        let mut known = self.known_hosts().await?;
        let mut targets = known.targets.into_iter();
        let target = targets
            .find(|target| target.runtime_id == runtime_id)
            .ok_or_else(|| HostError::state(NOT_PAIRED))?;
        let name = known.names.remove(runtime_id).unwrap_or_default();
        Ok((account, target, name))
    }

    /// Large files are read beside the server actor. What can be refused before
    /// is refused at once.
    pub(super) async fn start_remote_files(
        &mut self,
        client_id: u64,
        request_id: i64,
        request_type: &str,
        payload: &Value,
    ) -> HostResult<()> {
        let phone = request_type.starts_with(super::request_table::MANAGEMENT_PREFIX);
        if phone {
            self.admit_phone_files(client_id, request_type, payload)
                .await?;
        } else {
            self.require_desktop_app(client_id)?;
        }
        let phone = phone.then(|| Box::new(payload.clone()));
        let request: StartRemote = parse(payload)?;
        let (_, files) = self.check_remote_start(&request).await?;
        let runtime_dir = self.runtime_dir.clone();
        let inbox = self.inbox.clone();
        tokio::spawn(async move {
            let id = request.message_id.clone();
            let prepared = prepare_outgoing_manifest(runtime_dir, id, files).await;
            let _ = inbox.send(ServerCommand::RemoteFilesPrepared {
                client_id,
                request_id,
                request: Box::new(request),
                phone,
                prepared,
            });
        });
        Ok(())
    }

    /// The message is stored even when the desktop app that sent it closed
    /// since. A phone, with its `payload`, has to be there and still allowed,
    /// and sends it again with the same ID.
    pub(super) async fn finish_remote_files(
        &mut self,
        client_id: u64,
        phone: Option<Box<Value>>,
        request: StartRemote,
        prepared: HostResult<PreparedFiles>,
    ) -> HostResult<Value> {
        if let Some(payload) = &phone {
            self.require_auth(client_id)?;
            let method = "mobile.management.startRemoteRoomWorker";
            self.admit_phone_files(client_id, method, payload).await?;
        }
        let checked = self.check_remote_start(&request).await?;
        let message = self.store_remote_start(checked, prepared?).await?;
        let mut shown = self.show_message(&message).await?;
        if phone.is_some() {
            super::room_attachments::hide_paths(&mut shown);
        }
        Ok(shown)
    }

    pub(super) async fn start_remote_room_worker(
        &mut self,
        request: StartRemote,
    ) -> HostResult<RoomMessage> {
        let checked = self.check_remote_start(&request).await?;
        let prepared = if checked.1.is_empty() {
            Default::default()
        } else {
            let runtime_dir = self.runtime_dir.clone();
            let id = request.message_id.clone();
            prepare_outgoing_manifest(runtime_dir, id, checked.1.clone()).await?
        };
        self.store_remote_start(checked, prepared).await
    }

    pub(super) async fn check_remote_start(
        &self,
        request: &StartRemote,
    ) -> HostResult<(RemoteStart, Vec<RoomAttachment>)> {
        let local_files = self.room_files(request.attachments.clone()).await?;
        let text = check_text(&request.message_id, &request.text)?;
        check_worker_text(&text)?;
        let (account, target, host) = self.remote_target(&request.runtime_id).await?;
        let supports_files = target
            .features
            .iter()
            .any(|feature| feature == crate::terminal_host::peer_access::PEER_FILES_FEATURE);
        if !local_files.is_empty() && !supports_files {
            return Err(HostError::state(
                "The other computer does not support receiving files yet. Update Alera there.",
            ));
        }
        let catalog = target.catalog.as_ref();
        let catalog: Catalog = catalog
            .and_then(|catalog| serde_json::from_value(catalog.clone()).ok())
            .ok_or_else(|| {
                HostError::state("It is not known yet what the other computer offers. Try again.")
            })?;
        let gone = |code: &str| HostError::state(state_problem(code).unwrap_or_default());
        let mut projects = catalog.projects.iter();
        let project = projects
            .find(|project| project.id == request.project_id)
            .ok_or_else(|| gone("project_denied"))?;
        let mut worktrees = project.worktrees.iter();
        let worktree = worktrees
            .find(|worktree| worktree.id == request.workspace_id)
            .ok_or_else(|| gone("workspace_denied"))?;
        let mut profiles = catalog.profiles.iter();
        let profile = profiles
            .find(|profile| profile.id == request.profile_id)
            .ok_or_else(|| gone("profile_denied"))?;
        let mut body = json!({
            "commandId": request.message_id,
            "projectId": project.id,
            "workspaceId": worktree.id,
            "profileId": profile.id,
            "text": text,
        });
        // An older computer refuses a field it does not know.
        let features = &target.features;
        let choice = WorkerChoice {
            model: request.model.clone(),
            effort: request.effort.clone(),
        };
        if !choice.is_empty() {
            if !features.iter().any(|it| it == PEER_MODEL_CHOICE_FEATURE) {
                return Err(HostError::state(super::remote_agent_models::UPDATE_THERE));
            }
            let chosen = [&choice.model, &choice.effort].into_iter().flatten();
            if !chosen
                .into_iter()
                .all(|value| super::peer_task::is_choice(value))
            {
                return Err(HostError::format(
                    "Expected the name of a model or a thinking level.",
                ));
            }
            choice.add_to(&mut body);
        }
        if features.iter().any(|it| it == PEER_LEAD_WORK_FEATURE) {
            body["origin"] = json!(PeerActor::User);
        }
        let new = NewRemoteRoomWork {
            message_id: request.message_id.clone(),
            target: key(&account, &target),
            runtime_id: target.runtime_id.clone(),
            project_id: project.id.clone(),
            host_name: host,
            project_name: project.name.clone(),
            workspace_name: worktree.name.clone(),
            profile_name: profile.name.clone(),
            agent_type: profile.agent_type.clone(),
            text,
            body: String::new(),
            lead: None,
        };
        let start = RemoteStart {
            account,
            target,
            new,
            body,
        };
        Ok((start, local_files))
    }

    /// Stored before it leaves, so the message survives the end of this Host.
    pub(super) async fn store_remote_start(
        &mut self,
        (start, local_files): (RemoteStart, Vec<RoomAttachment>),
        (manifest, outgoing_records): PreparedFiles,
    ) -> HostResult<RoomMessage> {
        let RemoteStart {
            account,
            target,
            mut new,
            mut body,
        } = start;
        if !manifest.is_empty() {
            body["attachments"] = json!(manifest);
        }
        new.body = body.to_string();
        let has_files = !outgoing_records.is_empty();
        let begun = self
            .runtime_store
            .begin_remote_room_work_with_files(&new, local_files, &outgoing_records, Utc::now())
            .await;
        let (message, first) = begun.map_err(stored)?;
        if first {
            if has_files {
                self.send_remote_work_with_files(account, target, new.message_id, new.body);
            } else {
                self.send_remote_work(account, target, new.message_id, new.body);
            }
            self.notice_room(None);
        }
        Ok(message)
    }

    /// The same command again, so the other computer never starts it twice.
    pub(super) async fn retry_remote_work(&mut self, id: &str) -> HostResult<RoomMessage> {
        let store = self.runtime_store.clone();
        let missing = || HostError::state("Message not found.");
        let work = store.remote_room_work(id).await.map_err(stored)?;
        let work = work.ok_or_else(missing)?;
        let (account, target, _) = self.remote_target(&work.runtime_id).await?;
        if key(&account, &target) != work.target {
            return Err(HostError::state(WRITTEN_FOR_OTHER_KEY));
        }
        let body = store.retry_remote_room_work(id).await;
        let Some(body) = body.map_err(stored)? else {
            return Err(HostError::state("The message is no longer in that state."));
        };
        let outgoing = store.remote_outgoing_files(id).await.map_err(stored)?;
        if !outgoing.is_empty() {
            store
                .reset_remote_outgoing_files_for_retry(id, Utc::now())
                .await
                .map_err(stored)?;
            self.send_remote_work_with_files(account, target, id.to_owned(), body);
        } else {
            self.send_remote_work(account, target, id.to_owned(), body);
        }
        self.notice_room(None);
        let message = store.room_message(id).await.map_err(stored)?;
        message.ok_or_else(missing)
    }

    fn send_remote_work_with_files(
        &self,
        account: String,
        target: PeerTarget,
        id: String,
        body: String,
    ) {
        let service = self.account_push.service.clone();
        let store = self.runtime_store.clone();
        let runtime_dir = self.runtime_dir.clone();
        let inbox = self.inbox.downgrade();
        tokio::spawn(async move {
            super::remote_files::stream_remote_files(
                &service,
                &store,
                runtime_dir,
                &account,
                &target,
                &id,
                &body,
                false,
                &inbox,
            )
            .await;
            tell_lead_of_failure(&store, &id).await;
            if let Some(inbox) = inbox.upgrade() {
                let _ = inbox.send(ServerCommand::RemoteWorkChanged);
            }
        });
    }

    pub(super) fn send_remote_work(
        &self,
        account: String,
        target: PeerTarget,
        id: String,
        body: String,
    ) {
        let service = self.account_push.service.clone();
        let store = self.runtime_store.clone();
        let inbox = self.inbox.downgrade();
        tokio::spawn(async move {
            let body: Value = serde_json::from_str(&body).unwrap_or_default();
            let kind = "peerHosts.dispatch";
            let sent = to_target(&service, &store, &account, &target, kind, body).await;
            let problem = sent.as_ref().err().map(words);
            // Does nothing when the other computer already told of the work.
            let settled = store
                .settle_remote_room_work(&id, None, problem.as_deref())
                .await;
            if let Err(error) = settled {
                tracing::error!("a message to another computer was not settled: {error}");
            }
            remote_work_followed(&store, &id, 0, None, &sent).await;
            // Its lead does not look by itself. Ignored for work of the user.
            if let Some(problem) = problem {
                let key = format!("dispatch:{}", Utc::now().timestamp());
                let news = format!("It could not be sent: {problem} Nothing is queued.");
                if let Err(error) = store
                    .tell_remote_problem(&id, &key, &news, Utc::now())
                    .await
                {
                    tracing::warn!("a lead was not told about a task: {error}");
                }
            }
            if let Some(inbox) = inbox.upgrade() {
                let _ = inbox.send(ServerCommand::RemoteWorkChanged);
            }
        });
    }

    /// Asks the other computer now instead of at the next regular look. Only
    /// its answer decides whether a message may be sent again.
    pub(super) async fn check_remote_work(&mut self, request: CheckRemote) -> HostResult<Value> {
        let id = request.assignment_id;
        let store = self.runtime_store.clone();
        let work = store.remote_room_work(&id).await.map_err(stored)?;
        let work = work.ok_or_else(|| HostError::state("Assignment not found"))?;
        if !follows(&work) {
            return Err(HostError::state("The message is no longer in that state."));
        }
        let (account, target, _) = self.remote_target(&work.runtime_id).await?;
        if key(&account, &target) != work.target {
            return Err(HostError::state(OTHER_KEY));
        }
        let Some(check) = self.rooms.remote_checks.begin(&id) else {
            return Ok(json!({}));
        };
        let service = self.account_push.service.clone();
        let inbox = self.inbox.downgrade();
        tokio::spawn(async move {
            // While files are sent there, the sending tells how it stands.
            if let Some(turn) = ask_turn(&work.target).await {
                let (seen, attempt) = (work.version, work.attempt);
                let told = follow(&service, &store, &account, &target, &id, seen, attempt).await;
                remote_work_followed(&store, &id, seen, Some(attempt), &told).await;
                drop(turn);
            }
            drop(check);
            if let Some(inbox) = inbox.upgrade() {
                let _ = inbox.send(ServerCommand::RemoteWorkChanged);
            }
        });
        self.notice_room(None);
        Ok(json!({}))
    }

    /// The other computer stops only what stands as this one last saw it.
    pub(super) async fn stop_remote_work(
        &mut self,
        id: &str,
        by: PeerActor,
        confirmed: bool,
    ) -> HostResult<()> {
        let store = self.runtime_store.clone();
        let work = store.remote_room_work(id).await.map_err(stored)?;
        let work = work.ok_or_else(|| HostError::state("Assignment not found"))?;
        let outgoing = store.remote_outgoing_files(id).await.map_err(stored)?;
        let cancelling_files = work.version == 0 && !outgoing.is_empty();
        if work.version == 0 && !cancelling_files {
            return Err(HostError::state(
                "The other computer did not confirm this work yet. Try again in a moment.",
            ));
        }
        if !cancelling_files && !active(&work.state) {
            return Err(HostError::state("This worker is not active any more."));
        }
        if work.out_of_reach {
            return Err(HostError::state(SOURCE_CHANGED));
        }
        // An older computer says nothing of who is in charge.
        if work.owner.is_some() {
            check_in_charge(&work, by, confirmed)?;
        }
        let (account, target, _) = self.remote_target(&work.runtime_id).await?;
        if key(&account, &target) != work.target {
            return Err(HostError::state(OTHER_KEY));
        }
        if !store.begin_remote_room_stop(id).await.map_err(stored)? {
            return Ok(());
        }
        if cancelling_files {
            for file in &outgoing {
                if file.state != "sent" {
                    let _ = store
                        .update_remote_outgoing_file(
                            id,
                            &file.file_id,
                            file.sent_bytes,
                            "cancelled",
                            None,
                            Utc::now(),
                        )
                        .await;
                }
            }
        }
        let service = self.account_push.service.clone();
        let inbox = self.inbox.downgrade();
        let id = id.to_owned();
        tokio::spawn(async move {
            let mut problem = Some("It still works there. Try again.".to_owned());
            for _ in 0..STOP_TRIES {
                let Ok(Some(work)) = store.remote_room_work(&id).await else {
                    break;
                };
                if !active(&work.state) {
                    problem = None;
                    break;
                }
                let mut body = json!({"commandId":id,"version":work.version});
                if work.owner.is_some() {
                    // It may have changed hands since the user looked.
                    if let Err(error) = check_in_charge(&work, by, confirmed) {
                        problem = Some(words(&error));
                        break;
                    }
                    body["by"] = json!(by);
                }
                let kind = "peerHosts.stop";
                let asked = to_target(&service, &store, &account, &target, kind, body).await;
                let attempt = Some(work.attempt);
                remote_work_followed(&store, &id, work.version, attempt, &asked).await;
                if let Err(error) = asked {
                    problem = Some(words(&error));
                    break;
                }
            }
            if let Ok(Some(work)) = store.remote_room_work(&id).await {
                problem = problem.filter(|_| active(&work.state));
            }
            if let Err(error) = store.end_remote_room_stop(&id, problem.as_deref()).await {
                tracing::warn!("a stop on another computer was not settled: {error}");
            }
            if let Some(inbox) = inbox.upgrade() {
                let _ = inbox.send(ServerCommand::RemoteWorkChanged);
            }
        });
        self.notice_room(None);
        Ok(())
    }
}
