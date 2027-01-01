//! Opaque relay from phones, and from other Hosts of the account, to a Host. Only the signed peer identity, outer routing header,
//! and server control frames are interpreted. No E2E key or plaintext storage.
use crate::mcp_relay::RelayError;
use axum::body::Bytes;
use chrono::Utc;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::{mpsc, watch, OwnedSemaphorePermit, Semaphore};
use uuid::Uuid;

const MAX_GROUPS: usize = 256;
const MAX_MOBILES: usize = 8;
/// Other Hosts of the account have places of their own.
const MAX_HOSTS: usize = 8;
/// Room in the queue of a Host that another Host cannot use, so that it can
/// neither keep phones out nor close the connection they share.
const HOST_QUEUE_RESERVE: usize = 6;
const MAX_SEEN: usize = 8192;
const QUEUE: usize = 16;
const BYTE_BUDGET: usize = 64 * 1024 * 1024;
pub(crate) const FRAME_LIMIT: usize = 1024 * 1024;
pub(crate) const MCP_ID: &str = "~mcp";
/// Comes before the ID of a Host that connects to another one. A phone chooses
/// its own ID, so without it a phone could take the place of a Host.
pub(crate) const HOST_PREFIX: &str = "~host/";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Role {
    Runtime,
    Mobile,
    /// A Host that connects to another Host of the same account.
    Host,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PeerIdentity {
    pub(crate) account: Uuid,
    pub(crate) runtime: String,
    pub(crate) client: String,
    pub(crate) role: Role,
    pub(crate) key_version: i32,
    pub(crate) client_key: String,
    pub(crate) runtime_key: String,
    pub(crate) jti: String,
    pub(crate) expires: i64,
    /// The grant was issued against a proof of the computer's relay key.
    pub proven: bool,
}

impl PeerIdentity {
    /// The name in the outer header of each frame.
    pub(crate) fn route(&self) -> String {
        match self.role {
            Role::Host => format!("{HOST_PREFIX}{}", self.client),
            Role::Runtime | Role::Mobile => self.client.clone(),
        }
    }

    pub(crate) fn same_identity(&self, next: &Self) -> bool {
        self.account == next.account
            && self.runtime == next.runtime
            && self.client == next.client
            && self.role == next.role
            && self.key_version == next.key_version
            && self.client_key == next.client_key
            && self.runtime_key == next.runtime_key
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct GroupKey(Uuid, String);
impl From<&PeerIdentity> for GroupKey {
    fn from(p: &PeerIdentity) -> Self {
        Self(p.account, p.runtime.clone())
    }
}

#[derive(Clone, Copy)]
enum Status {
    Live(i64),
    Closed(u16),
}

pub(crate) struct Packet {
    pub(crate) bytes: Bytes,
    // Charge until the WebSocket writer has actually finished, not just dequeue.
    _permit: OwnedSemaphorePermit,
}

struct Peer {
    identity: PeerIdentity,
    generation: Uuid,
    connection_id: String,
    control: bool,
    ready: bool,
    tx: mpsc::Sender<Packet>,
    life: watch::Sender<Status>,
}
impl Peer {
    fn live(&self) -> bool {
        self.identity.expires > Utc::now().timestamp() && !self.tx.is_closed()
    }
    fn close(&self, code: u16) {
        self.life.send_replace(Status::Closed(code));
    }
}
impl Drop for Peer {
    fn drop(&mut self) {
        if matches!(*self.life.borrow(), Status::Live(_)) {
            self.close(4002);
        }
    }
}

struct Group {
    runtime: Peer,
    /// Phones and other Hosts, by their route.
    clients: HashMap<String, Peer>,
}
impl Group {
    fn full(&self, role: Role) -> bool {
        let limit = match role {
            Role::Host => MAX_HOSTS,
            Role::Runtime | Role::Mobile => MAX_MOBILES,
        };
        self.clients
            .values()
            .filter(|peer| peer.identity.role == role)
            .count()
            >= limit
    }
    fn close(&self, code: u16) {
        self.runtime.close(code);
        for peer in self.clients.values() {
            peer.close(4002);
        }
    }
}
#[derive(Default)]
struct State {
    groups: HashMap<GroupKey, Group>,
    seen: HashMap<String, i64>,
}
struct Inner {
    state: Mutex<State>,
    budget: Arc<Semaphore>,
}
#[derive(Clone)]
pub(crate) struct MobileRelay(Arc<Inner>);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct LivePeers {
    pub(crate) runtimes: usize,
    pub(crate) mobiles: usize,
    pub(crate) ready_mobiles: usize,
    pub(crate) charged_bytes: usize,
    pub(crate) byte_limit: usize,
}

pub(crate) fn presence_key(account: Uuid, kind: &str, id: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    hash.update(b"alera-private-presence-v1\0");
    hash.update(account.as_bytes());
    hash.update(kind.as_bytes());
    hash.update([0]);
    hash.update(id.as_bytes());
    hex::encode(hash.finalize())
}

impl MobileRelay {
    // Hashed identity references only; never keys, grants or payloads.
    pub(crate) fn presence_keys(&self) -> Result<Vec<String>, RelayError> {
        let state = self.0.state.lock().map_err(|_| RelayError::Busy)?;
        let live = |peer: &Peer| peer.live() && matches!(*peer.life.borrow(), Status::Live(_));
        let mut keys = Vec::new();
        for group in state.groups.values() {
            if !live(&group.runtime) {
                continue;
            }
            let peers = std::iter::once(&group.runtime)
                .chain(group.clients.values().filter(|peer| live(peer)));
            // Connecting to another Host says nothing about being reachable.
            for peer in peers.filter(|peer| peer.identity.role != Role::Host) {
                let identity = &peer.identity;
                keys.push(presence_key(
                    identity.account,
                    match identity.role {
                        Role::Runtime | Role::Host => "runtime",
                        Role::Mobile => "mobile",
                    },
                    &identity.client,
                ));
            }
        }
        keys.sort_unstable();
        keys.dedup();
        Ok(keys)
    }

    pub(crate) fn new() -> Self {
        Self(Arc::new(Inner {
            state: Mutex::new(State::default()),
            budget: Arc::new(Semaphore::new(BYTE_BUDGET)),
        }))
    }

    // Read-only observation: never prune, close or touch a peer's payload.
    pub(crate) fn live_peers(&self) -> Result<LivePeers, RelayError> {
        let state = self.0.state.lock().map_err(|_| RelayError::Busy)?;
        let mut counts = LivePeers {
            byte_limit: BYTE_BUDGET,
            charged_bytes: BYTE_BUDGET.saturating_sub(self.0.budget.available_permits()),
            ..LivePeers::default()
        };
        let live = |peer: &Peer| peer.live() && matches!(*peer.life.borrow(), Status::Live(_));
        for group in state.groups.values() {
            if !live(&group.runtime) {
                continue;
            }
            counts.runtimes += 1;
            for peer in group
                .clients
                .values()
                .filter(|peer| peer.identity.role == Role::Mobile && live(peer))
            {
                counts.mobiles += 1;
                counts.ready_mobiles += usize::from(peer.ready);
            }
        }
        Ok(counts)
    }

    fn enqueue(&self, target: &Peer, bytes: Bytes) -> Result<(), RelayError> {
        if !target.live() {
            return Err(RelayError::Offline);
        }
        let permit = self
            .0
            .budget
            .clone()
            .try_acquire_many_owned((bytes.len() + 128) as u32)
            .map_err(|_| RelayError::Busy)?;
        target
            .tx
            .try_send(Packet {
                bytes,
                _permit: permit,
            })
            .map_err(|_| RelayError::Busy)
    }

    fn disconnect_client(
        &self,
        group: &mut Group,
        id: &str,
        code: u16,
        notify: bool,
    ) -> Result<(), RelayError> {
        if let Some(peer) = group.clients.remove(id) {
            peer.close(code);
            if notify {
                self.enqueue(&group.runtime, disconnect_frame(id))?;
            }
        }
        Ok(())
    }

    pub(crate) fn preflight(&self, identity: &PeerIdentity) -> Result<(), RelayError> {
        let state = self.0.state.lock().map_err(|_| RelayError::Busy)?;
        let now = Utc::now().timestamp();
        if identity.expires <= now {
            return Err(RelayError::InvalidCredential);
        }
        if state.seen.get(&identity.jti).is_some_and(|exp| *exp > now) {
            return Err(RelayError::Replay);
        }
        if identity.role != Role::Runtime {
            let group = state
                .groups
                .get(&GroupKey::from(identity))
                .filter(|g| g.runtime.live())
                .ok_or(RelayError::Offline)?;
            if identity.runtime_key != group.runtime.identity.client_key {
                return Err(RelayError::InvalidCredential);
            }
            if !group.clients.contains_key(&identity.route()) && group.full(identity.role) {
                return Err(RelayError::Busy);
            }
        }
        Ok(())
    }

    /// All mutations (including replacement and disconnect notification) are
    /// ordered under one short synchronous lock. No lock spans socket I/O.
    pub(crate) fn register(
        &self,
        identity: PeerIdentity,
        control: bool,
    ) -> Result<PeerLink, RelayError> {
        let now = Utc::now().timestamp();
        let key = GroupKey::from(&identity);
        let mut state = self.0.state.lock().map_err(|_| RelayError::Busy)?;
        state.seen.retain(|_, exp| *exp > now);
        state.groups.retain(|_, g| {
            if g.runtime.live() {
                true
            } else {
                g.close(4002);
                false
            }
        });
        if identity.expires <= now {
            return Err(RelayError::InvalidCredential);
        }
        if state.seen.contains_key(&identity.jti) {
            return Err(RelayError::Replay);
        }
        if state.seen.len() >= MAX_SEEN {
            return Err(RelayError::Busy);
        }
        let generation = Uuid::new_v4();
        let (tx, rx) = mpsc::channel(QUEUE);
        let (life, lifecycle) = watch::channel(Status::Live(identity.expires));
        let mut peer = Peer {
            identity: identity.clone(),
            generation,
            connection_id: identity.jti.clone(),
            control,
            ready: true,
            tx,
            life,
        };
        match identity.role {
            Role::Runtime => {
                if !state.groups.contains_key(&key) && state.groups.len() >= MAX_GROUPS {
                    return Err(RelayError::Busy);
                }
                if let Some(old) = state.groups.insert(
                    key.clone(),
                    Group {
                        runtime: peer,
                        clients: HashMap::new(),
                    },
                ) {
                    old.close(4001);
                }
            }
            Role::Mobile | Role::Host => {
                let route = identity.route();
                let group = state.groups.get_mut(&key).ok_or(RelayError::Offline)?;
                if identity.runtime_key != group.runtime.identity.client_key {
                    return Err(RelayError::InvalidCredential);
                }
                if group.clients.contains_key(&route) {
                    if self.disconnect_client(group, &route, 4001, true).is_err() {
                        group.close(1013);
                        state.groups.remove(&key);
                        return Err(RelayError::Busy);
                    }
                } else if group.full(identity.role) {
                    return Err(RelayError::Busy);
                }
                peer.ready = !(control && group.runtime.control);
                group.clients.insert(route, peer);
            }
        }
        state.seen.insert(identity.jti.clone(), identity.expires);
        Ok(PeerLink {
            relay: self.clone(),
            key,
            identity,
            generation,
            rx,
            lifecycle,
        })
    }

    fn remove(&self, key: &GroupKey, identity: &PeerIdentity, generation: Uuid, code: u16) {
        let Ok(mut state) = self.0.state.lock() else {
            return;
        };
        let Some(group) = state.groups.get_mut(key) else {
            return;
        };
        #[allow(clippy::collapsible_match)]
        // Retiring a client changes the group, which a guard may not do.
        match identity.role {
            Role::Runtime if group.runtime.generation == generation => {
                group.close(code);
                state.groups.remove(key);
            }
            Role::Mobile | Role::Host
                if group
                    .clients
                    .get(&identity.route())
                    .is_some_and(|p| p.generation == generation) =>
            {
                if self
                    .disconnect_client(group, &identity.route(), code, true)
                    .is_err()
                {
                    group.close(1013);
                    state.groups.remove(key);
                }
            }
            _ => {}
        }
    }
}

pub(crate) struct PeerGuard(watch::Receiver<Status>);
impl PeerGuard {
    /// Preserve the server's retirement reason when a competing queue close
    /// or write interruption wins the socket select.
    pub(crate) fn retirement_code(&self) -> Option<u16> {
        match *self.0.borrow() {
            Status::Closed(code) => Some(code),
            Status::Live(exp) if exp <= Utc::now().timestamp() => Some(4003),
            _ => None,
        }
    }

    pub(crate) async fn closed(&mut self) -> u16 {
        loop {
            let status = *self.0.borrow_and_update();
            let Status::Live(exp) = status else {
                if let Status::Closed(code) = status {
                    return code;
                }
                return 4002;
            };
            let left = exp.saturating_sub(Utc::now().timestamp());
            if left <= 0 {
                return 4003;
            }
            tokio::select! {
                change = self.0.changed() => { if change.is_err() { return 4002; } }
                _ = tokio::time::sleep(Duration::from_secs(left as u64)) => {},
            }
        }
    }
}

pub(crate) struct PeerLink {
    relay: MobileRelay,
    key: GroupKey,
    identity: PeerIdentity,
    generation: Uuid,
    rx: mpsc::Receiver<Packet>,
    lifecycle: watch::Receiver<Status>,
}

impl PeerLink {
    pub(crate) fn guard(&self) -> PeerGuard {
        PeerGuard(self.lifecycle.clone())
    }
    pub(crate) async fn next_frame(&mut self) -> Option<Packet> {
        self.rx.recv().await
    }

    fn current<'a>(&self, group: &'a mut Group) -> Result<&'a mut Peer, RelayError> {
        let peer = match self.identity.role {
            Role::Runtime => &mut group.runtime,
            Role::Mobile | Role::Host => group
                .clients
                .get_mut(&self.identity.route())
                .ok_or(RelayError::Offline)?,
        };
        if peer.generation != self.generation || !peer.live() {
            return Err(RelayError::Offline);
        }
        Ok(peer)
    }

    pub(crate) fn renew(&mut self, next: PeerIdentity) -> Result<(), RelayError> {
        if !self.identity.same_identity(&next)
            || next.expires <= self.identity.expires
            || next.expires <= Utc::now().timestamp()
        {
            return Err(RelayError::InvalidCredential);
        }
        let mut state = self.relay.0.state.lock().map_err(|_| RelayError::Busy)?;
        state.seen.retain(|_, exp| *exp > Utc::now().timestamp());
        if state.seen.contains_key(&next.jti) {
            return Err(RelayError::Replay);
        }
        if state.seen.len() >= MAX_SEEN {
            return Err(RelayError::Busy);
        }
        let group = state.groups.get_mut(&self.key).ok_or(RelayError::Offline)?;
        let peer = self.current(group)?;
        peer.identity = next.clone();
        peer.life.send_replace(Status::Live(next.expires));
        state.seen.insert(next.jti.clone(), next.expires);
        self.identity = next;
        Ok(())
    }

    pub(crate) fn forward(&self, bytes: Bytes) -> Result<(), RelayError> {
        let (id, payload) = frame_parts(&bytes)?;
        if id == MCP_ID || payload.is_empty() {
            return Err(RelayError::InvalidArguments);
        }
        if self.identity.role != Role::Runtime && id != self.identity.route() {
            return Err(RelayError::AccessDenied);
        }
        let id = id.to_owned();
        let mut state = self.relay.0.state.lock().map_err(|_| RelayError::Busy)?;
        let group = state.groups.get_mut(&self.key).ok_or(RelayError::Offline)?;
        self.current(group)?;
        match self.identity.role {
            Role::Host if group.runtime.tx.capacity() <= HOST_QUEUE_RESERVE => {
                return Err(RelayError::Busy);
            }
            Role::Mobile | Role::Host => {
                // A mobile's first hello is routed even while awaiting ready.
                if !group.runtime.live() || self.relay.enqueue(&group.runtime, bytes).is_err() {
                    group.close(1013);
                    state.groups.remove(&self.key);
                    return Err(RelayError::Busy);
                }
            }
            Role::Runtime => {
                let Some(target) = group.clients.get(&id) else {
                    return Ok(());
                };
                if !target.ready {
                    return Ok(());
                }
                if self.relay.enqueue(target, bytes).is_err()
                    && self
                        .relay
                        .disconnect_client(group, &id, 1013, true)
                        .is_err()
                {
                    group.close(1013);
                    state.groups.remove(&self.key);
                    return Err(RelayError::Busy);
                }
            }
        }
        Ok(())
    }

    /// Only the active runtime can acknowledge or close the matching mobile
    /// handshake generation; a stale connectionId cannot affect its replacement.
    pub(crate) fn peer_control(
        &self,
        kind: &str,
        client: &str,
        connection: &str,
        code: Option<u16>,
    ) -> Result<(), RelayError> {
        if self.identity.role != Role::Runtime {
            return Err(RelayError::AccessDenied);
        }
        let mut state = self.relay.0.state.lock().map_err(|_| RelayError::Busy)?;
        let group = state.groups.get_mut(&self.key).ok_or(RelayError::Offline)?;
        self.current(group)?;
        let Some(peer) = group
            .clients
            .get_mut(client)
            .filter(|p| p.connection_id == connection)
        else {
            return Ok(());
        };
        match kind {
            "peer.ready" => {
                peer.ready = true;
            }
            "peer.close" => {
                self.relay.disconnect_client(
                    group,
                    client,
                    // Refused, or a Host that accepts no work.
                    code.filter(|code| matches!(code, 4004 | 4005))
                        .unwrap_or(1013),
                    false,
                )?;
            }
            _ => return Err(RelayError::InvalidArguments),
        }
        Ok(())
    }
}
impl Drop for PeerLink {
    fn drop(&mut self) {
        self.relay
            .remove(&self.key, &self.identity, self.generation, 4002);
    }
}

pub(crate) fn frame_parts(frame: &[u8]) -> Result<(&str, &[u8]), RelayError> {
    if frame.len() < 2 || frame.len() > FRAME_LIMIT {
        return Err(RelayError::InvalidArguments);
    }
    let len = u16::from_be_bytes([frame[0], frame[1]]) as usize;
    if len == 0 || len > 128 || frame.len() < 2 + len {
        return Err(RelayError::InvalidArguments);
    }
    let id = std::str::from_utf8(&frame[2..2 + len]).map_err(|_| RelayError::InvalidArguments)?;
    if id.chars().any(char::is_control) {
        return Err(RelayError::InvalidArguments);
    }
    Ok((id, &frame[2 + len..]))
}
fn disconnect_frame(id: &str) -> Bytes {
    let mut frame = Vec::with_capacity(2 + id.len());
    frame.extend_from_slice(&(id.len() as u16).to_be_bytes());
    frame.extend_from_slice(id.as_bytes());
    frame.into()
}

#[cfg(test)]
#[path = "mobile_relay_tests.rs"]
mod tests;
