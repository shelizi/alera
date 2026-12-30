//! What the user of this computer decides about other computers, and which of
//! them this one asks for work. Only a client on this computer gets here:
//! neither a phone nor another computer nor a Bot can change a permission.
use super::account_push_state::account_error;
use super::deferred_admission::DeferredRequestClass;
use super::request_payloads::parse_payload;
use super::{ClientKind, ServerActor, ServerCommand};
use crate::mobile_access::host_name;
use crate::terminal_host::alera_account::AleraAccountService;
use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::peer_access::{
    connection::{cloud_error, PeerConnection, PeerError},
    pairing,
    scope::profile_risks,
    shown_name,
};
use crate::terminal_host::protocol::{error_response, event, ok_response};
use alera_core::runtime::{PeerAccessSettings, PeerAuditEntry, PeerTarget, RuntimeStore};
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
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Update {
    /// What the user saw before the change.
    expected: PeerAccessSettings,
    settings: PeerAccessSettings,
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

pub(super) fn stored(error: anyhow::Error) -> HostError {
    HostError::state(error.to_string())
}

fn refused(code: &str, message: &str) -> HostError {
    HostError::conflict(code, message, Value::Null)
}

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
        PeerError::Told(code) => match code.as_str() {
            "revoked" => "The other computer does not accept work from this one any more.",
            "pairing_refused" => "The other computer refused the request.",
            "pairing_busy" => "The other computer is being asked by another one.",
            "too_many_tries" => "Too many requests. Try again in ten minutes.",
            _ => "The other computer refused the request.",
        },
    };
    refused(&error.to_string(), message)
}

/// Asks the other computer to show its user the same number.
async fn ask(service: &AleraAccountService, target: &str) -> Result<OutgoingQuestion, PeerError> {
    let hosts = service.peer_hosts().await.map_err(cloud_error)?;
    let host = hosts.into_iter().find(|host| host.id == target);
    let host = host.ok_or(PeerError::Refused)?;
    let own_key = service.relay_identity().await.map_err(cloud_error)?;
    let own_key = own_key.public_bytes();
    let mut peer = PeerConnection::open(service, target, None).await?;
    let name = host_name();
    peer.hello(&name).await?;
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
        name: shown_name(&host.name),
        request_id,
        expires_at: serde_json::from_value(revealed["expiresAt"].clone())
            .map_err(|_| PeerError::InvalidAnswer)?,
    };
    peer.close().await;
    Ok(question)
}

