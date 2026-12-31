//! What work on another computer changed and named, asked for when somebody
//! wants to see it. A file is only copied here when asked for, into a folder of
//! Alera's own, in parts that go on where a lost connection left them.
use super::peer_access_requests::{peer_failure, SOURCE_CHANGED};
use super::peer_files::{is_canonical_uuid, is_secret_peer_file};
use super::remote_files::ask_turn;
use super::remote_result_files::{
    is_runnable_name, local_state, read_here, received_base, Fetches, Place,
};
use super::remote_result_transfer::start_transfer;
use super::remote_room_work::OTHER_KEY;
use super::remote_work::key;
use super::room_requests::stored;
use super::ServerActor;
use crate::mobile_access::host_name;
use crate::terminal_host::alera_account::AleraAccountService;
use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::peer_access::{
    connection::{PeerConnection, PeerError},
    visible, PEER_RESULTS_FEATURE,
};
use alera_core::runtime::{PeerTarget, RemoteRoomWork, RuntimeStore};
use serde::Deserialize;
use serde_json::{json, Value};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

const MAX_RESULTS: usize = 100;
const MAX_SHOWN_PATH: usize = 512;
const MAX_DIFF_BYTES: usize = 128 * 1024;
const UPDATE_THERE: &str =
    "Alera on the other computer cannot send files back yet. Update it there.";

pub(super) type ResultTask = Pin<Box<dyn Future<Output = HostResult<Value>> + Send>>;

