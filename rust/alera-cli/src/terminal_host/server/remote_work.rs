use super::{
    peer_access_requests::{peer_failure, stored},
    remote_files::ask_turn,
    remote_room_work::remote_work_followed,
    ServerActor, ServerCommand,
};
use crate::terminal_host::{
    alera_account::AleraAccountService,
    host_error::{HostError, HostResult},
    peer_access::connection::{PeerConnection, PeerError},
};
use alera_core::runtime::{PeerAuditEntry, PeerTarget, RuntimeStore};
use chrono::Utc;
use serde_json::{json, Value};

/// A report has at most 4 KiB, which JSON may escape to six times as much.
const MAX_EVENT_BYTES: usize = 32 * 1024;
const MAX_STATE_BYTES: usize = 40;
/// Everything here is stored, so one piece of work has an end.
const MAX_EVENTS: i64 = 10_000;
/// The rest waits for the next look, or one computer holds up all others.
const MAX_PAGES: usize = 64;

/// The events after `after` and the last one the other computer has. Nothing
/// it sends is stored before this check.
pub(super) fn checked_page(page: &Value, after: i64) -> Option<(&Vec<Value>, i64)> {
    let events = page["events"].as_array()?;
    let version = page["version"].as_i64()?;
    let end = after.checked_add(events.len() as i64)?;
    let fits = |event: &Value| {
        event["state"]
            .as_str()
            .is_some_and(|state| state.len() <= MAX_STATE_BYTES)
            && event.to_string().len() <= MAX_EVENT_BYTES
    };
    (events.len() <= 8
        && version <= MAX_EVENTS
        && end <= version
        && (version == after || !events.is_empty())
        && events.iter().all(fits))
    .then_some((events, version))
}

fn audit_work_id(id: &str) -> Option<String> {
    uuid::Uuid::parse_str(id).ok().map(|id| id.to_string())
}

async fn audit_originating(
    store: &RuntimeStore,
    target: &PeerTarget,
    action: &str,
    command_id: &str,
    outcome: &str,
    reason: Option<String>,
) {
    let entry = PeerAuditEntry {
        runtime_id: target.runtime_id.clone(),
        name: target.name.clone(),
        action: action.to_owned(),
        work_id: audit_work_id(command_id),
        outcome: outcome.to_owned(),
        reason,
    };
    if let Err(error) = store.record_peer_audit(&entry, Utc::now()).await {
        tracing::warn!("an outgoing peer action was not recorded: {error}");
    }
}

fn outcome_of(error: &HostError) -> (&'static str, Option<String>) {
    let code = error.error_code().map(str::to_owned);
    let outcome = match code.as_deref() {
        Some("offline" | "busy" | "server_unavailable" | "invalid_answer") => "failed",
        _ => "refused",
    };
    (outcome, code)
}

pub(super) fn key(account: &str, t: &PeerTarget) -> String {
    json!([account, t.runtime_id, t.public_key]).to_string()
}

/// Whether this refusal proves that the other computer has no such work.
pub(super) fn never_came(kind: &str, code: &str) -> bool {
    match code {
        "not_found" => true,
        // After a conflict the work exists there, so it did arrive.
        "unavailable" | "start_refused" | "command_conflict" | "source_changed" => false,
        _ => kind == "peer.dispatch",
    }
}

/// The other computer revoked this one, or is closed to it.
pub(super) fn no_longer_accepted(code: &str) -> bool {
    matches!(code, "revoked" | "not_approved")
}

