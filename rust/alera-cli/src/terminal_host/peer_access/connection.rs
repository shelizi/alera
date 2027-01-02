//! The side that asks: a short encrypted connection to another computer of
//! the account. It opens for one purpose and closes after it, so no grant has
//! to be renewed.
use super::{scope::Catalog, PEER_FILES_FEATURE, PEER_PROTOCOL_VERSION};
use crate::terminal_host::{
    alera_account::RelayLease,
    alera_account::{AleraAccountService, CloudRequestError, RelayGrant},
    relay_connection::relay_request,
    relay_crypto::{IdentityKeyPair, RelaySession},
    relay_runtime_auth::{decode_fixed, encode},
    relay_wire::{self, FragmentReassembler, RelayConfirmation, RelayHello, RelayHelloAck},
};
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::time::Duration;
use tokio::net::TcpStream;
use tokio_tungstenite::{
    connect_async_with_config,
    tungstenite::{protocol::WebSocketConfig, Error, Message},
    MaybeTlsStream, WebSocketStream,
};

const OPEN_WITHIN: Duration = Duration::from_secs(20);
const ANSWER_WITHIN: Duration = Duration::from_secs(15);
const FILE_ANSWER_WITHIN: Duration = Duration::from_secs(30);
const MAX_FRAME: usize = 1024 * 1024 + 130;

/// Every reason has a text of its own in the apps.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub(crate) enum PeerError {
    #[error("offline")]
    Offline,
    #[error("busy")]
    Busy,
    /// The switch over there is off, or no project is chosen.
    #[error("notAccepting")]
    NotAccepting,
    /// It does not know this kind of connection, or refused this computer.
    #[error("refusedOrOutdated")]
    Refused,
    /// This computer waits for its own approval in the account.
    #[error("thisDeviceNotApproved")]
    NotApprovedHere,
    #[error("keyChanged")]
    KeyChanged,
    #[error("serverOutdated")]
    ServerOutdated,
    #[error("serverUnavailable")]
    ServerUnavailable,
    #[error("invalidAnswer")]
    InvalidAnswer,
    /// The server was changed or turned off on this computer meanwhile.
    #[error("relayChanged")]
    RelayChanged,
    /// The other computer said why.
    #[error("{0}")]
    Told(String),
}

pub(crate) fn cloud_error(error: anyhow::Error) -> PeerError {
    match error.downcast_ref::<CloudRequestError>() {
        Some(cloud) if cloud.is_unknown_endpoint() => PeerError::ServerOutdated,
        Some(cloud) if cloud.is_unapproved_device() => PeerError::NotApprovedHere,
        _ => PeerError::ServerUnavailable,
    }
}

/// Answers in place of another computer. Only tests have one.
#[cfg(test)]
pub(crate) type FakeAnswers =
    std::sync::Arc<dyn Fn(&str, Value) -> Result<Value, PeerError> + Send + Sync>;

/// By the pinned key, so tests that run at once do not meet.
#[cfg(test)]
fn fakes() -> &'static std::sync::Mutex<std::collections::HashMap<String, (String, FakeAnswers)>> {
    static ALL: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<String, (String, FakeAnswers)>>,
    > = std::sync::OnceLock::new();
    ALL.get_or_init(Default::default)
}

enum Link {
    Relay(Box<WebSocketStream<MaybeTlsStream<TcpStream>>>),
    #[cfg(test)]
    Fake(FakeAnswers),
}

pub(crate) struct PeerConnection {
    socket: Link,
    route: String,
    send: RelaySession,
    receive: RelaySession,
    fragments: FragmentReassembler,
    next: u64,
    pub account_id: String,
    /// The key the other side proved to have.
    pub public_key: String,
    /// Optional capabilities reported by `peer.hello`.
    pub features: Vec<String>,
    /// What the other computer calls itself, when it says so there.
    pub told_name: Option<String>,
    /// The generation it was opened under.
    lease: Option<RelayLease>,
}

fn check(grant: &RelayGrant, own_id: &str, own_key: &str, target: &str) -> Option<String> {
    let key = grant.runtime_public_key.clone()?;
    (grant.client_kind == "peer"
        && grant.client_id == own_id
        && grant.client_public_key == own_key
        && grant.runtime_id == target
        && target != own_id
        && key != own_key)
        .then_some(key)
}

