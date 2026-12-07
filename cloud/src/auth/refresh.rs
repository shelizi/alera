//! Shared refresh credential format, expiry policy and repository dispatch.
//! Only the hashed presented credential crosses the repository boundary.
//! Native adapters own all replay detection, transaction and rotation ordering.
use super::{
    validation::{hash_secret, random_secret},
    TokenService,
};
use crate::{
    api_models::{AccountSummary, ClientKind, ClientSummary, TokenEnvelope},
    error::ApiError,
};
use async_trait::async_trait;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};

pub(super) const IDLE_SECONDS: i64 = 30 * 86400;
pub(super) const ABSOLUTE_SECONDS: i64 = 365 * 86400;

pub(super) fn random_refresh_token() -> String {
    random_secret("art_")
}
pub(super) fn invalid_refresh() -> ApiError {
    ApiError::unauthorized(
        "invalid_refresh_token",
        "The refresh token is invalid or expired.",
    )
}
pub(super) fn replay() -> ApiError {
    ApiError::unauthorized(
        "refresh_token_reuse",
        "Refresh token reuse revoked the entire session.",
    )
}
pub(super) fn refresh_hash(value: &str) -> Result<Vec<u8>, ApiError> {
    let encoded = value.strip_prefix("art_").ok_or_else(invalid_refresh)?;
    if encoded.len() != 43
        || !URL_SAFE_NO_PAD
            .decode(encoded)
            .is_ok_and(|v| v.len() == 32 && URL_SAFE_NO_PAD.encode(v) == encoded)
    {
        return Err(invalid_refresh());
    }
    Ok(hash_secret(value))
}

#[async_trait]
pub(super) trait RefreshRepository: Send + Sync {
    async fn rotate_hashed(
        &self,
        tokens: &TokenService,
        hash: &[u8],
    ) -> Result<TokenEnvelope, ApiError>;
    async fn revoke_hashed(&self, hash: &[u8], reason: &str) -> Result<(), ApiError>;
}

pub(super) async fn rotate<R: RefreshRepository>(
    repository: &R,
    tokens: &TokenService,
    presented: &str,
) -> Result<TokenEnvelope, ApiError> {
    repository
        .rotate_hashed(tokens, &refresh_hash(presented)?)
        .await
}

pub(super) async fn revoke<R: RefreshRepository>(
    repository: &R,
    presented: &str,
    reason: &str,
) -> Result<(), ApiError> {
    repository
        .revoke_hashed(&refresh_hash(presented)?, reason)
        .await
}

pub(super) fn envelope(
    tokens: &TokenService,
    account: AccountSummary,
    client_id: &str,
    kind: ClientKind,
    access_token: String,
    refresh_token: String,
) -> TokenEnvelope {
    TokenEnvelope {
        access_token,
        refresh_token,
        token_type: "Bearer",
        expires_in: tokens.expires_in_seconds(),
        account,
        client: ClientSummary {
            id: client_id.to_owned(),
            kind: kind.as_str().to_owned(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refresh_credentials_are_canonical_and_hashed() {
        let first = random_refresh_token();
        let second = random_refresh_token();
        assert_ne!(first, second);
        assert_eq!(refresh_hash(&first).unwrap(), hash_secret(&first));
        assert_ne!(
            refresh_hash(&first).unwrap(),
            refresh_hash(&second).unwrap()
        );
        for invalid in [
            "short".to_owned(),
            format!("wrong_{}", "a".repeat(43)),
            format!("{first}="),
            format!("art_{}", "a".repeat(42)),
            format!("art_{}", "a".repeat(44)),
            format!("art_{}", "a".repeat(43)),
        ] {
            assert!(refresh_hash(&invalid).is_err());
        }
    }
}
