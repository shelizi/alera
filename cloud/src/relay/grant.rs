//! Common grant signing and response policy. Storage adapters decide whether
//! the account, session and devices are authorized, and finalize atomically.
use super::challenges::{invalid_proof, proof_required, DeviceChallenges};
use crate::{
    api_models::{ClientKind, RelayGrantRequest, RelayGrantResponse},
    auth::{AuthContext, RelayGrantInput, TokenService, PEER_ROLE},
    error::ApiError,
};
use async_trait::async_trait;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use chrono::Utc;
use url::Url;

#[derive(sqlx::FromRow, PartialEq, Eq)]
pub(crate) struct GrantKeys {
    pub client_key: Vec<u8>,
    pub client_version: i32,
    pub runtime_key: Vec<u8>,
    pub runtime_version: i32,
    /// The asking computer has to prove its key. Only the private server knows
    /// about access by MCP clients.
    #[sqlx(default)]
    pub proof_required: bool,
}
pub(crate) struct IssuedGrant<'a> {
    pub jti: &'a str,
    pub expires_at: i64,
}

#[async_trait]
pub(crate) trait RelayGrantRepository: Send + Sync {
    /// Only a self-hosted server lets the Hosts of an account connect to each
    /// other.
    fn connects_hosts(&self) -> bool {
        false
    }
    async fn keys(&self, auth: &AuthContext, runtime: &str) -> Result<GrantKeys, ApiError>;
    /// Recheck the same session and keys after signing, and record any
    /// deployment-specific admission state before returning a credential.
    async fn finalize(
        &self,
        auth: &AuthContext,
        runtime: &str,
        keys: &GrantKeys,
        issued: IssuedGrant<'_>,
    ) -> Result<(), ApiError>;
}

pub(crate) fn valid_runtime(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && !matches!(id, "." | ".." | "~mcp")
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.~".contains(&b))
}
pub(crate) fn relay_url(base: &Url, runtime: &str) -> Result<String, ApiError> {
    if !valid_runtime(runtime) {
        return Err(ApiError::bad_request(
            "invalid_runtime_id",
            "The runtime ID is invalid.",
        ));
    }
    let mut url = base.clone();
    url.path_segments_mut()
        .map_err(|_| ApiError::internal(anyhow::anyhow!("invalid relay base")))?
        .pop_if_empty()
        .push(runtime);
    Ok(url.to_string())
}
pub(crate) fn unavailable() -> ApiError {
    ApiError::not_found(
        "runtime_unavailable",
        "The runtime is offline or has not enabled relay access.",
    )
}
pub(crate) fn changed() -> ApiError {
    ApiError::forbidden(
        "relay_disabled",
        "Relay access requires an approved registered device.",
    )
}

