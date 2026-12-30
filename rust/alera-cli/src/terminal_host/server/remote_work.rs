use super::{
    peer_access_requests::{peer_failure, stored},
    ServerActor, ServerCommand,
};
use crate::terminal_host::{
    alera_account::AleraAccountService,
    host_error::{HostError, HostResult},
    peer_access::connection::{PeerConnection, PeerError},
};
use alera_core::runtime::{PeerTarget, RuntimeStore};
use serde_json::{json, Value};

fn key(account: &str, t: &PeerTarget) -> String {
    json!([account, t.runtime_id, t.public_key]).to_string()
}

async fn exchange(
    service: &AleraAccountService,
    store: &RuntimeStore,
    account: &str,
    t: &PeerTarget,
    kind: &str,
    body: Value,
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
        store
            .remote_pending_state(&target, &id, true)
            .await
            .map_err(stored)?;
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
    loop {
        if matches!(&response,Err(PeerError::Told(code)) if code=="not_found") {
            store
                .remote_pending_state(&target, &id, false)
                .await
                .map_err(stored)?;
        }
        if kind == "peer.dispatch"
            && matches!(&response,Err(PeerError::Told(code)) if code!="unavailable" && code!="start_refused")
        {
            store
                .remote_pending_state(&target, &id, false)
                .await
                .map_err(stored)?;
        }
        let page = response.map_err(|e| peer_failure(&e))?;
        let events = page["events"]
            .as_array()
            .ok_or_else(|| peer_failure(&PeerError::InvalidAnswer))?;
        let version = page["version"]
            .as_i64()
            .ok_or_else(|| peer_failure(&PeerError::InvalidAnswer))?;
        if events.len() > 8
            || version < after
            || (version > after && events.is_empty())
            || events.iter().any(|e| e["state"].as_str().is_none())
            || after
                .checked_add(events.len() as i64)
                .is_none_or(|n| n > version)
        {
            return Err(peer_failure(&PeerError::InvalidAnswer));
        }
        store
            .save_remote_events(&target, &id, after, events)
            .await
            .map_err(stored)?;
        after += events.len() as i64;
        if after == version {
            peer.close().await;
            return Ok(json!({"version":version}));
        }
        response = peer
            .request("peer.events", json!({"commandId":id,"after":after}))
            .await;
    }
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

    let target = key(account, &t);
    let invalid = || HostError::format("Invalid remote work request.");
    if kind == "peerHosts.work" {
        let work = store.remote_work(&target).await.map_err(stored)?;
        return Ok(
            json!({"work":work.into_iter().map(|(id,body,version,pending)|json!({"commandId":id,"pending":pending,"task":serde_json::from_str::<Value>(&body).ok(),"version":version})).collect::<Vec<_>>()}),
        );
    }
    let id = body["commandId"].as_str().ok_or_else(invalid)?;
    if kind == "peerHosts.events" {
        let after = body["after"].as_i64().unwrap_or(0);
        return Ok(json!({"events":store.remote_reports(&target,id,after).await.map_err(stored)?}));
    }
    let wire = if kind == "peerHosts.dispatch" {
        if body.get("attachments").is_some() {
            return Err(HostError::conflict(
                "attachments_not_supported",
                "Attachments cannot be sent to another computer yet.",
                Value::Null,
            ));
        }
        super::peer_work::task(body.clone()).map_err(|code| HostError::format(code))?;
        store
            .remember_remote(&target, id, &body.to_string())
            .await
            .map_err(stored)?;
        "peer.dispatch"
    } else {
        let version = body["version"].as_i64().ok_or_else(invalid)?;
        if !store
            .remote_work(&target)
            .await
            .map_err(stored)?
            .iter()
            .any(|(known, _, v, _)| known == id && *v == version && version > 0)
        {
            return Err(invalid());
        }
        "peer.stop"
    };
    exchange(service, store, account, &t, wire, body).await
}

impl ServerActor {
    pub(super) fn poll_peer_work(&self) {
        let service = self.account_push.service.clone();
        let enabled = self.account_push.private_cloud_enabled;
        let store = self.runtime_store.clone();
        let inbox = self.inbox.downgrade();
        tokio::spawn(async move {
            if enabled {
                if let Ok(Some(account)) = service.local_account().await {
                    let account = &account.account_id;
                    for t in store.peer_targets(account).await.unwrap_or_default() {
                        for (id, after) in store
                            .remote_pending(&key(account, &t))
                            .await
                            .unwrap_or_default()
                        {
                            let _ = exchange(
                                &service,
                                &store,
                                account,
                                &t,
                                "peer.events",
                                json!({"commandId":id,"after":after}),
                            )
                            .await;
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