impl PeerConnection {
    #[cfg(test)]
    pub(crate) fn fake(account: &str, pinned: &str, answers: FakeAnswers) {
        let mut all = fakes().lock().unwrap_or_else(|error| error.into_inner());
        all.insert(pinned.to_owned(), (account.to_owned(), answers));
    }

    #[cfg(test)]
    fn faked(pinned: &str) -> Option<Self> {
        let all = fakes().lock().unwrap_or_else(|error| error.into_inner());
        let (account, answers) = all.get(pinned)?.clone();
        let identity = IdentityKeyPair::generate();
        let (receive, send) = relay_wire::derive_peer_sessions(
            &account,
            true,
            &identity,
            &identity,
            identity.public_bytes(),
            identity.public_bytes(),
            "there",
            "here",
            &[0; 16],
        )
        .ok()?;
        Some(Self {
            socket: Link::Fake(answers),
            route: String::new(),
            send,
            receive,
            fragments: Default::default(),
            next: 1,
            account_id: account,
            public_key: pinned.to_owned(),
            features: Vec::new(),
            told_name: None,
            lease: None,
        })
    }

    /// Whether this computer still uses the relay it was opened over.
    pub(crate) fn relay_current(&self) -> bool {
        self.lease.as_ref().is_none_or(RelayLease::is_current)
    }

    /// With a pinned key nothing is sent to a computer that has another one.
    pub(crate) async fn open(
        service: &AleraAccountService,
        target: &str,
        pinned: Option<&str>,
    ) -> Result<Self, PeerError> {
        let lease = service.relay.lease();
        if !lease.is_current() {
            return Err(PeerError::RelayChanged);
        }
        #[cfg(test)]
        if let Some(mut fake) = pinned.and_then(Self::faked) {
            fake.lease = Some(lease);
            return Ok(fake);
        }
        let mut peer = tokio::select! {
            () = lease.ended() => return Err(PeerError::RelayChanged),
            opened = tokio::time::timeout(OPEN_WITHIN, Self::connect(service, target, pinned)) => {
                opened.map_err(|_| PeerError::Offline)??
            }
        };
        peer.lease = Some(lease);
        Ok(peer)
    }

    async fn connect(
        service: &AleraAccountService,
        target: &str,
        pinned: Option<&str>,
    ) -> Result<Self, PeerError> {
        let identity = service.relay_identity().await.map_err(cloud_error)?;
        let grant = service.peer_grant(target).await.map_err(|error| {
            match error.downcast_ref::<CloudRequestError>() {
                // Turned off or removed in the account.
                Some(cloud) if cloud.is_permanent_failure() && !cloud.is_unknown_endpoint() => {
                    PeerError::Refused
                }
                _ => cloud_error(error),
            }
        })?;
        let own_id = service.runtime_id();
        let own_key = encode(identity.public_bytes());
        let key = check(&grant, own_id, &own_key, target).ok_or(PeerError::ServerOutdated)?;
        if pinned.is_some_and(|pinned| pinned != key) {
            return Err(PeerError::KeyChanged);
        }
        let request =
            relay_request(&grant.relay_url, &grant.grant).map_err(|_| PeerError::InvalidAnswer)?;
        let limits = WebSocketConfig::default()
            .max_message_size(Some(MAX_FRAME))
            .max_frame_size(Some(MAX_FRAME));
        let (socket, _) = connect_async_with_config(request, Some(limits), false)
            .await
            .map_err(|error| match error {
                Error::Http(answer) => match answer.status().as_u16() {
                    503 => PeerError::Offline,
                    401 | 403 => PeerError::Refused,
                    _ => PeerError::Busy,
                },
                _ => PeerError::ServerUnavailable,
            })?;
        Self::shake_hands(socket, &identity, &grant, key).await
    }

