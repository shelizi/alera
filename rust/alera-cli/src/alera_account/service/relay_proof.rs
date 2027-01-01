//! A relay grant for this computer carries the proof that it holds its relay
//! key. The password alone opens a login under this computer's ID, so a server
//! that MCP clients can reach does not take that login for the computer.
use anyhow::{anyhow, Result};
use reqwest::Method;
use serde_json::{json, Value};

use super::devices::{decode_key, device_proof, DeviceChallenge};
use super::{AleraAccountService, CloudRequestError};
use crate::terminal_host::alera_account::cloud_client::RelayGrant;

impl AleraAccountService {
    /// `role` is the one asked for: none for the own relay, `peer` for another
    /// Host.
    pub(super) async fn proven_grant(
        &self,
        token: &str,
        target: &str,
        role: Option<&str>,
    ) -> Result<RelayGrant> {
        let proof = self.grant_proof(token, target, role).await?;
        self.cloud.relay_grant(token, target, role, proof).await
    }

    /// None where the grant request has to answer for itself: a server from
    /// before the proof, or a computer nobody approved yet.
    async fn grant_proof(
        &self,
        token: &str,
        target: &str,
        role: Option<&str>,
    ) -> Result<Option<Value>> {
        let challenge: DeviceChallenge = match self
            .cloud
            .json(
                Method::POST,
                "/v1/relay/grants/challenge",
                Some(token),
                Some(json!({})),
            )
            .await
        {
            Ok(challenge) => challenge,
            Err(error)
                if error
                    .downcast_ref::<CloudRequestError>()
                    .is_some_and(|error| {
                        error.is_unknown_endpoint() || error.is_unapproved_device()
                    }) =>
            {
                return Ok(None)
            }
            Err(error) => return Err(error),
        };
        let identity = self.relay_identity().await?;
        let account = self
            .local_account()
            .await?
            .ok_or_else(|| anyhow!("Alera account is signed out"))?;
        let proof = device_proof(
            &identity,
            &decode_key(&challenge.public_key)?,
            &[
                &challenge.challenge_id,
                &account.account_id,
                &self.runtime_id,
                "relay-grant",
                target,
                role.unwrap_or("runtime"),
            ],
        )?;
        Ok(Some(json!({
            "challengeId": challenge.challenge_id,
            "proof": proof,
        })))
    }
}

#[cfg(test)]
#[path = "relay_proof_tests.rs"]
mod tests;
