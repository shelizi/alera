//! The six digits both computers show. The server hands out the public keys,
//! so it could put its own between two computers. The digits cover both keys
//! as each side sees them. The computer that asks commits to its random part
//! before it sees the other one, so nobody can search for keys that lead to
//! the same digits: every try is one guess in a million, and tries are few.
use super::PeerIdentity;
use crate::terminal_host::relay_runtime_auth::{decode_fixed, encode};
use chrono::{DateTime, Utc};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};
use uuid::Uuid;

pub(crate) const LIFETIME: Duration = Duration::from_secs(5 * 60);
const TRIES_WITHIN: Duration = Duration::from_secs(10 * 60);
const MAX_TRIES: usize = 5;
const MAX_TRIES_OF_ALL: usize = 15;

pub(crate) fn random() -> [u8; 32] {
    crate::terminal_host::relay_crypto::IdentityKeyPair::generate().private_bytes()
}

pub(crate) fn commitment(nonce: &[u8; 32]) -> String {
    let hash = Sha256::new()
        .chain_update(b"ALERA-PEER-COMMITMENT-V1")
        .chain_update(nonce);
    encode(hash.finalize())
}

/// `asking` is the computer that wants to give out work.
pub(crate) fn code(
    account: &str,
    asking: (&str, &str),
    accepting: (&str, &str),
    asking_nonce: &[u8; 32],
    accepting_nonce: &[u8; 32],
) -> String {
    let mut hash = Sha256::new().chain_update(b"ALERA-PEER-CODE-V1");
    for field in [account, asking.0, asking.1, accepting.0, accepting.1] {
        hash.update((field.len() as u32).to_be_bytes());
        hash.update(field.as_bytes());
    }
    let hash = hash
        .chain_update(asking_nonce)
        .chain_update(accepting_nonce)
        .finalize();
    let number = u64::from_be_bytes(hash[..8].try_into().expect("eight bytes"));
    format!("{:06}", number % 1_000_000)
}

/// What the user of the accepting computer sees.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Question {
    pub request_id: String,
    pub runtime_id: String,
    pub name: String,
    pub code: String,
    pub expires_at: DateTime<Utc>,
}

struct Pending {
    id: String,
    peer: PeerIdentity,
    name: String,
    commitment: String,
    nonce: [u8; 32],
    code: Option<String>,
    until: Instant,
    expires_at: DateTime<Utc>,
}

/// Only one question is open at a time, so the user never has to tell two
/// numbers apart.
#[derive(Default)]
pub(crate) struct Incoming {
    pending: Option<Pending>,
    tries: Vec<(Instant, String)>,
    refused: HashMap<String, Instant>,
}

impl Incoming {
    fn open(&mut self, now: Instant) -> Option<&mut Pending> {
        if self.pending.as_ref().is_some_and(|p| p.until <= now) {
            self.pending = None;
        }
        self.pending.as_mut()
    }

    /// The ID of the question and the random part of this computer.
    pub(crate) fn start(
        &mut self,
        peer: &PeerIdentity,
        name: &str,
        commitment: &str,
        now: Instant,
    ) -> Result<(String, String), &'static str> {
        decode_fixed(commitment).map_err(|_| "invalid_request")?;
        let recent = |at: &Instant| now.duration_since(*at) < TRIES_WITHIN;
        self.refused.retain(|_, at| recent(at));
        self.tries.retain(|(at, _)| recent(at));
        if self.refused.contains_key(&peer.runtime_id) {
            return Err("pairing_refused");
        }
        let own = |(_, id): &&(Instant, String)| *id == peer.runtime_id;
        if self.tries.iter().filter(own).count() >= MAX_TRIES
            || self.tries.len() >= MAX_TRIES_OF_ALL
        {
            return Err("too_many_tries");
        }
        if self.open(now).is_some_and(|p| p.peer != *peer) {
            return Err("pairing_busy");
        }
        self.tries.push((now, peer.runtime_id.clone()));
        let pending = Pending {
            id: Uuid::new_v4().to_string(),
            peer: peer.clone(),
            name: name.into(),
            commitment: commitment.into(),
            nonce: random(),
            code: None,
            until: now + LIFETIME,
            expires_at: Utc::now() + LIFETIME,
        };
        let answer = (pending.id.clone(), encode(pending.nonce));
        self.pending = Some(pending);
        Ok(answer)
    }

    /// From here on the user sees the question.
    pub(crate) fn reveal(
        &mut self,
        peer: &PeerIdentity,
        own: (&str, &str),
        id: &str,
        nonce: &str,
        now: Instant,
    ) -> Result<DateTime<Utc>, &'static str> {
        let nonce = decode_fixed(nonce).map_err(|_| "invalid_request")?;
        let Some(pending) = self
            .open(now)
            .filter(|p| p.id == id && p.peer == *peer && p.code.is_none())
        else {
            return Err("pairing_expired");
        };
        if commitment(&nonce) != pending.commitment {
            self.pending = None;
            return Err("invalid_request");
        }
        pending.code = Some(code(
            &peer.account_id,
            (&peer.runtime_id, &peer.public_key),
            own,
            &nonce,
            &pending.nonce,
        ));
        Ok(pending.expires_at)
    }

    pub(crate) fn question(&mut self, now: Instant) -> Option<Question> {
        let pending = self.open(now)?;
        Some(Question {
            request_id: pending.id.clone(),
            runtime_id: pending.peer.runtime_id.clone(),
            name: pending.name.clone(),
            code: pending.code.clone()?,
            expires_at: pending.expires_at,
        })
    }

    /// The answer names the question and the digits the user saw, so it never
    /// counts for a question that took its place in the meantime.
    pub(crate) fn answer(
        &mut self,
        id: &str,
        code: &str,
        agreed: bool,
        now: Instant,
    ) -> Option<(PeerIdentity, String)> {
        self.open(now)
            .filter(|p| p.id == id && p.code.as_deref() == Some(code))?;
        let pending = self.pending.take()?;
        if !agreed {
            self.refused.insert(pending.peer.runtime_id.clone(), now);
        }
        Some((pending.peer, pending.name))
    }

    pub(crate) fn forget(&mut self) {
        self.pending = None;
    }
}