    async fn shake_hands(
        mut socket: WebSocketStream<MaybeTlsStream<TcpStream>>,
        identity: &IdentityKeyPair,
        grant: &RelayGrant,
        key: String,
    ) -> Result<Self, PeerError> {
        let invalid = |_| PeerError::InvalidAnswer;
        let ephemeral = IdentityKeyPair::generate();
        let nonce: [u8; 16] = super::pairing::random()[..16].try_into().expect("16 bytes");
        let route = relay_wire::host_route(&grant.client_id);
        let hello = RelayHello {
            version: relay_wire::RELAY_HELLO_VERSION,
            account_id: grant.account_id.clone(),
            runtime_id: grant.runtime_id.clone(),
            client_id: grant.client_id.clone(),
            key_version: grant.client_key_version,
            identity_public_key: encode(identity.public_bytes()),
            ephemeral_public_key: encode(ephemeral.public_bytes()),
            nonce: encode(nonce),
            grant: grant.grant.clone(),
        };
        let hello = relay_wire::encode_json(&hello).map_err(|_| PeerError::InvalidAnswer)?;
        send(&mut socket, &route, &hello).await?;
        let ack = receive(&mut socket, &route).await?;
        let ack: RelayHelloAck = relay_wire::decode_json(&ack).map_err(invalid)?;
        if ack.version != relay_wire::RELAY_HELLO_VERSION
            || ack.runtime_id != grant.runtime_id
            || ack.client_id != grant.client_id
            || ack.identity_public_key != key
            || ack.nonce != encode(nonce)
        {
            return Err(PeerError::InvalidAnswer);
        }
        let (receive_session, send_session) = relay_wire::derive_peer_sessions(
            &grant.account_id,
            true,
            identity,
            &ephemeral,
            decode_fixed(&key).map_err(invalid)?,
            decode_fixed(&ack.ephemeral_public_key).map_err(invalid)?,
            &grant.runtime_id,
            &grant.client_id,
            &nonce,
        )
        .map_err(|_| PeerError::InvalidAnswer)?;
        receive_session
            .verify_peer_confirmation(&decode_fixed(&ack.confirmation).map_err(invalid)?)
            .map_err(|_| PeerError::InvalidAnswer)?;
        let confirmation = RelayConfirmation {
            version: relay_wire::RELAY_HELLO_VERSION,
            confirmation: encode(send_session.confirmation()),
        };
        let confirmation = relay_wire::encode_json(&confirmation).map_err(invalid)?;
        send(&mut socket, &route, &confirmation).await?;
        Ok(Self {
            socket: Link::Relay(Box::new(socket)),
            route,
            send: send_session,
            receive: receive_session,
            fragments: Default::default(),
            next: 1,
            account_id: grant.account_id.clone(),
            public_key: key,
            features: Vec::new(),
            told_name: None,
            lease: None,
        })
    }

    pub(crate) async fn request(&mut self, kind: &str, payload: Value) -> Result<Value, PeerError> {
        // There an Agent may first be asked which models it has.
        let asks_agent =
            kind == "peer.models" || kind == "peer.dispatch" && payload["model"].is_string();
        let wait = if kind == "peer.file" || asks_agent {
            FILE_ANSWER_WITHIN
        } else {
            ANSWER_WITHIN
        };
        let lease = self.lease.clone();
        if !self.relay_current() {
            return Err(PeerError::RelayChanged);
        }
        let answered = tokio::time::timeout(wait, self.exchange(kind, payload));
        let Some(lease) = lease else {
            return answered.await.map_err(|_| PeerError::Offline)?;
        };
        tokio::select! {
            () = lease.ended() => Err(PeerError::RelayChanged),
            answered = answered => answered.map_err(|_| PeerError::Offline)?,
        }
    }

    async fn exchange(&mut self, kind: &str, payload: Value) -> Result<Value, PeerError> {
        #[cfg(not(test))]
        let Link::Relay(socket) = &mut self.socket;
        #[cfg(test)]
        let socket = match &mut self.socket {
            Link::Relay(socket) => socket,
            Link::Fake(answers) => return answers(kind, payload),
        };
        let id = self.next;
        self.next += 1;
        let text = json!({"id":id,"type":kind,"payload":payload}).to_string();
        let sealed = self
            .send
            .seal(text.as_bytes())
            .map_err(|_| PeerError::InvalidAnswer)?;
        let frames = relay_wire::fragment(&sealed).map_err(|_| PeerError::InvalidAnswer)?;
        for frame in frames {
            send(socket, &self.route, &frame).await?;
        }
        let sealed = loop {
            let frame = receive(socket, &self.route).await?;
            let whole = self.fragments.accept(&frame);
            if let Some(whole) = whole.map_err(|_| PeerError::InvalidAnswer)? {
                break whole;
            }
        };
        let clear = self
            .receive
            .open(&sealed)
            .map_err(|_| PeerError::InvalidAnswer)?;
        let mut answer: Value =
            serde_json::from_slice(&clear).map_err(|_| PeerError::InvalidAnswer)?;
        if answer["id"].as_u64() != Some(id) {
            return Err(PeerError::InvalidAnswer);
        }
        if answer["ok"] == true {
            return Ok(answer["payload"].take());
        }
        let code = answer["error"]["code"].as_str().unwrap_or_default();
        Err(match code {
            "not_accepting" => PeerError::NotAccepting,
            "unsupported_version" | "unknown_request" => PeerError::Refused,
            // Shown by the apps, so only a plain code passes.
            code if !code.is_empty()
                && code.len() <= 40
                && code.bytes().all(|b| b.is_ascii_lowercase() || b == b'_') =>
            {
                PeerError::Told(code.into())
            }
            _ => PeerError::InvalidAnswer,
        })
    }