pub(super) fn is_result_request(request_type: &str) -> bool {
    let method = request_type
        .strip_prefix(super::request_table::MANAGEMENT_PREFIX)
        .or_else(|| request_type.strip_prefix("managementAgent."));
    matches!(
        method,
        Some("remoteResults" | "remoteResultDiff" | "fetchRemoteResult" | "readRemoteResult")
    )
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OfWork {
    assignment_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OfResult {
    assignment_id: String,
    result_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Fetch {
    assignment_id: String,
    result_id: String,
    /// False only asks how far it is.
    #[serde(default = "yes")]
    start: bool,
}

fn yes() -> bool {
    true
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Read {
    assignment_id: String,
    result_id: String,
    offset: u64,
}

fn invalid() -> HostError {
    HostError::format("Invalid room request field.")
}

fn parse<T: serde::de::DeserializeOwned>(payload: &Value) -> HostResult<T> {
    serde_json::from_value(payload.clone()).map_err(|_| invalid())
}

fn words(code: &str) -> &'static str {
    match code {
        "results_not_supported" => UPDATE_THERE,
        "file_changed" => "The file changed on the other computer. Look at the list again.",
        "file_missing" => "The file does not exist on the other computer any more.",
        "file_too_large" => "Files of more than 25 MB are not sent.",
        "empty_file" => "The file is empty.",
        "secret_file" => "The file looks like a secret, so it is not sent.",
        "invalid_path" => "The file is not inside the folder of this work.",
        "storage_full" => "Received files from that computer already use 1 GB here.",
        "storage_unavailable" => "The file could not be stored here.",
        "not_fetched" => "Get the file from the other computer first.",
        _ => "The other computer did not give the file.",
    }
}

pub(super) fn coded(code: &str) -> HostError {
    HostError::conflict(code, words(code), Value::Null)
}

/// Another computer says it, so only a plain code passes.
fn plain_code(code: &str) -> bool {
    !code.is_empty()
        && code.len() <= 40
        && code.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
}

pub(super) fn told_failure(error: &PeerError) -> HostError {
    match error {
        PeerError::Told(code)
            if matches!(
                code.as_str(),
                "file_changed"
                    | "file_missing"
                    | "file_too_large"
                    | "empty_file"
                    | "secret_file"
                    | "invalid_path"
            ) =>
        {
            coded(code)
        }
        _ => peer_failure(error),
    }
}

pub(super) async fn connect(
    service: &AleraAccountService,
    account: &str,
    target: &PeerTarget,
) -> Result<PeerConnection, HostError> {
    let (id, public) = (&target.runtime_id, &target.public_key);
    let mut peer = PeerConnection::open(service, id, Some(public))
        .await
        .map_err(|error| peer_failure(&error))?;
    let state = peer.hello(&host_name()).await;
    if peer.account_id != account || state.map_err(|error| peer_failure(&error))? != "allowed" {
        peer.close().await;
        return Err(HostError::unauthorized("Computer not approved."));
    }
    if !peer.features.iter().any(|it| it == PEER_RESULTS_FEATURE) {
        peer.close().await;
        return Err(coded("results_not_supported"));
    }
    Ok(peer)
}

/// One request while nothing else talks to that computer.
async fn ask(
    service: &AleraAccountService,
    account: &str,
    target: &PeerTarget,
    kind: &str,
    body: Value,
) -> HostResult<Value> {
    let turn = ask_turn(&key(account, target)).await;
    let _turn = turn.ok_or_else(|| peer_failure(&PeerError::Busy))?;
    let mut peer = connect(service, account, target).await?;
    let told = peer.request(kind, body).await;
    peer.close().await;
    told.map_err(|error| told_failure(&error))
}

/// Another computer sent it and it is shown, so only what is expected passes.
fn clean_entry(entry: &Value) -> Option<Value> {
    let id = entry["id"].as_str().filter(|id| is_canonical_uuid(id))?;
    let shown = |key: &str| -> String {
        let text = visible(entry[key].as_str().unwrap_or_default());
        text.chars().take(MAX_SHOWN_PATH).collect()
    };
    let name = shown("name");
    let problem = match entry["problem"].as_str() {
        _ if is_secret_peer_file(&name, None, None) => Some("secret_file"),
        Some(code) if plain_code(code) => Some(code),
        Some(_) => Some("unavailable"),
        None => None,
    };
    Some(json!({"id":id,"name":name,"path":shown("path"),
        "from":if entry["from"] == "changed" { "changed" } else { "named" },
        "size":entry["size"].as_u64().unwrap_or(0),
        "added":entry["added"].as_u64().unwrap_or(0),
        "removed":entry["removed"].as_u64().unwrap_or(0),
        "diff":entry["diff"] == true,"problem":problem,"runnable":is_runnable_name(&name)}))
}

#[derive(Clone)]
pub(super) struct Source {
    pub(super) service: Arc<AleraAccountService>,
    pub(super) store: RuntimeStore,
    pub(super) account: String,
    pub(super) target: PeerTarget,
}

async fn list(source: Source, place: Place, fetches: Fetches, phone: bool) -> HostResult<Value> {
    let body = json!({"commandId":place.command});
    let told = ask(
        &source.service,
        &source.account,
        &source.target,
        "peer.results",
        body,
    )
    .await?;
    let entries = told["files"].as_array().into_iter().flatten();
    let entries: Vec<Value> = entries.take(MAX_RESULTS).filter_map(clean_entry).collect();
    let files = tokio::task::spawn_blocking(move || {
        let local = |mut entry: Value| {
            let result = entry["id"].as_str().unwrap_or_default().to_owned();
            let at = Place {
                result,
                ..place.clone()
            };
            entry["local"] = local_state(&at, &fetches, phone);
            entry
        };
        entries.into_iter().map(local).collect::<Vec<_>>()
    });
    let files = files.await.map_err(|_| coded("storage_unavailable"))?;
    Ok(
        json!({"files":files,"more":told["more"].as_u64().unwrap_or(0),
        "shared":told["shared"] == true}),
    )
}

async fn difference(source: Source, command: String, result: String) -> HostResult<Value> {
    let body = json!({"commandId":command,"resultId":result});
    let told = ask(
        &source.service,
        &source.account,
        &source.target,
        "peer.diff",
        body,
    )
    .await?;
    let diff = told["diff"]
        .as_str()
        .filter(|diff| diff.len() <= MAX_DIFF_BYTES);
    let diff = diff.ok_or_else(|| peer_failure(&PeerError::InvalidAnswer))?;
    Ok(json!({"diff":diff,"truncated":told["truncated"] == true}))
}

impl ServerActor {
    async fn result_work(&self, assignment: &str) -> HostResult<RemoteRoomWork> {
        let found = self.runtime_store.remote_room_work(assignment).await;
        found
            .map_err(stored)?
            .ok_or_else(|| HostError::state("Assignment not found"))
    }

    /// The computer the work runs on, as long as it is the one it was sent to.
    async fn result_source(&self, work: &RemoteRoomWork) -> HostResult<Source> {
        if work.out_of_reach {
            return Err(HostError::state(SOURCE_CHANGED));
        }
        let (account, target, _) = self.remote_target(&work.runtime_id).await?;
        if key(&account, &target) != work.target {
            return Err(HostError::state(OTHER_KEY));
        }
        Ok(Source {
            service: self.account_push.service.clone(),
            store: self.runtime_store.clone(),
            account,
            target,
        })
    }

    fn result_place(&self, work: &RemoteRoomWork, result: &str) -> HostResult<Place> {
        if !result.is_empty() && !is_canonical_uuid(result) {
            return Err(invalid());
        }
        Ok(Place {
            base: received_base(&self.runtime_dir, &work.target),
            command: work.command.clone(),
            result: result.to_owned(),
        })
    }

    /// `method` is the name without its prefix, and the caller was checked.
    pub(super) async fn result_task(
        &self,
        method: &str,
        payload: &Value,
        phone: bool,
    ) -> HostResult<ResultTask> {
        let fetches = self.rooms.fetches.clone();
        match method {
            "remoteResults" => {
                let asked: OfWork = parse(payload)?;
                let work = self.result_work(&asked.assignment_id).await?;
                let source = self.result_source(&work).await?;
                let place = self.result_place(&work, "")?;
                Ok(Box::pin(list(source, place, fetches, phone)))
            }
            "remoteResultDiff" => {
                let asked: OfResult = parse(payload)?;
                let work = self.result_work(&asked.assignment_id).await?;
                let source = self.result_source(&work).await?;
                let place = self.result_place(&work, &asked.result_id)?;
                Ok(Box::pin(difference(source, place.command, place.result)))
            }
            "fetchRemoteResult" => {
                let asked: Fetch = parse(payload)?;
                let work = self.result_work(&asked.assignment_id).await?;
                let place = self.result_place(&work, &asked.result_id)?;
                if place.result.is_empty() {
                    return Err(invalid());
                }
                // A file that is here stays readable while its computer is away.
                if !asked.start || place.finished().is_some() {
                    let told = local_state(&place, &fetches, phone);
                    return Ok(Box::pin(std::future::ready(Ok(told))));
                }
                let source = self.result_source(&work).await?;
                let inbox = self.inbox.clone();
                Ok(Box::pin(async move {
                    Ok(start_transfer(source, place, fetches, inbox, phone))
                }))
            }
            "readRemoteResult" => {
                let asked: Read = parse(payload)?;
                let work = self.result_work(&asked.assignment_id).await?;
                let place = self.result_place(&work, &asked.result_id)?;
                Ok(Box::pin(async move {
                    let read = tokio::task::spawn_blocking(move || read_here(&place, asked.offset));
                    read.await.map_err(|_| coded("storage_unavailable"))?
                }))
            }
            _ => Err(invalid()),
        }
    }

    /// For the Bot that gave the work out. None for work on this computer.
    pub(super) async fn lead_results(
        &mut self,
        generation: &str,
        assignment: &str,
        result: Option<(&str, bool)>,
    ) -> HostResult<Option<ResultTask>> {
        if self
            .own_remote_work(generation, assignment)
            .await?
            .is_none()
        {
            return match result {
                Some(_) => Err(HostError::state(
                    "resultId goes with your work on another computer.",
                )),
                None => Ok(None),
            };
        }
        let (method, payload) = match result {
            None => ("remoteResults", json!({"assignmentId":assignment})),
            Some((id, false)) => (
                "remoteResultDiff",
                json!({"assignmentId":assignment,"resultId":id}),
            ),
            // Copying a file here is like an order to that computer.
            Some((id, true)) => {
                self.leading(generation, None).await?;
                (
                    "fetchRemoteResult",
                    json!({"assignmentId":assignment,"resultId":id}),
                )
            }
        };
        let task = self.result_task(method, &payload, false).await?;
        let assignment = assignment.to_owned();
        Ok(Some(Box::pin(async move {
            let told = task.await?;
            Ok(json!({"kind":"assignmentChanges","assignmentId":assignment,
                "onAnotherComputer":true,"untrusted":true,"result":told}))
        })))
    }

    /// For the apps.
    pub(super) async fn remote_result_request(
        &self,
        client_id: u64,
        request_type: &str,
        payload: &Value,
    ) -> HostResult<ResultTask> {
        let prefix = super::request_table::MANAGEMENT_PREFIX;
        let (method, phone) = match request_type.strip_prefix(prefix) {
            Some(method) => {
                self.admit_mobile_management(client_id, request_type, payload)
                    .await?;
                (method, true)
            }
            None => {
                self.require_desktop_app(client_id)?;
                let method = request_type.strip_prefix("managementAgent.");
                (method.ok_or_else(invalid)?, false)
            }
        };
        self.result_task(method, payload, phone).await
    }
}

#[cfg(test)]
#[path = "remote_results_tests.rs"]
mod tests;
