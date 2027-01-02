//! The only requests a connected computer can make. There is no path from
//! here to terminals, files, settings or any other request of the Host.
use super::{
    shown_name, PeerAccess, PeerIdentity, Standing, PEER_FILES_FEATURE, PEER_LEAD_WORK_FEATURE,
    PEER_MODEL_CHOICE_FEATURE, PEER_PROTOCOL_VERSION, PEER_RESULTS_FEATURE,
};
use alera_core::runtime::PeerAuditEntry;
use serde::{de::DeserializeOwned, Deserialize};
use serde_json::{json, Value};
use std::time::Instant;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    id: u64,
    #[serde(rename = "type")]
    kind: String,
    payload: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Hello {
    version: u32,
    /// Read before, where a new name of an approved computer is kept.
    #[serde(rename = "name")]
    _name: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PairStart {
    name: String,
    commitment: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PairReveal {
    request_id: String,
    nonce: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}

/// What a request led to.
pub(crate) struct Answer {
    pub reply: Value,
    /// The user of this computer has something new to look at.
    pub tell_apps: bool,
}

fn read<T: DeserializeOwned>(payload: Value) -> Result<T, &'static str> {
    serde_json::from_value(payload).map_err(|_| "invalid_request")
}

use crate::terminal_host::server::ServerCommand;
type Inbox = tokio::sync::mpsc::UnboundedSender<ServerCommand>;
impl PeerAccess {
    /// `own` is the ID and the public key of this computer. An error ends the
    /// connection: a peer that keeps to the protocol never causes one.
    pub(crate) async fn handle(
        &self,
        peer: &PeerIdentity,
        own: (&str, &str),
        clear: &[u8],
        inbox: Option<&Inbox>,
    ) -> anyhow::Result<Answer> {
        let request: Envelope = serde_json::from_slice(clear)?;
        let (id, kind) = (request.id, request.kind.clone());
        let standing = self.standing(peer).await;
        let name = match &standing {
            Standing::Allowed(source) => source.name.clone(),
            _ => shown_name(request.payload["name"].as_str().unwrap_or_default()),
        };
        let work_id = request
            .payload
            .get("commandId")
            .and_then(Value::as_str)
            .and_then(|id| uuid::Uuid::parse_str(id).ok())
            .map(|id| id.to_string());
        let told = shown_name(request.payload["name"].as_str().unwrap_or_default());
        let result = self.answer(peer, own, request, &standing, inbox).await;
        // Only a request that was accepted as a whole renames, and only the
        // computer whose approved key sent it.
        let mut renamed = false;
        if let ("peer.hello", Ok(_), Standing::Allowed(source)) =
            (kind.as_str(), &result, &standing)
        {
            if !told.is_empty() && told != crate::computer_name::UNNAMED && told != source.name {
                let saved = self.store.rename_peer_source(
                    &peer.account_id,
                    &peer.runtime_id,
                    &peer.public_key,
                    &told,
                );
                match saved.await {
                    Ok(done) => renamed = done,
                    Err(error) => {
                        tracing::warn!("the new name of a computer was not saved: {error}")
                    }
                }
            }
        }
        let known = matches!(
            kind.as_str(),
            "peer.hello"
                | "peer.pair.start"
                | "peer.pair.reveal"
                | "peer.catalog"
                | "peer.dispatch"
                | "peer.events"
                | "peer.stop"
                | "peer.file"
                | "peer.message"
                | "peer.answer"
                | "peer.accept"
                | "peer.control"
                | "peer.models"
                | "peer.results"
                | "peer.diff"
                | "peer.fetch"
        );
        // Reading the names again and again says nothing about what was done,
        // and intermediate chunk writes audit once the file completes or fails.
        // A refused choice comes with words, so it is an answer and not a code.
        let declined = result
            .as_ref()
            .is_ok_and(|reply| reply["modelRefused"].is_string());
        let quiet = [
            "peer.catalog",
            "peer.events",
            "peer.file",
            "peer.models",
            "peer.results",
            "peer.diff",
            "peer.fetch",
        ];
        // A file that leaves this computer is noted once, with its first part.
        let leaving =
            kind == "peer.fetch" && result.as_ref().is_ok_and(|reply| reply["offset"] == 0);
        if result.is_err() || leaving || !quiet.contains(&kind.as_str()) {
            self.audit(PeerAuditEntry {
                runtime_id: peer.runtime_id.clone(),
                name,
                work_id,
                action: if known {
                    kind.clone()
                } else {
                    "unknown".into()
                },
                outcome: if result.is_ok() && !declined {
                    "ok"
                } else {
                    "refused"
                }
                .into(),
                reason: match &result {
                    Err(code) => Some(code.to_string()),
                    Ok(_) => declined.then(|| "model_refused".into()),
                },
            })
            .await;
        }
        let tell_apps = result.is_ok() && (kind == "peer.pair.reveal" || renamed);
        let reply = match result {
            Ok(payload) => json!({"id":id,"ok":true,"payload":payload}),
            Err(code) => json!({"id":id,"ok":false,"error":{"code":code}}),
        };
        Ok(Answer { reply, tell_apps })
    }

    async fn answer(
        &self,
        peer: &PeerIdentity,
        own: (&str, &str),
        request: Envelope,
        standing: &Standing,
        inbox: Option<&Inbox>,
    ) -> Result<Value, &'static str> {
        match standing {
            Standing::Closed => return Err("not_accepting"),
            Standing::Revoked => return Err("revoked"),
            _ => {}
        }
        let now = Instant::now();
        match (request.kind.as_str(), standing) {
            ("peer.hello", _) => {
                let hello: Hello = read(request.payload)?;
                if hello.version != PEER_PROTOCOL_VERSION {
                    return Err("unsupported_version");
                }
                let state = match standing {
                    Standing::Allowed(_) => "allowed",
                    Standing::KeyChanged => "keyChanged",
                    _ => "new",
                };
                if matches!(standing, Standing::Allowed(_)) {
                    let seen = self
                        .store
                        .peer_source_seen(&peer.account_id, &peer.runtime_id);
                    if let Err(error) = seen.await {
                        tracing::warn!("the visit of another computer was not saved: {error}");
                    }
                }
                Ok(json!({
                    "version": PEER_PROTOCOL_VERSION,
                    "state": state,
                    "name": crate::computer_name::current(),
                    "features": [
                        PEER_FILES_FEATURE,
                        PEER_LEAD_WORK_FEATURE,
                        PEER_MODEL_CHOICE_FEATURE,
                        PEER_RESULTS_FEATURE,
                    ],
                }))
            }
            ("peer.pair.start", _) => {
                let start: PairStart = read(request.payload)?;
                let name = shown_name(&start.name);
                let mut pairing = self.pairing.lock().unwrap();
                let (id, nonce) = pairing.start(peer, &name, &start.commitment, now)?;
                Ok(json!({"requestId":id,"nonce":nonce}))
            }
            ("peer.pair.reveal", _) => {
                let reveal: PairReveal = read(request.payload)?;
                let mut pairing = self.pairing.lock().unwrap();
                let expires = pairing.reveal(peer, own, &reveal.request_id, &reveal.nonce, now)?;
                Ok(json!({"expiresAt":expires}))
            }
            ("peer.catalog", Standing::Allowed(source)) => {
                let Empty {} = read(request.payload)?;
                let catalog = self.catalog(source).await.map_err(|error| {
                    tracing::warn!("the list for another computer was not read: {error}");
                    "unavailable"
                })?;
                Ok(json!(catalog))
            }
            (
                "peer.dispatch" | "peer.events" | "peer.stop" | "peer.file" | "peer.message"
                | "peer.answer" | "peer.accept" | "peer.control" | "peer.models" | "peer.results"
                | "peer.diff" | "peer.fetch",
                Standing::Allowed(_),
            ) => {
                let (reply, rx) = tokio::sync::oneshot::channel();
                inbox
                    .ok_or("unavailable")?
                    .send(ServerCommand::PeerWork {
                        peer: peer.clone(),
                        kind: request.kind.clone(),
                        payload: request.payload,
                        reply,
                    })
                    .map_err(|_| "unavailable")?;
                rx.await.map_err(|_| "unavailable")?
            }
            (
                "peer.dispatch" | "peer.events" | "peer.stop" | "peer.file" | "peer.message"
                | "peer.answer" | "peer.accept" | "peer.control" | "peer.models" | "peer.results"
                | "peer.diff" | "peer.fetch",
                _,
            ) => Err("not_approved"),
            ("peer.catalog", _) => Err("not_approved"),
            _ => Err("unknown_request"),
        }
    }

    pub(crate) fn question(&self) -> Option<super::pairing::Question> {
        self.pairing.lock().unwrap().question(Instant::now())
    }

    pub(crate) fn forget_question(&self) {
        self.pairing.lock().unwrap().forget();
    }

    /// Only for the user of this computer.
    pub(crate) fn answer_question(
        &self,
        id: &str,
        code: &str,
        agreed: bool,
    ) -> Option<(PeerIdentity, String)> {
        let mut pairing = self.pairing.lock().unwrap();
        pairing.answer(id, code, agreed, Instant::now())
    }
}
