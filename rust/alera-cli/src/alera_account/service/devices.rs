//! Devices of the signed-in account on the private server. An approved desktop
//! approves the others; each change also proves that it holds its relay key.
use anyhow::{Context as _, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use hmac::{Hmac, KeyInit, Mac};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use super::{AleraAccountService, CloudRequestError};
use crate::terminal_host::relay_crypto::IdentityKeyPair;

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct DeviceChange {
    action: String,
    kind: String,
    id: String,
    /// The reviewed public key when approving, the new name when renaming.
    #[serde(default)]
    value: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct DeviceChallenge {
    pub(super) challenge_id: String,
    pub(super) public_key: String,
}

pub(super) fn decode_key(encoded: &str) -> Result<[u8; 32]> {
    URL_SAFE_NO_PAD
        .decode(encoded)
        .ok()
        .and_then(|bytes| bytes.try_into().ok())
        .context("The server sent an invalid device key.")
}

fn fingerprint(key: &[u8]) -> String {
    Sha256::digest(key)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Mirrors `proof_mac` in `cloud/src/relay/challenges.rs`.
pub(super) fn device_proof(
    identity: &IdentityKeyPair,
    challenge_key: &[u8; 32],
    fields: &[&str],
) -> Result<String> {
    let shared = identity
        .agree(challenge_key)
        .context("The server sent an invalid device key.")?;
    let key = Sha256::new()
        .chain_update(b"alera-device-proof-v1")
        .chain_update(shared.as_slice())
        .chain_update(challenge_key)
        .chain_update(identity.public_bytes())
        .finalize();
    let mut mac = Hmac::<Sha256>::new_from_slice(&key)?;
    for field in fields {
        mac.update(&(field.len() as u32).to_be_bytes());
        mac.update(field.as_bytes());
    }
    Ok(URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes()))
}

impl AleraAccountService {
    /// `approved` is false while this desktop itself waits for approval.
    pub(crate) async fn devices(&self) -> Result<Value> {
        let identity = self.relay_identity().await?;
        let mut report = json!({
            "approved": true,
            "runtimeId": self.runtime_id,
            "fingerprint": fingerprint(&identity.public_bytes()),
            "devices": [],
        });
        let token = self.access_token().await?;
        let listed: Result<Value> = self
            .cloud
            .json(Method::GET, "/v1/devices", Some(&token), None)
            .await;
        let mut listed = match listed {
            Ok(listed) => listed,
            Err(error)
                if error
                    .downcast_ref::<CloudRequestError>()
                    .is_some_and(CloudRequestError::is_unapproved_device) =>
            {
                report["approved"] = json!(false);
                return Ok(report);
            }
            Err(error) => return Err(error),
        };
        for device in listed["devices"].as_array_mut().into_iter().flatten() {
            let key = device["publicKey"].as_str().map(decode_key).transpose()?;
            device["fingerprint"] = json!(key.map(|key| fingerprint(&key)));
        }
        report["devices"] = listed["devices"].take();
        Ok(report)
    }

    pub(crate) async fn change_device(&self, change: DeviceChange) -> Result<Value> {
        let identity = self.relay_identity().await?;
        let account = self
            .local_account()
            .await?
            .context("Sign in to Alera first.")?;
        let token = self.access_token().await?;
        let challenge: DeviceChallenge = self
            .cloud
            .json(
                Method::POST,
                "/v1/devices/challenge",
                Some(&token),
                Some(json!({})),
            )
            .await?;
        let proof = device_proof(
            &identity,
            &decode_key(&challenge.public_key)?,
            &[
                &challenge.challenge_id,
                &account.account_id,
                &self.runtime_id,
                &change.action,
                &change.kind,
                &change.id,
                &change.value,
            ],
        )?;
        let mut body = serde_json::to_value(change)?;
        body["challengeId"] = json!(challenge.challenge_id);
        body["proof"] = json!(proof);
        self.cloud
            .empty(Method::POST, "/v1/devices/change", Some(&token), Some(body))
            .await?;
        Ok(json!({}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The server and the browser client pin the same bytes.
    #[test]
    fn proof_matches_the_fixed_vector_shared_with_the_server() {
        let device = IdentityKeyPair::from_private([1; 32]);
        let challenge = IdentityKeyPair::from_private([2; 32]);
        let fields = [
            "challenge",
            "account",
            "browser",
            "rename",
            "mobile",
            "phone",
            "手機",
        ];
        assert_eq!(
            device_proof(&device, &challenge.public_bytes(), &fields).unwrap(),
            "NQzqiWMZPEf_DESggT1OARHfjT2MlYccIULauuQM_rQ"
        );
        assert!(device_proof(&device, &[0; 32], &fields).is_err());
    }
}