/// `attempt` is the one a question is about. Sending counts a new one.
pub(super) async fn exchange(
    service: &AleraAccountService,
    store: &RuntimeStore,
    account: &str,
    t: &PeerTarget,
    kind: &str,
    body: Value,
    mut attempt: Option<i64>,
) -> HostResult<Value> {
    let target = key(account, t);
    let id = body["commandId"]
        .as_str()
        .ok_or_else(|| HostError::format("Missing command ID."))?
        .to_owned();
    let mut after = body["after"]
        .as_i64()
        .or(body["version"].as_i64())
        .unwrap_or(0);
    let mut peer = PeerConnection::open(service, &t.runtime_id, Some(&t.public_key))
        .await
        .map_err(|e| peer_failure(&e))?;
    if peer.account_id != account
        || peer
            .hello(&crate::mobile_access::host_name())
            .await
            .map_err(|e| peer_failure(&e))?
            != "allowed"
    {
        return Err(HostError::unauthorized("Computer not approved."));
    }
    if kind == "peer.dispatch" {
        let begun = store.begin_remote_send(&target, &id).await;
        attempt = Some(begun.map_err(stored)?);
    }
    // A target may have been forgotten while the handshake was in flight.
    if !store
        .peer_targets(account)
        .await
        .map_err(stored)?
        .iter()
        .any(|current| key(account, current) == target)
    {
        return Err(HostError::unauthorized("Computer no longer paired."));
    }
    let mut response = peer.request(kind, body).await;
    let mut pages = 0;
    loop {
        if let Err(PeerError::Told(code)) = &response {
            if let Some(attempt) = attempt.filter(|_| never_came(kind, code)) {
                let gone = store.remote_never_arrived(&target, &id, attempt).await;
                gone.map_err(stored)?;
            }
            if code == "source_changed" {
                let lost = store.remote_out_of_reach(&target, &id).await;
                lost.map_err(stored)?;
            }
        }
        let page = response.map_err(|e| peer_failure(&e))?;
        // It has no work then, and says in words which values it takes.
        if let Some(why) = page["modelRefused"]
            .as_str()
            .filter(|_| kind == "peer.dispatch")
        {
            if let Some(attempt) = attempt {
                let gone = store.remote_never_arrived(&target, &id, attempt).await;
                gone.map_err(stored)?;
            }
            peer.close().await;
            return Err(HostError::state(super::remote_agent_models::refusal_words(
                why,
            )));
        }
        // It waits for files and has nothing to report yet.
        if page["awaitingFiles"] == true {
            peer.close().await;
            return Ok(page);
        }
        let (events, version) =
            checked_page(&page, after).ok_or_else(|| peer_failure(&PeerError::InvalidAnswer))?;
        store
            .save_remote_events(&target, &id, after, events)
            .await
            .map_err(stored)?;
        after += events.len() as i64;
        pages += 1;
        if after == version || pages == MAX_PAGES {
            peer.close().await;
            return Ok(json!({"version":after}));
        }
        response = peer
            .request("peer.events", json!({"commandId":id,"after":after}))
            .await;
    }
}

/// Asks for what is new of work that was sent before. It starts nothing, and
/// "not_found" says that this attempt never arrived.
pub(super) async fn follow(
    service: &AleraAccountService,
    store: &RuntimeStore,
    account: &str,
    target: &PeerTarget,
    id: &str,
    after: i64,
    attempt: i64,
) -> HostResult<Value> {
    let body = json!({"commandId":id,"after":after});
    let attempt = Some(attempt);
    exchange(
        service,
        store,
        account,
        target,
        "peer.events",
        body,
        attempt,
    )
    .await
}

pub(super) async fn local(
    service: &AleraAccountService,
    store: &RuntimeStore,
    account: &str,
    kind: &str,
    mut body: Value,
) -> HostResult<Value> {
    let runtime = body
        .as_object_mut()
        .and_then(|v| v.remove("runtimeId"))
        .ok_or_else(|| HostError::format("Missing computer."))?;
    let t = store
        .peer_targets(account)
        .await
        .map_err(stored)?
        .into_iter()
        .find(|t| runtime == t.runtime_id)
        .ok_or_else(|| HostError::state("Computer not paired."))?;
    // Only this Host says who gave work out.
    if let Some(fields) = body.as_object_mut() {
        fields.remove("origin");
        fields.remove("background");
    }
    to_target(service, store, account, &t, kind, body).await
}

