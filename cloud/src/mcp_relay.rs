//! Database-independent gateway side of the Remote MCP relay. Only trusted
//! gateway code may register an authenticated runtime or forward an already
//! authorized call. Live OAuth consent and revocation checks precede these
//! operations.

#[path = "mcp_relay_frames.rs"]
mod frames;
#[path = "mcp_relay_revocation.rs"]
mod revocation;
use frames::{decode_result, encode_frame};

use crate::{
    auth::{McpToolAccess, TokenService},
    mcp_public::errors::ToolError,
};
use chrono::Utc;
use serde::de::IgnoredAny;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    sync::{mpsc, oneshot, watch},
    time::Instant,
};
use uuid::Uuid;

const CLIENT: &[u8] = b"~mcp";
const MAX_RUNTIME_LINKS: usize = 256;
const MAX_PENDING_PER_LINK: usize = 4;
/// Kept free for revocations while calls are in flight.
const REVOCATION_SLOTS: usize = 4;
/// Every pending call, its cancellation and the revocations.
const MAX_OUTBOUND: usize = 2 * MAX_PENDING_PER_LINK + REVOCATION_SLOTS;
const MAX_SEEN: usize = 8192;
const MAX_CALL_FRAME: usize = 256 * 1024;
const MAX_RESULT_FRAME: usize = 1024 * 1024;
const MAX_ARGUMENT_BYTES: usize = 192 * 1024;
pub(crate) const MAX_TIMEOUT_MS: u64 = 30_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum McpAccess {
    #[default]
    Off,
    Read,
    Full,
}
impl McpAccess {
    fn allows(self, access: McpToolAccess) -> bool {
        matches!(
            (self, access),
            (Self::Read, McpToolAccess::Read) | (Self::Full, _)
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub(crate) enum RelayError {
    #[error("The signed relay credential is invalid or expired.")]
    InvalidCredential,
    #[error("The signed MCP call grant is invalid or expired.")]
    InvalidGrant,
    #[error("The call parameters are invalid.")]
    InvalidArguments,
    #[error("The runtime is disconnected.")]
    Offline,
    #[error("Remote MCP access is disabled or insufficient.")]
    AccessDenied,
    #[error("The relay is at capacity.")]
    Busy,
    #[error("The credential or call was already used.")]
    Replay,
    #[error("The call timed out.")]
    Timeout,
    #[error("The runtime returned an invalid result.")]
    InvalidResult,
    #[error("The runtime could not complete the call.")]
    RuntimeError,
    #[error("The call is too large.")]
    TooLarge,
    #[error("The runtime needs a newer version.")]
    HostOutdated,
    /// The computer refused with one of the published tool error codes.
    #[error("The runtime refused the call.")]
    Refused(ToolError),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct RuntimeKey {
    account: Uuid,
    runtime: String,
}

/// The gateway policy receives only signature-verified identity fields.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RuntimeIdentity {
    pub(crate) account: Uuid,
    pub(crate) runtime: String,
    pub(crate) key_version: i32,
    pub(crate) public_key: String,
    pub(crate) expires: i64,
}

type CallResult = Result<Value, RelayError>;

#[derive(Clone, Copy)]
enum LinkStatus {
    Live(i64),
    Closed,
}

struct Connection {
    id: Uuid,
    expires: i64,
    key_version: i32,
    public_key: String,
    access: McpAccess,
    tx: mpsc::Sender<Vec<u8>>,
    status: watch::Sender<LinkStatus>,
    pending: HashMap<Uuid, oneshot::Sender<CallResult>>,
    /// The Host announced version 2 frames. Others get no calls.
    speaks_v2: bool,
    revocations: revocation::Sent,
}
impl Drop for Connection {
    fn drop(&mut self) {
        self.status.send_replace(LinkStatus::Closed);
        // Dropping all senders settles all waiting callers as Offline.
    }
}

#[derive(Default)]
struct State {
    links: HashMap<RuntimeKey, Connection>,
    seen_credentials: HashMap<String, i64>,
    seen_calls: HashMap<Uuid, i64>,
}
impl State {
    fn prune(&mut self, now: i64) {
        self.links
            .retain(|_, link| link.expires > now && !link.tx.is_closed());
        self.seen_credentials.retain(|_, exp| *exp > now);
        self.seen_calls.retain(|_, exp| *exp > now);
    }
}

struct Inner {
    tokens: TokenService,
    state: Mutex<State>,
}

#[derive(Clone)]
pub(crate) struct McpRelay(Arc<Inner>);

impl McpRelay {
    pub(crate) fn new(tokens: TokenService) -> Self {
        Self(Arc::new(Inner {
            tokens,
            state: Mutex::new(State::default()),
        }))
    }

    pub(crate) fn authenticate_peer(
        &self,
        token: &str,
        path_runtime: &str,
    ) -> Result<crate::mobile_relay::PeerIdentity, RelayError> {
        use crate::{
            auth::PEER_ROLE,
            mobile_relay::{PeerIdentity, Role},
        };
        let verified = self
            .0
            .tokens
            .verify_relay_peer(token)
            .map_err(|_| RelayError::InvalidCredential)?;
        let c = verified.claims();
        if c.runtime_id != path_runtime {
            return Err(RelayError::InvalidCredential);
        }
        Ok(PeerIdentity {
            account: c.account_id,
            runtime: c.runtime_id.clone(),
            client: c.client_id.clone(),
            role: match c.role.as_str() {
                "runtime" => Role::Runtime,
                "mobile" => Role::Mobile,
                PEER_ROLE => Role::Host,
                _ => return Err(RelayError::InvalidCredential),
            },
            key_version: c.key_version,
            client_key: c.client_public_key.clone(),
            runtime_key: c.runtime_public_key.clone(),
            jti: c.jti.clone(),
            expires: c.exp,
            proven: c.proven,
        })
    }

    pub(crate) fn authenticate(
        &self,
        token: &str,
        path_runtime: &str,
    ) -> Result<RuntimeIdentity, RelayError> {
        let verified = self
            .0
            .tokens
            .verify_runtime_relay(token)
            .map_err(|_| RelayError::InvalidCredential)?;
        let claims = verified.claims();
        if claims.runtime_id != path_runtime {
            return Err(RelayError::InvalidCredential);
        }
        Ok(RuntimeIdentity {
            account: claims.account_id,
            runtime: claims.runtime_id.clone(),
            key_version: claims.key_version,
            public_key: claims.client_public_key.clone(),
            expires: claims.exp,
        })
    }

    pub(crate) fn online_runtimes(&self, account: Uuid) -> Vec<String> {
        let Ok(mut state) = self.0.state.lock() else {
            return Vec::new();
        };
        state.prune(chrono::Utc::now().timestamp());
        state
            .links
            .keys()
            .filter(|key| key.account == account)
            .map(|key| key.runtime.clone())
            .collect()
    }

    #[cfg(test)]
    pub(crate) fn test_connection_id(&self, account: Uuid, runtime: &str) -> Option<Uuid> {
        self.0
            .state
            .lock()
            .ok()?
            .links
            .get(&RuntimeKey {
                account,
                runtime: runtime.to_owned(),
            })
            .map(|link| link.id)
    }

    /// Accept only a verified runtime-role lease. The access argument comes
    /// from trusted local policy/consent, never a query parameter or frame.
    pub(crate) fn register(
        &self,
        token: &str,
        access: McpAccess,
    ) -> Result<RuntimeLink, RelayError> {
        let verified = self
            .0
            .tokens
            .verify_runtime_relay(token)
            .map_err(|_| RelayError::InvalidCredential)?;
        let claims = verified.claims();
        let now = Utc::now().timestamp();
        let key = RuntimeKey {
            account: claims.account_id,
            runtime: claims.runtime_id.clone(),
        };
        let id = Uuid::new_v4();
        let (tx, rx) = mpsc::channel(MAX_OUTBOUND);
        let (status, lifecycle) = watch::channel(LinkStatus::Live(claims.exp));
        let mut state = self.0.state.lock().map_err(|_| RelayError::Busy)?;
        state.prune(now);
        if claims.exp <= now {
            return Err(RelayError::InvalidCredential);
        }
        if state.seen_credentials.contains_key(&claims.jti) {
            return Err(RelayError::Replay);
        }
        if state.seen_credentials.len() >= MAX_SEEN
            || (!state.links.contains_key(&key) && state.links.len() >= MAX_RUNTIME_LINKS)
        {
            return Err(RelayError::Busy);
        }
        state
            .seen_credentials
            .insert(claims.jti.clone(), claims.exp);
        // Atomic replacement. The old connection's Drop notifies its
        // writer and settles only its pending callers.
        state.links.insert(
            key.clone(),
            Connection {
                id,
                expires: claims.exp,
                key_version: claims.key_version,
                public_key: claims.client_public_key.clone(),
                access,
                tx,
                status,
                pending: HashMap::new(),
                speaks_v2: false,
                revocations: Default::default(),
            },
        );
        Ok(RuntimeLink {
            relay: self.clone(),
            key,
            id,
            rx,
            lifecycle,
        })
    }

    /// Trusted revocation hook. No automatic retries or migration of old
    /// calls onto the new connection.
    pub(crate) fn disconnect(&self, account: Uuid, runtime: &str) {
        if let Ok(mut state) = self.0.state.lock() {
            state.links.remove(&RuntimeKey {
                account,
                runtime: runtime.to_owned(),
            });
        }
    }

    /// Input is the *already authorized and audited* signed call token. Its
    /// signature supplies all routing identities and binds the argument
    /// bytes; the computer validates them against the tool schema. The relay
    /// remains a trusted party.
    pub(crate) async fn dispatch(
        &self,
        token: &str,
        arguments_json: &str,
        timeout_ms: u64,
    ) -> CallResult {
        self.begin(token, arguments_json, timeout_ms)?.wait().await
    }

    fn begin(
        &self,
        token: &str,
        arguments_json: &str,
        timeout_ms: u64,
    ) -> Result<PendingCall, RelayError> {
        if arguments_json.len() > MAX_ARGUMENT_BYTES {
            return Err(RelayError::TooLarge);
        }
        if timeout_ms == 0
            || timeout_ms > MAX_TIMEOUT_MS
            || !arguments_json.starts_with('{')
            || serde_json::from_str::<IgnoredAny>(arguments_json).is_err()
        {
            return Err(RelayError::InvalidArguments);
        }
        let claim = self
            .0
            .tokens
            .verify_mcp_call(token)
            .map_err(|_| RelayError::InvalidGrant)?;
        if claim.args_sha256() != hex::encode(Sha256::digest(arguments_json.as_bytes())) {
            return Err(RelayError::InvalidGrant);
        }
        let key = RuntimeKey {
            account: claim.account(),
            runtime: claim.runtime().to_owned(),
        };
        let call = claim.id();
        let now = Utc::now().timestamp();
        let mut state = self.0.state.lock().map_err(|_| RelayError::Busy)?;
        state.prune(now);
        if claim.expires_at() <= now {
            return Err(RelayError::InvalidGrant);
        }
        if state.seen_calls.contains_key(&call) {
            return Err(RelayError::Replay);
        }
        if state.seen_calls.len() >= MAX_SEEN {
            return Err(RelayError::Busy);
        }
        let link = state.links.get_mut(&key).ok_or(RelayError::Offline)?;
        if !link.speaks_v2 {
            return Err(RelayError::HostOutdated);
        }
        if !link.access.allows(claim.access()) {
            return Err(RelayError::AccessDenied);
        }
        // Beside this frame there has to be room to cancel every pending call,
        // this one included, so that a cancellation can always be sent.
        let reserved = link.pending.len() + 1 + REVOCATION_SLOTS;
        if link.pending.len() >= MAX_PENDING_PER_LINK || link.tx.capacity() <= reserved {
            return Err(RelayError::Busy);
        }
        let timeout_ms = timeout_ms
            .min((claim.expires_at() - now) as u64 * 1000)
            .min((link.expires - now) as u64 * 1000);
        let frame = encode_frame(
            &json!({
                "type":"mcp.call", "v":2, "id":call, "grant":token, "tool":claim.tool(),
                "argumentsJson":arguments_json, "timeoutMs":timeout_ms
            }),
            MAX_CALL_FRAME,
        )
        // Escaping the arguments again can pass the limit of the frame.
        .map_err(|_| RelayError::TooLarge)?;
        let (tx, rx) = oneshot::channel();
        let connection = link.id;
        link.pending.insert(call, tx);
        if let Err(error) = link.tx.try_send(frame) {
            link.pending.remove(&call);
            return Err(match error {
                mpsc::error::TrySendError::Closed(_) => RelayError::Offline,
                mpsc::error::TrySendError::Full(_) => RelayError::Busy,
            });
        }
        state.seen_calls.insert(call, claim.expires_at());
        Ok(PendingCall {
            relay: self.clone(),
            key,
            connection,
            call,
            rx,
            deadline: Instant::now() + Duration::from_millis(timeout_ms),
        })
    }

    fn remove_connection(&self, key: &RuntimeKey, connection: Uuid) {
        if let Ok(mut state) = self.0.state.lock() {
            if state
                .links
                .get(key)
                .is_some_and(|link| link.id == connection)
            {
                state.links.remove(key);
            }
        }
    }

    fn cancel_pending(&self, key: &RuntimeKey, connection: Uuid, call: Uuid) {
        let Ok(mut state) = self.0.state.lock() else {
            return;
        };
        let Some(link) = state
            .links
            .get_mut(key)
            .filter(|link| link.id == connection)
        else {
            return;
        };
        if link.pending.remove(&call).is_none() {
            return;
        }
        let frame = encode_frame(&json!({"type":"mcp.cancel","id":call}), MAX_CALL_FRAME);
        // `begin` kept room for this. Should it fail anyway, only this call is
        // given up: the socket also carries the user's phones and browsers, and
        // the computer ends the call at its own deadline.
        if let Ok(frame) = frame {
            let _ = link.tx.try_send(frame);
        }
    }
}

struct PendingCall {
    relay: McpRelay,
    key: RuntimeKey,
    connection: Uuid,
    call: Uuid,
    rx: oneshot::Receiver<CallResult>,
    deadline: Instant,
}
impl PendingCall {
    async fn wait(mut self) -> CallResult {
        match tokio::time::timeout_at(self.deadline, &mut self.rx).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => Err(RelayError::Offline),
            Err(_) => Err(RelayError::Timeout),
        }
    }
}
impl Drop for PendingCall {
    fn drop(&mut self) {
        self.relay
            .cancel_pending(&self.key, self.connection, self.call);
    }
}

/// The transport owns exactly one link per authenticated WebSocket. Its
/// generation is never supplied by an incoming frame.
pub(crate) struct RuntimeLink {
    relay: McpRelay,
    key: RuntimeKey,
    id: Uuid,
    rx: mpsc::Receiver<Vec<u8>>,
    lifecycle: watch::Receiver<LinkStatus>,
}

pub(crate) struct LinkGuard(watch::Receiver<LinkStatus>);
impl LinkGuard {
    pub(crate) async fn closed(&mut self) {
        loop {
            let status = *self.0.borrow_and_update();
            let LinkStatus::Live(expires) = status else {
                return;
            };
            let remaining = expires.saturating_sub(Utc::now().timestamp());
            if remaining <= 0 {
                return;
            }
            tokio::select! {
                changed = self.0.changed() => { if changed.is_err() { return; } }
                _ = tokio::time::sleep(Duration::from_secs(remaining as u64)) => {},
            }
        }
    }
}

impl RuntimeLink {
    pub(crate) fn guard(&self) -> LinkGuard {
        LinkGuard(self.lifecycle.clone())
    }
    pub(crate) async fn next_frame(&mut self) -> Option<Vec<u8>> {
        loop {
            let status = *self.lifecycle.borrow_and_update();
            let LinkStatus::Live(expires) = status else {
                return None;
            };
            let remaining = expires.saturating_sub(Utc::now().timestamp());
            if remaining <= 0 {
                self.relay.remove_connection(&self.key, self.id);
                return None;
            }
            tokio::select! {
                biased;
                changed = self.lifecycle.changed() => {
                    if changed.is_err() { return None; }
                }
                _ = tokio::time::sleep(Duration::from_secs(remaining as u64)) => {},
                frame = self.rx.recv() => return frame,
            }
        }
    }

    pub(crate) fn renew(&mut self, token: &str) -> Result<(), RelayError> {
        let verified = self
            .relay
            .0
            .tokens
            .verify_runtime_relay(token)
            .map_err(|_| RelayError::InvalidCredential)?;
        let claims = verified.claims();
        let now = Utc::now().timestamp();
        let mut state = self.relay.0.state.lock().map_err(|_| RelayError::Busy)?;
        state.prune(now);
        if state.seen_credentials.contains_key(&claims.jti) {
            return Err(RelayError::Replay);
        }
        if state.seen_credentials.len() >= MAX_SEEN {
            return Err(RelayError::Busy);
        }
        let link = state
            .links
            .get_mut(&self.key)
            .filter(|link| link.id == self.id)
            .ok_or(RelayError::Offline)?;
        if claims.account_id != self.key.account
            || claims.runtime_id != self.key.runtime
            || claims.key_version != link.key_version
            || claims.client_public_key != link.public_key
            || claims.exp <= link.expires
            || claims.exp <= now
        {
            return Err(RelayError::InvalidCredential);
        }
        link.expires = claims.exp;
        link.status.send_replace(LinkStatus::Live(claims.exp));
        state
            .seen_credentials
            .insert(claims.jti.clone(), claims.exp);
        Ok(())
    }

    pub(crate) fn accept_result(&self, frame: &[u8]) -> Result<bool, RelayError> {
        if self.accept_revoked(frame) {
            return Ok(true);
        }
        let (call, result) = decode_result(frame)?;
        let mut state = self.relay.0.state.lock().map_err(|_| RelayError::Busy)?;
        state.prune(Utc::now().timestamp());
        let link = state
            .links
            .get_mut(&self.key)
            .filter(|link| link.id == self.id)
            .ok_or(RelayError::Offline)?;
        // A stale socket, unsolicited result or duplicated result cannot
        // settle any other connection's pending call.
        let Some(sender) = link.pending.remove(&call) else {
            return Ok(false);
        };
        Ok(sender.send(result).is_ok())
    }
}
impl Drop for RuntimeLink {
    fn drop(&mut self) {
        self.relay.remove_connection(&self.key, self.id);
    }
}

#[cfg(test)]
#[path = "mcp_relay_tests.rs"]
mod tests;
