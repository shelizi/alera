//! Proof that a caller holds the private relay key of an approved device. A
//! session says which device it is, but the password is enough to open one
//! under any device ID, so what only that computer may do also needs the key.
use crate::{api_models::DeviceProof, auth::AuthContext, error::ApiError};
use aws_lc_rs::agreement::{agree, PrivateKey, UnparsedPublicKey, X25519};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use hmac::{Hmac, KeyInit, Mac};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};
use uuid::Uuid;

const CHALLENGE_LIFETIME: Duration = Duration::from_secs(60);
const MAX_CHALLENGES: usize = 1024;
const MAX_CHALLENGES_PER_DEVICE: usize = 16;
// A connected computer proves itself again with every renewal of its grant.
const PROVEN_LIFETIME: Duration = Duration::from_secs(24 * 60 * 60);
const MAX_PROVEN: usize = 4096;
/// Names the relay grant inside the signed fields. No device action has it.
pub(crate) const RELAY_GRANT_PURPOSE: &str = "relay-grant";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Purpose {
    DeviceChange,
    RelayGrant,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DeviceChallenge {
    challenge_id: Uuid,
    public_key: String,
}

pub(crate) fn invalid_proof() -> ApiError {
    ApiError::forbidden(
        "invalid_device_proof",
        "This device could not prove that it holds its approved key.",
    )
}
pub(crate) fn proof_required() -> ApiError {
    ApiError::forbidden(
        "device_proof_required",
        "Update Alera on this computer. It has to prove that it holds its approved key.",
    )
}

struct Pending {
    account: Uuid,
    client: String,
    family: Uuid,
    purpose: Purpose,
    device_key: Vec<u8>,
    key: PrivateKey,
    expires: Instant,
}

#[derive(Default)]
struct State {
    pending: HashMap<Uuid, Pending>,
    /// Login families that proved the key their device had then.
    proven: HashMap<Uuid, (Vec<u8>, Instant)>,
}

/// One-use challenges, one per login and purpose. Everything lives in memory
/// because the relay itself already requires a single server process.
#[derive(Clone, Default)]
pub(crate) struct DeviceChallenges(Arc<Mutex<State>>);
impl DeviceChallenges {
    /// `device_key` is the approved key the answer has to be made with.
    pub(crate) fn issue(
        &self,
        auth: &AuthContext,
        purpose: Purpose,
        device_key: &[u8],
    ) -> Result<DeviceChallenge, ApiError> {
        let failed = |_| ApiError::internal(anyhow::anyhow!("device challenge key"));
        let key = PrivateKey::generate(&X25519).map_err(failed)?;
        let public_key = URL_SAFE_NO_PAD.encode(key.compute_public_key().map_err(failed)?);
        let mut state = self.lock()?;
        let pending = &mut state.pending;
        let now = Instant::now();
        pending
            .retain(|_, p| p.expires > now && (p.family != auth.family_id || p.purpose != purpose));
        let of_device = |p: &Pending| p.account == auth.account_id && p.client == auth.client_id;
        if pending.values().filter(|p| of_device(p)).count() >= MAX_CHALLENGES_PER_DEVICE {
            let oldest = pending
                .iter()
                .filter(|(_, p)| of_device(p))
                .min_by_key(|(_, p)| p.expires)
                .map(|(id, _)| *id);
            if let Some(oldest) = oldest {
                pending.remove(&oldest);
            }
        }
        if pending.len() >= MAX_CHALLENGES {
            return Err(ApiError::unavailable("busy", "Try again in a minute."));
        }
        let challenge_id = Uuid::new_v4();
        pending.insert(
            challenge_id,
            Pending {
                account: auth.account_id,
                client: auth.client_id.clone(),
                family: auth.family_id,
                purpose,
                device_key: device_key.to_vec(),
                key,
                expires: now + CHALLENGE_LIFETIME,
            },
        );
        Ok(DeviceChallenge {
            challenge_id,
            public_key,
        })
    }

    /// Uses the challenge up and checks the answer over `fields`, which follow
    /// the challenge ID, account and device.
    pub(crate) fn verify(
        &self,
        auth: &AuthContext,
        purpose: Purpose,
        device_key: &[u8],
        challenge_id: Uuid,
        proof: &str,
        fields: &[&str],
    ) -> Result<(), ApiError> {
        let challenge = self
            .lock()?
            .pending
            .remove(&challenge_id)
            .filter(|p| {
                p.expires > Instant::now()
                    && p.account == auth.account_id
                    && p.client == auth.client_id
                    && p.family == auth.family_id
                    && p.purpose == purpose
                    && p.device_key == device_key
            })
            .ok_or_else(invalid_proof)?
            .key;
        let proof = URL_SAFE_NO_PAD.decode(proof).map_err(|_| invalid_proof())?;
        let public = challenge
            .compute_public_key()
            .map_err(|_| invalid_proof())?;
        let id = challenge_id.to_string();
        let account = auth.account_id.to_string();
        let mut signed = vec![id.as_str(), account.as_str(), auth.client_id.as_str()];
        signed.extend_from_slice(fields);
        let mac = agree(
            &challenge,
            UnparsedPublicKey::new(&X25519, device_key),
            invalid_proof(),
            |shared| proof_mac(shared, public.as_ref(), device_key, &signed),
        )?;
        mac.verify_slice(&proof).map_err(|_| invalid_proof())
    }

    pub(crate) fn verify_relay_grant(
        &self,
        auth: &AuthContext,
        proof: &DeviceProof,
        device_key: &[u8],
        runtime: &str,
        role: &str,
    ) -> Result<(), ApiError> {
        self.verify(
            auth,
            Purpose::RelayGrant,
            device_key,
            proof.challenge_id,
            &proof.proof,
            &[RELAY_GRANT_PURPOSE, runtime, role],
        )
    }

    pub(crate) fn record_proven(
        &self,
        auth: &AuthContext,
        device_key: &[u8],
    ) -> Result<(), ApiError> {
        let mut state = self.lock()?;
        let now = Instant::now();
        state.proven.retain(|_, (_, expires)| *expires > now);
        if state.proven.len() >= MAX_PROVEN && !state.proven.contains_key(&auth.family_id) {
            let oldest = state
                .proven
                .iter()
                .min_by_key(|(_, (_, expires))| *expires)
                .map(|(family, _)| *family);
            if let Some(oldest) = oldest {
                state.proven.remove(&oldest);
            }
        }
        state
            .proven
            .insert(auth.family_id, (device_key.to_vec(), now + PROVEN_LIFETIME));
        Ok(())
    }

    /// Whether this login proved the key the device has now.
    pub(crate) fn has_proven(
        &self,
        auth: &AuthContext,
        device_key: &[u8],
    ) -> Result<bool, ApiError> {
        Ok(self
            .lock()?
            .proven
            .get(&auth.family_id)
            .is_some_and(|(key, expires)| *expires > Instant::now() && key == device_key))
    }

    fn lock(&self) -> Result<MutexGuard<'_, State>, ApiError> {
        self.0
            .lock()
            .map_err(|_| ApiError::internal(anyhow::anyhow!("device challenge lock")))
    }
}

/// HMAC keyed by the X25519 secret between the device's relay key and the
/// challenge key. Every field is length-prefixed, so none can run into another.
pub(crate) fn proof_mac(
    shared: &[u8],
    challenge_key: &[u8],
    device_key: &[u8],
    fields: &[&str],
) -> Result<Hmac<Sha256>, ApiError> {
    let key = Sha256::new()
        .chain_update(b"alera-device-proof-v1")
        .chain_update(shared)
        .chain_update(challenge_key)
        .chain_update(device_key)
        .finalize();
    let mut mac = Hmac::<Sha256>::new_from_slice(&key).map_err(ApiError::internal)?;
    for field in fields {
        mac.update(&(field.len() as u32).to_be_bytes());
        mac.update(field.as_bytes());
    }
    Ok(mac)
}

#[cfg(test)]
#[path = "challenges_tests.rs"]
mod tests;