/// For a computer whose key the caller already compared. It is not looked up
/// again, because its ID may have another key by now.
pub(super) async fn to_target(
    service: &AleraAccountService,
    store: &RuntimeStore,
    account: &str,
    t: &PeerTarget,
    kind: &str,
    body: Value,
) -> HostResult<Value> {
    let target = key(account, t);
    let invalid = || HostError::format("Invalid remote work request.");
    if kind == "peerHosts.work" {
        let work = store.remote_work(&target).await.map_err(stored)?;
        return Ok(
            json!({"work":work.into_iter().map(|(id,body,version,pending)|json!({"commandId":id,"pending":pending,"task":serde_json::from_str::<Value>(&body).ok(),"version":version})).collect::<Vec<_>>()}),
        );
    }
    let id = body["commandId"].as_str().ok_or_else(invalid)?.to_owned();
    if kind == "peerHosts.events" {
        let after = body["after"].as_i64().unwrap_or(0);
        return Ok(
            json!({"events":store.remote_reports(&target,&id,after).await.map_err(stored)?}),
        );
    }
    let wire = if kind == "peerHosts.dispatch" {
        let has_attachments = body
            .get("attachments")
            .is_some_and(|items| items.as_array().is_some_and(|list| !list.is_empty()));
        // A list alone has nothing behind it, and the other computer would wait
        // a day for files that never come.
        if has_attachments {
            let error = HostError::conflict(
                "attachments_not_supported",
                "Files can only be sent with a message in the group chat.",
                Value::Null,
            );
            audit_originating(
                store,
                t,
                kind,
                &id,
                "refused",
                Some("attachments_not_supported".into()),
            )
            .await;
            return Err(error);
        }
        if let Err(code) = super::peer_task::task(body.clone()) {
            audit_originating(store, t, kind, &id, "refused", Some(code.into())).await;
            return Err(HostError::format(code));
        }
        if let Err(error) = store.remember_remote(&target, &id, &body.to_string()).await {
            let error = stored(error);
            audit_originating(
                store,
                t,
                kind,
                &id,
                "refused",
                Some("command_conflict".into()),
            )
            .await;
            return Err(error);
        }
        "peer.dispatch"
    } else {
        let version = match body["version"].as_i64() {
            Some(version) => version,
            None => {
                audit_originating(
                    store,
                    t,
                    kind,
                    &id,
                    "refused",
                    Some("invalid_request".into()),
                )
                .await;
                return Err(invalid());
            }
        };
        let has_outgoing_files = version == 0
            && !store
                .remote_outgoing_files(&id)
                .await
                .map_err(stored)?
                .is_empty();
        if !store
            .remote_work(&target)
            .await
            .map_err(stored)?
            .iter()
            .any(|(known, _, v, _)| {
                known == &id && (*v == version && version > 0 || has_outgoing_files && *v == 0)
            })
        {
            audit_originating(
                store,
                t,
                kind,
                &id,
                "refused",
                Some("invalid_request".into()),
            )
            .await;
            return Err(invalid());
        }
        "peer.stop"
    };
    let result = exchange(service, store, account, t, wire, body, None).await;
    match &result {
        Ok(_) => audit_originating(store, t, kind, &id, "ok", None).await,
        Err(error) => {
            let (outcome, reason) = outcome_of(error);
            audit_originating(store, t, kind, &id, outcome, reason).await;
        }
    }
    result
}