pub(crate) struct RelayGrantService<'a, R> {
    pub repository: R,
    pub tokens: &'a TokenService,
    pub base: &'a Url,
    /// None where no proof can be asked for.
    pub challenges: Option<&'a DeviceChallenges>,
}
impl<R: RelayGrantRepository> RelayGrantService<'_, R> {
    pub(crate) async fn issue(
        &self,
        auth: &AuthContext,
        request: RelayGrantRequest,
    ) -> Result<RelayGrantResponse, ApiError> {
        auth.require_scope("relay:grant")?;
        let runtime = request.runtime_id;
        let relay_url = relay_url(self.base, &runtime)?;
        let peer = match request.role.as_deref() {
            None => false,
            Some(PEER_ROLE) if self.repository.connects_hosts() => true,
            Some(_) => {
                return Err(ApiError::bad_request(
                    "unsupported_relay_role",
                    "This server does not offer that kind of connection.",
                ))
            }
        };
        let allowed = match auth.client_kind {
            // The own Host without the role, another one only with it.
            ClientKind::Runtime => (auth.client_id != runtime) == peer,
            ClientKind::Mobile => !peer,
        };
        if !allowed {
            return Err(ApiError::forbidden(
                "runtime_not_owned",
                "The session cannot request a grant for another runtime.",
            ));
        }
        let role = if peer {
            PEER_ROLE
        } else {
            auth.client_kind.as_str()
        };
        let keys = self.repository.keys(auth, &runtime).await?;
        if keys.client_key.len() != 32
            || keys.runtime_key.len() != 32
            || !(1..=1_000_000).contains(&keys.client_version)
            || !(1..=1_000_000).contains(&keys.runtime_version)
        {
            return Err(changed());
        }
        // A wrong proof is refused even where none was needed.
        let proven = match &request.device_proof {
            Some(proof) => {
                self.challenges
                    .ok_or_else(invalid_proof)?
                    .verify_relay_grant(auth, proof, &keys.client_key, &runtime, role)?;
                true
            }
            None if keys.proof_required => return Err(proof_required()),
            None => false,
        };
        let client_public_key = URL_SAFE_NO_PAD.encode(&keys.client_key);
        let runtime_public_key = URL_SAFE_NO_PAD.encode(&keys.runtime_key);
        let input = RelayGrantInput {
            account_id: auth.account_id,
            runtime_id: &runtime,
            client_id: &auth.client_id,
            role,
            key_version: keys.client_version,
            client_public_key: &client_public_key,
            runtime_public_key: &runtime_public_key,
        };
        let grant = if proven {
            self.tokens.issue_proven_relay_grant(input).await?
        } else {
            self.tokens.issue_relay_grant(input).await?
        };
        let verified = self.tokens.verify_relay_peer(&grant)?;
        let claims = verified.claims();
        self.repository
            .finalize(
                auth,
                &runtime,
                &keys,
                IssuedGrant {
                    jti: &claims.jti,
                    expires_at: claims.exp,
                },
            )
            .await?;
        if let (true, Some(challenges)) = (proven, self.challenges) {
            challenges.record_proven(auth, &keys.client_key)?;
        }
        let expires_in = claims.exp - Utc::now().timestamp();
        if expires_in <= 0 {
            return Err(changed());
        }
        Ok(RelayGrantResponse {
            grant,
            relay_url,
            expires_in,
            account_id: auth.account_id,
            runtime_id: runtime,
            client_id: auth.client_id.clone(),
            client_kind: role.into(),
            client_key_version: keys.client_version,
            client_public_key,
            runtime_public_key: (peer || auth.client_kind == ClientKind::Mobile)
                .then_some(runtime_public_key),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signing::LocalEd25519Signer;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    use uuid::Uuid;
    struct Fixture {
        calls: AtomicUsize,
        reject_finalize: bool,
    }
    #[async_trait]
    impl RelayGrantRepository for Fixture {
        async fn keys(&self, _: &AuthContext, _: &str) -> Result<GrantKeys, ApiError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            Ok(GrantKeys {
                client_key: vec![1; 32],
                runtime_key: vec![1; 32],
                client_version: 2,
                runtime_version: 2,
                proof_required: false,
            })
        }
        async fn finalize(
            &self,
            _: &AuthContext,
            _: &str,
            keys: &GrantKeys,
            issued: IssuedGrant<'_>,
        ) -> Result<(), ApiError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            assert_eq!(keys.runtime_version, 2);
            assert!(Uuid::parse_str(issued.jti).is_ok());
            assert!(issued.expires_at > Utc::now().timestamp());
            if self.reject_finalize {
                Err(changed())
            } else {
                Ok(())
            }
        }
    }
    #[tokio::test]
    async fn relay_grant_service_never_returns_unfinalized_credentials() {
        let tokens = TokenService::new(
            Arc::new(
                LocalEd25519Signer::from_seed_b64url(
                    "fixture".into(),
                    &URL_SAFE_NO_PAD.encode([9; 32]),
                )
                .unwrap(),
            ),
            "https://example.test".into(),
            "alera-cloud".into(),
        );
        let base = Url::parse("wss://example.test/v1/relay/").unwrap();
        let mut auth = AuthContext {
            account_id: Uuid::new_v4(),
            family_id: Uuid::new_v4(),
            client_id: "pc".into(),
            client_kind: ClientKind::Runtime,
            auth_time: Utc::now(),
            scopes: vec!["relay:grant".into()],
        };
        let make = |id: &str| RelayGrantRequest {
            runtime_id: id.into(),
            role: None,
            device_proof: None,
        };
        let mut service = RelayGrantService {
            repository: Fixture {
                calls: AtomicUsize::new(0),
                reject_finalize: true,
            },
            tokens: &tokens,
            base: &base,
            challenges: None,
        };
        assert!(service.issue(&auth, make("../other")).await.is_err());
        assert!(service.issue(&auth, make("other")).await.is_err());
        assert_eq!(service.repository.calls.load(Ordering::SeqCst), 0);
        assert!(service.issue(&auth, make("pc")).await.is_err());
        assert_eq!(service.repository.calls.load(Ordering::SeqCst), 2);
        service.repository.reject_finalize = false;
        let response = service.issue(&auth, make("pc")).await.unwrap();
        assert_eq!(response.relay_url, "wss://example.test/v1/relay/pc");
        assert!(response.runtime_public_key.is_none());
        assert_eq!(response.client_key_version, 2);
        assert!(response.expires_in > 0 && response.expires_in <= 120);
        auth.client_kind = ClientKind::Mobile;
        auth.client_id = "phone".into();
        assert!(service
            .issue(&auth, make("pc"))
            .await
            .unwrap()
            .runtime_public_key
            .is_some());
    }
}