/// Reads again what a confirmed computer offers.
async fn look(
    service: &AleraAccountService,
    store: &RuntimeStore,
    account: &str,
    target: PeerTarget,
) -> HostResult<Value> {
    let (id, key) = (target.runtime_id.as_str(), target.public_key.as_str());
    let looked = async {
        let mut peer = PeerConnection::open(service, id, Some(key)).await?;
        let state = peer.hello(&host_name()).await?;
        let catalog = match state.as_str() {
            "allowed" => Some(json!(peer.catalog().await?)),
            _ => None,
        };
        peer.close().await;
        Ok((state, catalog))
    };
    let (state, catalog, at) = match looked.await {
        Ok((_, Some(catalog))) => {
            let saved = store.save_peer_catalog(account, id, key, Some(&catalog));
            saved.await.map_err(stored)?;
            ("allowed".into(), Some(catalog), Some(Utc::now()))
        }
        // The user over there did not agree yet, or not any more.
        Ok((state, None)) => {
            let saved = store.save_peer_catalog(account, id, key, None);
            saved.await.map_err(stored)?;
            let state = if state == "new" {
                "waiting"
            } else {
                "keyChanged"
            };
            (state.to_owned(), None, None)
        }
        Err(PeerError::Told(code)) => {
            let saved = store.save_peer_catalog(account, id, key, None);
            saved.await.map_err(stored)?;
            (code, None, None)
        }
        Err(error) => (error.to_string(), target.catalog.clone(), target.catalog_at),
    };
    Ok(json!({"runtimeId":id,"state":state,"catalog":catalog,"catalogAt":at}))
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
        hosts.push(json!({
            "runtimeId": host.id,
            "name": shown_name(&host.name),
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
        let profiles = store.list_agent_profiles().await.map_err(stored)?;
        let profiles = profiles.iter().map(
            |p| json!({"id":p.id,"name":p.name,"agentType":p.agent_type,"risks":profile_risks(p)}),
        );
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
        }))
    }

    async fn check_peer_settings(&self, settings: &PeerAccessSettings) -> HostResult<()> {
        let projects = self.runtime_store.list_projects().await.map_err(stored)?;
        let profiles = self.runtime_store.list_agent_profiles().await;
        let profiles = profiles.map_err(stored)?;
        let mut chosen = settings.project_ids.iter();
        if !chosen.all(|id| projects.iter().any(|p| p.id == *id)) {
            return Err(refused("project_not_found", "A chosen project is gone."));
        }
        for (id, agreed) in &settings.profiles {
            let Some(profile) = profiles.iter().find(|p| p.id == *id) else {
                return Err(refused("profile_not_found", "A chosen profile is gone."));
            };
            if !profile_risks(profile).is_subset(agreed) {
                return Err(refused(
                    "profile_risks_not_confirmed",
                    "Confirm what this profile can do without asking.",
                ));
            }
        }
        Ok(())
    }

    async fn handle_peer_access(&mut self, request: &str, payload: &Value) -> HostResult<Value> {
        let store = self.runtime_store.clone();
        // The name of the computer it is about, for the record.
        let mut about = (String::new(), String::new());
        match request {
            "peerAccess.status" => return self.peer_access_status().await,
            "peerAccess.audit" => {
                let items = store.peer_audit(AUDIT_SHOWN).await.map_err(stored)?;
                return Ok(json!({"items":items}));
            }
            "peerAccess.update" => {
                let update: Update = parse_payload(payload)?;
                if store.peer_access_settings().await.map_err(stored)? != update.expected {
                    return Err(refused(
                        "peer_settings_changed",
                        "The settings changed in the meantime. Check them again.",
                    ));
                }
                // Turning it off always works, whatever became of a project.
                if update.settings.enabled {
                    self.check_peer_settings(&update.settings).await?;
                } else {
                    self.account_push.peer_access.forget_question();
                }
                let saved = store.set_peer_access_settings(&update.settings).await;
                saved.map_err(stored)?;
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
                let which: Which = parse_payload(payload)?;
                let account = self.peer_account().await?;
                about = self.peer_source_name(&account, &which.runtime_id).await?;
                if request == "peerAccess.revoke" {
                    store.revoke_peer_source(&account, &which.runtime_id).await
                } else {
                    store.forget_peer_source(&account, &which.runtime_id).await
                }
                .map_err(stored)?;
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
                runtime_id: about.0,
                name: about.1,
                action: request.to_owned(),
                outcome: outcome.into(),
                ..Default::default()
            })
            .await;
        self.follow_peer_access().await;
        self.peer_access_changed();
        self.peer_access_status().await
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
                });
                let Some(asked) = asked else {
                    return Err(refused(
                        "pairing_expired",
                        "This request is gone. Start again.",
                    ));
                };
                if reply.agreed {
                    let key = &asked.public_key;
                    let saved =
                        store.confirm_peer_target(&account, &asked.runtime_id, &asked.name, key);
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

    struct EnvGuard {
        key: &'static str,
        previous: Option<String>,
    }

    impl EnvGuard {
        fn set(key: &'static str, value: &str) -> Self {
            let previous = std::env::var(key).ok();
            std::env::set_var(key, value);
            Self { key, previous }
        }
    }

    impl Drop for EnvGuard {
        fn drop(&mut self) {
            match &self.previous {
                Some(value) => std::env::set_var(self.key, value),
                None => std::env::remove_var(self.key),
            }
        }
    }

    fn question(expires_at: DateTime<Utc>) -> OutgoingQuestion {
        OutgoingQuestion {
            account_id: "account".into(),
            public_key: "key".into(),
            runtime_id: "other".into(),
            name: "Other".into(),
            request_id: "request".into(),
            code: "123456".into(),
            expires_at,
        }
    }

    async fn actor() -> (
        tempfile::TempDir,
        super::super::ServerActor,
        tokio::sync::mpsc::UnboundedReceiver<crate::terminal_host::client::ClientFrame>,
    ) {
        let _isolated = EnvGuard::set("ALERA_TEST_ISOLATED_HOST", "1");
        let _cloud = EnvGuard::set("ALERA_CLOUD_URL", ORIGIN);
        let dir = tempfile::tempdir().unwrap();
        {
            let store = RuntimeStore::open(dir.path()).await.unwrap();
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
        actor
            .account_push
            .service
            .install_isolated_account("account")
            .await
            .unwrap();
        drop(_isolated);
        drop(_cloud);
        (dir, actor, output)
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
            actor.runtime_store.peer_targets("account").await.unwrap().len(),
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
}