impl ServerActor {
    pub(super) fn poll_peer_work(&self) {
        let service = self.account_push.service.clone();
        let enabled = self.account_push.private_cloud_enabled;
        let store = self.runtime_store.clone();
        let runtime_dir = self.runtime_dir.clone();
        let inbox = self.inbox.downgrade();
        tokio::spawn(async move {
            if enabled {
                if let Ok(Some(account)) = service.local_account().await {
                    let account = &account.account_id;
                    for t in store.peer_targets(account).await.unwrap_or_default() {
                        let target_key = key(account, &t);
                        let pending = store.remote_pending(&target_key).await;
                        for (id, after, attempt) in pending.unwrap_or_default() {
                            let Some(turn) = ask_turn(&target_key).await else {
                                break;
                            };
                            let result =
                                follow(&service, &store, account, &t, &id, after, attempt).await;
                            drop(turn);
                            if remote_work_followed(&store, &id, after, Some(attempt), &result)
                                .await
                            {
                                if let Some(inbox) = inbox.upgrade() {
                                    let _ = inbox.send(ServerCommand::RemoteWorkChanged);
                                }
                            }
                            // Files that were cut off go on once it is known
                            // that the other computer still waits for them.
                            if !matches!(&result, Ok(page) if page["awaitingFiles"] == true) {
                                continue;
                            }
                            let files = store.remote_outgoing_files(&id).await.unwrap_or_default();
                            let unfinished = |state: &str| matches!(state, "pending" | "sending");
                            if !files.iter().any(|file| unfinished(&file.state)) {
                                continue;
                            }
                            let known = store.remote_work(&target_key).await.unwrap_or_default();
                            let body = known.into_iter().find(|(known, ..)| known == &id);
                            if let Some((_, body, ..)) = body {
                                // Work on other computers is not kept waiting.
                                let (service, store) = (service.clone(), store.clone());
                                let (runtime_dir, inbox) = (runtime_dir.clone(), inbox.clone());
                                let (account, t) = (account.clone(), t.clone());
                                tokio::spawn(async move {
                                    super::remote_files::stream_remote_files(
                                        &service,
                                        &store,
                                        runtime_dir,
                                        &account,
                                        &t,
                                        &id,
                                        &body,
                                        true,
                                        &inbox,
                                    )
                                    .await;
                                    super::remote_room_work::tell_lead_of_failure(&store, &id)
                                        .await;
                                });
                                break;
                            }
                        }
                    }
                }
            }
            tokio::time::sleep(std::time::Duration::from_secs(15)).await;
            if let Some(inbox) = inbox.upgrade() {
                let _ = inbox.send(ServerCommand::PeerPoll);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal_host::alera_account::AleraAccountService;
    use chrono::Duration;

    #[test]
    fn what_another_computer_reports_has_a_size() {
        let event = |state: &str, report: String| json!({"seq":1,"state":state,"report":report});
        let page = |event: Value, version: i64| json!({"events":[event],"version":version});
        let accepted = |page: &Value, after: i64| checked_page(page, after).is_some();
        // The longest report of an honest computer passes.
        let longest = page(event("reported", "\u{1}".repeat(4096)), 1);
        assert!(accepted(&longest, 0));
        assert!(accepted(&json!({"events":[],"version":3}), 3));
        assert!(accepted(
            &page(event("running", String::new()), MAX_EVENTS),
            0
        ));

        let running = event("running", String::new());
        for refused in [
            page(event("reported", "x".repeat(MAX_EVENT_BYTES)), 1),
            page(event(&"x".repeat(MAX_STATE_BYTES + 1), String::new()), 1),
            page(
                json!({"seq":1,"state":"running","more":"x".repeat(MAX_EVENT_BYTES)}),
                1,
            ),
            page(json!({"seq":1}), 1),
            page(running.clone(), MAX_EVENTS + 1),
            page(running.clone(), 0),
            json!({"events":[],"version":1}),
            json!({"events":vec![running.clone(); 9],"version":9}),
        ] {
            assert!(!accepted(&refused, 0), "{:.200}", refused.to_string());
        }
        // Nothing can be taken back.
        assert!(!accepted(&json!({"events":[],"version":2}), 3));
        assert!(!accepted(&page(running, i64::MAX), i64::MAX));
    }

    #[test]
    fn checked_page_accepts_exact_limits_and_rejects_one_byte_over() {
        let base = json!({"seq":1,"state":"reported","report":""});
        let pad = MAX_EVENT_BYTES - base.to_string().len();
        let exact_event = json!({"seq":1,"state":"reported","report":"x".repeat(pad)});
        assert_eq!(exact_event.to_string().len(), MAX_EVENT_BYTES);
        let over_event = json!({"seq":1,"state":"reported","report":"x".repeat(pad + 1)});
        assert_eq!(over_event.to_string().len(), MAX_EVENT_BYTES + 1);
        assert!(checked_page(&json!({"events":[exact_event],"version":1}), 0).is_some());
        assert!(checked_page(&json!({"events":[over_event],"version":1}), 0).is_none());

        let exact_state = json!({"seq":1,"state":"s".repeat(MAX_STATE_BYTES),"report":""});
        assert!(checked_page(&json!({"events":[exact_state],"version":1}), 0).is_some());

        let eight: Vec<Value> = (1..=8)
            .map(|seq| json!({"seq":seq,"state":"running","report":""}))
            .collect();
        assert!(checked_page(&json!({"events":eight,"version":8}), 0).is_some());
    }

    #[tokio::test]
    async fn a_list_of_files_without_the_files_is_not_sent() {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        store
            .confirm_peer_target("account", "remote-1", "Build Box", "key-1")
            .await
            .unwrap();
        let feature = crate::terminal_host::peer_access::PEER_FILES_FEATURE.to_owned();
        store
            .save_peer_target_features("account", "remote-1", "key-1", &[feature])
            .await
            .unwrap();
        let service = AleraAccountService::new(dir.path().to_path_buf(), store.clone())
            .await
            .unwrap();
        let body = json!({"runtimeId":"remote-1","commandId":uuid::Uuid::new_v4().to_string(),
            "projectId":"p","workspaceId":"w","profileId":"a","text":"task",
            "attachments":[{"fileId":uuid::Uuid::new_v4().to_string(),"name":"shot.png",
                "size":5,"sha256":"a".repeat(64)}]});
        let refused = local(&service, &store, "account", "peerHosts.dispatch", body).await;
        assert_eq!(
            refused.unwrap_err().error_code(),
            Some("attachments_not_supported")
        );
        let target = key("account", &store.peer_targets("account").await.unwrap()[0]);
        assert!(store.remote_work(&target).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn originating_peer_actions_write_metadata_only_audit_with_90_day_retention() {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        store
            .confirm_peer_target("account", "remote-1", "Build Box", "key-1")
            .await
            .unwrap();
        let old = PeerAuditEntry {
            runtime_id: "remote-1".into(),
            name: "Build Box".into(),
            action: "peerHosts.dispatch".into(),
            work_id: None,
            outcome: "ok".into(),
            reason: None,
        };
        store
            .record_peer_audit(&old, Utc::now() - Duration::days(91))
            .await
            .unwrap();

        let service = AleraAccountService::new(dir.path().to_path_buf(), store.clone())
            .await
            .unwrap();
        let command_id = uuid::Uuid::new_v4().to_string();
        let secret_text = "SECRET_TASK_BODY /private/path";
        let refused = local(
            &service,
            &store,
            "account",
            "peerHosts.dispatch",
            json!({
                "runtimeId": "remote-1",
                "commandId": command_id,
                "projectId": "p1",
                "workspaceId": "w1",
                "profileId": "worker",
                "text": secret_text,
                "attachments": [{
                    "fileId": uuid::Uuid::new_v4().to_string(),
                    "name": "notes.txt",
                    "size": 10,
                    "sha256": "a".repeat(64)
                }]
            }),
        )
        .await;
        assert!(refused.is_err());

        let stop_refused = local(
            &service,
            &store,
            "account",
            "peerHosts.stop",
            json!({"runtimeId": "remote-1", "commandId": command_id, "version": 1}),
        )
        .await;
        assert!(stop_refused.is_err());

        let audit = store.peer_audit(20).await.unwrap();
        // Old >90-day record was pruned when the new entries were written.
        assert_eq!(audit.len(), 2);
        assert_eq!(audit[0].entry.action, "peerHosts.stop");
        assert_eq!(audit[0].entry.outcome, "refused");
        assert_eq!(audit[0].entry.reason.as_deref(), Some("invalid_request"));
        assert_eq!(audit[0].entry.runtime_id, "remote-1");
        assert_eq!(audit[0].entry.work_id.as_deref(), Some(command_id.as_str()));

        assert_eq!(audit[1].entry.action, "peerHosts.dispatch");
        assert_eq!(audit[1].entry.outcome, "refused");
        assert_eq!(
            audit[1].entry.reason.as_deref(),
            Some("attachments_not_supported")
        );
        assert_eq!(audit[1].entry.name, "Build Box");
        assert_eq!(audit[1].entry.work_id.as_deref(), Some(command_id.as_str()));
        let serialized = serde_json::to_string(&audit).unwrap();
        assert!(!serialized.contains(secret_text));
        assert!(!serialized.contains("/private/path"));
    }

    /// Between the look at the key and the sending the user may confirm
    /// another one. The task stays with the computer it was written for.
    #[tokio::test]
    async fn a_task_never_moves_to_a_key_confirmed_meanwhile() {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        let service = AleraAccountService::new(dir.path().to_path_buf(), store.clone())
            .await
            .unwrap();
        for key in ["key-1", "key-2"] {
            store
                .confirm_peer_target("account", "remote-1", "Build Box", key)
                .await
                .unwrap();
        }
        let new = store.peer_targets("account").await.unwrap().remove(0);
        let old = PeerTarget {
            public_key: "key-1".into(),
            ..new.clone()
        };
        let id = uuid::Uuid::new_v4().to_string();
        let task = json!({"commandId":id,"projectId":"p1","workspaceId":"w1",
            "profileId":"worker","text":"hello"});
        let sent = to_target(
            &service,
            &store,
            "account",
            &old,
            "peerHosts.dispatch",
            task,
        )
        .await;
        assert!(sent.is_err());
        let kept = store.remote_work(&key("account", &old)).await.unwrap();
        assert_eq!((kept.len(), kept[0].3), (1, false));
        let other = store.remote_work(&key("account", &new)).await.unwrap();
        assert!(other.is_empty());
    }
}
