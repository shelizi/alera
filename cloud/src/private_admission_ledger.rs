//! Who a request counts against. A caller that proves who it is never shares a
//! budget or a table with callers that do not, so neither can be used up by
//! strangers.
use crate::{auth::TokenService, mcp_websocket::GRANT_PROTOCOL_PREFIX, private_admission::Lane};
use axum::http::{header, HeaderMap};
use std::{
    collections::HashMap,
    hash::Hash,
    net::{IpAddr, Ipv6Addr},
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use uuid::Uuid;

const SOURCE_CAP: usize = 4096;
const SUBJECT_CAP: usize = 4096;
const KNOWN_CAP: usize = 1024;
const IDLE: Duration = Duration::from_secs(300);
const KNOWN_FOR: Duration = Duration::from_secs(24 * 3600);
/// IPv6 /64 networks of one /48 that may hold an entry at once, so that one
/// delegation cannot fill the table for everybody else.
const NETWORKS_PER_SITE: usize = 64;

pub(crate) struct Bucket {
    remaining: f64,
    burst: f64,
    per_second: f64,
    updated: Instant,
}
impl Bucket {
    pub(crate) fn new(burst: u32, per_minute: u32, now: Instant) -> Self {
        assert!(burst > 0 && per_minute > 0);
        Self {
            remaining: f64::from(burst),
            burst: f64::from(burst),
            per_second: f64::from(per_minute) / 60.0,
            updated: now,
        }
    }
    pub(crate) fn take(&mut self, now: Instant) -> Result<(), u64> {
        self.remaining = (self.remaining
            + now.saturating_duration_since(self.updated).as_secs_f64() * self.per_second)
            .min(self.burst);
        self.updated = self.updated.max(now);
        if self.remaining >= 1.0 {
            self.remaining -= 1.0;
            Ok(())
        } else {
            Err(((1.0 - self.remaining) / self.per_second).ceil().max(1.0) as u64)
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    Rate(u64),
    Busy,
}

struct Entry {
    buckets: [Bucket; Lane::COUNT],
    slots: [Arc<Semaphore>; Lane::COUNT],
    last_seen: Instant,
}

/// Rate and simultaneous requests of each key in each lane.
pub(crate) struct Usage<K> {
    entries: HashMap<K, Entry>,
    cap: usize,
    limits: fn(Lane) -> (u32, u32, usize),
}

impl<K: Eq + Hash + Copy> Usage<K> {
    pub(crate) fn new(cap: usize, limits: fn(Lane) -> (u32, u32, usize)) -> Self {
        Self {
            entries: HashMap::new(),
            cap,
            limits,
        }
    }

    /// A live entry is never evicted to admit another: that would hand its
    /// caller a fresh budget.
    pub(crate) fn take(
        &mut self,
        key: K,
        lane: Lane,
        now: Instant,
    ) -> Result<OwnedSemaphorePermit, Refusal> {
        if !self.entries.contains_key(&key) && self.entries.len() >= self.cap {
            self.entries
                .retain(|_, entry| now.saturating_duration_since(entry.last_seen) < IDLE);
            if self.entries.len() >= self.cap {
                return Err(Refusal::Rate(60));
            }
        }
        let limits = self.limits;
        let entry = self.entries.entry(key).or_insert_with(|| Entry {
            buckets: Lane::ALL.map(|lane| {
                let (burst, rate, _) = limits(lane);
                Bucket::new(burst, rate, now)
            }),
            slots: Lane::ALL.map(|lane| Arc::new(Semaphore::new(limits(lane).2))),
            last_seen: now,
        });
        entry.last_seen = entry.last_seen.max(now);
        let slot = entry.slots[lane as usize]
            .clone()
            .try_acquire_owned()
            .map_err(|_| Refusal::Busy)?;
        entry.buckets[lane as usize]
            .take(now)
            .map_err(Refusal::Rate)?;
        Ok(slot)
    }

    #[cfg(test)]
    pub(crate) fn contains(&self, key: &K) -> bool {
        self.entries.contains_key(key)
    }
    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }
}

fn site(ip: Ipv6Addr) -> u128 {
    u128::from(ip) >> 80
}

/// One source address gets what it always got: half the rate of the lane.
fn source_limits(lane: Lane) -> (u32, u32, usize) {
    let (burst, rate) = lane.source_limits();
    (burst, rate, lane.limits().2)
}

fn subject_limits(lane: Lane) -> (u32, u32, usize) {
    lane.limits()
}

pub(crate) struct Ledger {
    anonymous: Usage<IpAddr>,
    known: HashMap<IpAddr, Instant>,
    known_usage: Usage<IpAddr>,
    subjects: Usage<Uuid>,
}

impl Ledger {
    pub(crate) fn new() -> Self {
        Self {
            anonymous: Usage::new(SOURCE_CAP, source_limits),
            known: HashMap::new(),
            known_usage: Usage::new(KNOWN_CAP, source_limits),
            subjects: Usage::new(SUBJECT_CAP, subject_limits),
        }
    }

    /// Whether this source proved who it was within the last day.
    pub(crate) fn is_known(&self, source: IpAddr, now: Instant) -> bool {
        self.known
            .get(&source)
            .is_some_and(|at| now.saturating_duration_since(*at) < KNOWN_FOR)
    }

    pub(crate) fn remember(&mut self, source: IpAddr, now: Instant) {
        if !self.known.contains_key(&source) && self.known.len() >= KNOWN_CAP {
            self.known
                .retain(|_, at| now.saturating_duration_since(*at) < KNOWN_FOR);
            if self.known.len() >= KNOWN_CAP {
                let oldest = self.known.iter().min_by_key(|(_, at)| **at);
                if let Some(oldest) = oldest.map(|(ip, _)| *ip) {
                    self.known.remove(&oldest);
                }
            }
        }
        self.known.insert(source, now);
    }

    pub(crate) fn subject(
        &mut self,
        subject: Uuid,
        lane: Lane,
        now: Instant,
    ) -> Result<OwnedSemaphorePermit, Refusal> {
        self.subjects.take(subject, lane, now)
    }

    pub(crate) fn known_source(
        &mut self,
        source: IpAddr,
        lane: Lane,
        now: Instant,
    ) -> Result<OwnedSemaphorePermit, Refusal> {
        self.known_usage.take(source, lane, now)
    }

    pub(crate) fn anonymous_source(
        &mut self,
        source: IpAddr,
        lane: Lane,
        now: Instant,
    ) -> Result<OwnedSemaphorePermit, Refusal> {
        if let IpAddr::V6(v6) = source {
            if !self.anonymous.entries.contains_key(&source) {
                let neighbours = self
                    .anonymous
                    .entries
                    .iter()
                    .filter(|(ip, entry)| {
                        matches!(ip, IpAddr::V6(other) if site(*other) == site(v6))
                            && now.saturating_duration_since(entry.last_seen) < IDLE
                    })
                    .count();
                if neighbours >= NETWORKS_PER_SITE {
                    return Err(Refusal::Rate(60));
                }
            }
        }
        self.anonymous.take(source, lane, now)
    }
}

/// The account or external grant a request proves to act for. Only signature
/// and lifetime are checked here, without the database; the handler still
/// decides whether the credential is allowed to do anything.
pub(crate) fn verified_subject(
    tokens: &TokenService,
    lane: Lane,
    headers: &HeaderMap,
) -> Option<Uuid> {
    let mut values = headers.get_all(header::AUTHORIZATION).iter();
    let bearer = values
        .next()
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "));
    if values.next().is_some() {
        return None;
    }
    match lane {
        Lane::Mcp => {
            let resource = format!("{}/mcp", tokens.issuer());
            tokens
                .verify_mcp_access(bearer?, &resource)
                .map(|claims| claims.grant_id)
        }
        Lane::Handshake => {
            // A browser cannot set headers on a WebSocket, so it offers the
            // grant as a subprotocol.
            let token = bearer.or_else(|| {
                headers
                    .get_all(header::SEC_WEBSOCKET_PROTOCOL)
                    .iter()
                    .filter_map(|value| value.to_str().ok())
                    .flat_map(|value| value.split(','))
                    .find_map(|value| value.trim().strip_prefix(GRANT_PROTOCOL_PREFIX))
            })?;
            tokens
                .verify_relay_peer(token)
                .ok()
                .map(|grant| grant.claims().account_id)
        }
        _ => tokens
            .verify(bearer?)
            .ok()
            .and_then(|claims| Uuid::parse_str(&claims.sub).ok()),
    }
}

#[cfg(test)]
#[path = "private_admission_ledger_tests.rs"]
mod tests;