    /// `allowed`, `new` or `keyChanged`, as the other computer sees this one.
    pub(crate) async fn hello(&mut self, name: &str) -> Result<String, PeerError> {
        let body = json!({"version":PEER_PROTOCOL_VERSION,"name":name});
        let answer = self.request("peer.hello", body).await?;
        self.features = answer["features"]
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .take(32)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        self.told_name = answer["name"]
            .as_str()
            .map(super::shown_name)
            .filter(|name| !name.is_empty() && name != crate::computer_name::UNNAMED);
        match answer["state"].as_str() {
            Some(state @ ("allowed" | "new" | "keyChanged")) => Ok(state.into()),
            _ => Err(PeerError::InvalidAnswer),
        }
    }

    pub(crate) fn supports_files(&self) -> bool {
        self.features
            .iter()
            .any(|feature| feature == PEER_FILES_FEATURE)
    }

    pub(crate) fn supports_lead_work(&self) -> bool {
        self.features
            .iter()
            .any(|feature| feature == super::PEER_LEAD_WORK_FEATURE)
    }

    pub(crate) async fn catalog(&mut self) -> Result<Catalog, PeerError> {
        let answer = self.request("peer.catalog", json!({})).await?;
        serde_json::from_value(answer)
            .ok()
            .and_then(Catalog::cleaned_from_other)
            .ok_or(PeerError::InvalidAnswer)
    }

    pub(crate) async fn close(self) {
        match self.socket {
            Link::Relay(mut socket) => {
                let _ = tokio::time::timeout(
                    Duration::from_secs(2),
                    WebSocketStream::close(&mut socket, None),
                )
                .await;
            }
            #[cfg(test)]
            Link::Fake(_) => {}
        }
    }
}

async fn send(
    socket: &mut WebSocketStream<MaybeTlsStream<TcpStream>>,
    route: &str,
    payload: &[u8],
) -> Result<(), PeerError> {
    let frame = relay_wire::wrap(route, payload).map_err(|_| PeerError::InvalidAnswer)?;
    // The server may have closed it with a reason, which `receive` reads.
    let _ = socket.send(Message::Binary(frame.into())).await;
    Ok(())
}

async fn receive(
    socket: &mut WebSocketStream<MaybeTlsStream<TcpStream>>,
    route: &str,
) -> Result<Vec<u8>, PeerError> {
    loop {
        match socket.next().await {
            // Control messages of the server.
            Some(Ok(Message::Binary(frame))) if frame.starts_with(&[0, 0]) => {}
            Some(Ok(Message::Binary(frame))) => match relay_wire::unwrap(&frame) {
                Ok((to, payload)) if to == route => return Ok(payload.to_vec()),
                _ => return Err(PeerError::InvalidAnswer),
            },
            Some(Ok(Message::Close(Some(frame)))) => {
                return Err(match u16::from(frame.code) {
                    4005 => PeerError::NotAccepting,
                    4004 => PeerError::Refused,
                    4001 | 1013 => PeerError::Busy,
                    _ => PeerError::Offline,
                })
            }
            Some(Ok(Message::Close(None)) | Err(_)) | None => return Err(PeerError::Offline),
            Some(Ok(_)) => {}
        }
    }
}

#[cfg(test)]
#[path = "connection_generation_tests.rs"]
mod generation_tests;
