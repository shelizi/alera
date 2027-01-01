//! Signed single-call grants. The gateway must authorize the caller, resolve
//! the runtime and record the call before invoking this internal signing API.
//! This module deliberately exposes no HTTP endpoint or execution path.

use chrono::Utc;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::TokenService;
use crate::error::ApiError;

pub const MCP_CALL_AUDIENCE: &str = "alera-runtime-mcp";
pub const MCP_CALL_GRANT_SECONDS: i64 = 120;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum McpToolAccess {
    Read,
    Execute,
}

pub struct McpCallGrantInput<'a> {
    pub call_id: Uuid,
    pub account_id: Uuid,
    pub runtime_id: &'a str,
    pub grant_id: Uuid,
    pub client_id: &'a str,
    pub client_name: &'a str,
    pub tool: &'a str,
    pub access: McpToolAccess,
    /// Whether the user and the computer allow this connection to change files.
    pub can_write: bool,
    /// Lowercase hex SHA-256 of the argument bytes the computer receives.
    pub args_sha256: &'a str,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct McpCallGrantClaims<'a> {
    iss: &'a str,
    sub: Uuid,
    aud: &'static str,
    exp: i64,
    iat: i64,
    nbf: i64,
    jti: Uuid,
    account_id: Uuid,
    runtime_id: &'a str,
    grant_id: Uuid,
    client_id: &'a str,
    client_name: &'a str,
    tool: &'a str,
    access: McpToolAccess,
    can_write: bool,
    args_sha256: &'a str,
}

fn valid_field(value: &str, limit: usize) -> bool {
    !value.trim().is_empty() && value.len() <= limit && !value.chars().any(char::is_control)
}

impl TokenService {
    /// Internal signing primitive, not a substitute for the gateway's live
    /// account, consent, scope, runtime and audit checks.
    pub async fn issue_mcp_call_grant(
        &self,
        input: McpCallGrantInput<'_>,
    ) -> Result<String, ApiError> {
        if input.call_id.is_nil()
            || input.account_id.is_nil()
            || input.grant_id.is_nil()
            || !valid_field(input.runtime_id, 256)
            || !valid_field(input.client_id, 2048)
            || !valid_field(input.client_name, 256)
            || !valid_field(input.tool, 256)
            || !valid_digest(input.args_sha256)
        {
            return Err(ApiError::bad_request(
                "invalid_mcp_call",
                "The MCP call identity is invalid.",
            ));
        }
        let now = Utc::now().timestamp();
        let claims = McpCallGrantClaims {
            iss: &self.issuer,
            sub: input.account_id,
            aud: MCP_CALL_AUDIENCE,
            exp: now + MCP_CALL_GRANT_SECONDS,
            iat: now,
            nbf: now - 5,
            jti: input.call_id,
            account_id: input.account_id,
            runtime_id: input.runtime_id,
            grant_id: input.grant_id,
            client_id: input.client_id,
            client_name: input.client_name,
            tool: input.tool,
            access: input.access,
            can_write: input.can_write,
            args_sha256: input.args_sha256,
        };
        self.sign_jwt("mcp-call+jwt", &claims).await
    }
}

fn valid_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// Owned claims returned only after verifying the typed call token.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct VerifiedMcpCall {
    iss: String,
    sub: Uuid,
    aud: String,
    exp: i64,
    iat: i64,
    nbf: i64,
    jti: Uuid,
    account_id: Uuid,
    runtime_id: String,
    grant_id: Uuid,
    client_id: String,
    client_name: String,
    tool: String,
    access: McpToolAccess,
    /// Read by the computer; a grant without it is not one of ours.
    #[allow(dead_code)]
    can_write: bool,
    args_sha256: String,
}
impl VerifiedMcpCall {
    pub(crate) fn id(&self) -> Uuid {
        self.jti
    }
    pub(crate) fn account(&self) -> Uuid {
        self.account_id
    }
    pub(crate) fn runtime(&self) -> &str {
        &self.runtime_id
    }
    pub(crate) fn tool(&self) -> &str {
        &self.tool
    }
    pub(crate) fn access(&self) -> McpToolAccess {
        self.access
    }
    pub(crate) fn args_sha256(&self) -> &str {
        &self.args_sha256
    }
    pub(crate) fn expires_at(&self) -> i64 {
        self.exp
    }
}

impl TokenService {
    pub(crate) fn verify_mcp_call(&self, token: &str) -> Result<VerifiedMcpCall, ApiError> {
        let invalid = || {
            ApiError::unauthorized(
                "invalid_mcp_call",
                "The MCP call grant is invalid or expired.",
            )
        };
        if token.len() > 16 * 1024 {
            return Err(invalid());
        }
        let claims: VerifiedMcpCall = self.verify_signed_claims(token, "mcp-call+jwt")?;
        let now = Utc::now().timestamp();
        if claims.iss != self.issuer
            || claims.aud != MCP_CALL_AUDIENCE
            || claims.sub != claims.account_id
            || claims.account_id.is_nil()
            || claims.jti.is_nil()
            || claims.grant_id.is_nil()
            || !valid_field(&claims.runtime_id, 256)
            || !valid_field(&claims.client_id, 2048)
            || !valid_field(&claims.client_name, 256)
            || !valid_field(&claims.tool, 256)
            || !valid_digest(&claims.args_sha256)
            || !super::tokens::valid_short_grant_time(claims.iat, claims.nbf, claims.exp, now)
        {
            return Err(invalid());
        }
        Ok(claims)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{api_models::ClientKind, signing::LocalEd25519Signer};
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
    use ed25519_dalek::{Signature, Verifier, VerifyingKey};
    use serde_json::Value;
    use std::sync::Arc;

    fn service() -> TokenService {
        let signer = LocalEd25519Signer::from_seed_b64url(
            "fixture".into(),
            &URL_SAFE_NO_PAD.encode([9_u8; 32]),
        )
        .unwrap();
        TokenService::new(
            Arc::new(signer),
            "https://issuer.example".into(),
            "alera-cloud".into(),
        )
    }

    fn input() -> McpCallGrantInput<'static> {
        McpCallGrantInput {
            call_id: Uuid::now_v7(),
            account_id: Uuid::now_v7(),
            grant_id: Uuid::now_v7(),
            runtime_id: "runtime-1",
            client_id: "https://client.example/metadata",
            client_name: "Test Client",
            tool: "workspace_list",
            access: McpToolAccess::Read,
            can_write: false,
            args_sha256: "44136fa355b3678a1146ad16f7e8649e94fb4fc21fe77e8310c060f61caaff8a",
        }
    }

    #[tokio::test]
    async fn signed_call_grant_has_upstream_claim_shape_and_separate_audience() {
        let service = service();
        let input = input();
        let call_id = input.call_id;
        let account_id = input.account_id;
        let grant_id = input.grant_id;
        let token = service.issue_mcp_call_grant(input).await.unwrap();
        let parts: Vec<_> = token.split('.').collect();
        assert_eq!(parts.len(), 3);
        let header: Value =
            serde_json::from_slice(&URL_SAFE_NO_PAD.decode(parts[0]).unwrap()).unwrap();
        let claims: Value =
            serde_json::from_slice(&URL_SAFE_NO_PAD.decode(parts[1]).unwrap()).unwrap();
        assert_eq!(header["typ"], "mcp-call+jwt");
        assert_eq!(header["alg"], "EdDSA");
        assert_eq!(header["kid"], "fixture");
        assert_eq!(claims["iss"], "https://issuer.example");
        assert_eq!(claims["aud"], MCP_CALL_AUDIENCE);
        assert_eq!(claims["sub"], account_id.to_string());
        assert_eq!(claims["accountId"], account_id.to_string());
        assert_eq!(claims["jti"], call_id.to_string());
        assert_eq!(claims["grantId"], grant_id.to_string());
        assert_eq!(claims["runtimeId"], "runtime-1");
        assert_eq!(claims["tool"], "workspace_list");
        assert_eq!(claims["access"], "read");
        assert_eq!(claims["canWrite"], false);
        assert_eq!(
            claims["exp"].as_i64().unwrap() - claims["iat"].as_i64().unwrap(),
            120
        );
        let jwks = service.jwks();
        let public: [u8; 32] = URL_SAFE_NO_PAD
            .decode(&jwks.keys[0].x)
            .unwrap()
            .try_into()
            .unwrap();
        let signature: [u8; 64] = URL_SAFE_NO_PAD
            .decode(parts[2])
            .unwrap()
            .try_into()
            .unwrap();
        VerifyingKey::from_bytes(&public)
            .unwrap()
            .verify(
                format!("{}.{}", parts[0], parts[1]).as_bytes(),
                &Signature::from_bytes(&signature),
            )
            .unwrap();
        // A call grant cannot be used as a normal Cloud access token.
        assert!(service.verify(&token).is_err());
        let normal = service
            .issue(
                account_id,
                Uuid::now_v7(),
                "runtime-1",
                ClientKind::Runtime,
                Utc::now(),
            )
            .await
            .unwrap();
        assert!(service.verify(&normal).is_ok());
    }

    #[tokio::test]
    async fn malformed_call_identities_are_not_signed() {
        let service = service();
        let mut missing = input();
        missing.call_id = Uuid::nil();
        assert!(service.issue_mcp_call_grant(missing).await.is_err());
        let mut invalid = input();
        invalid.tool = "tool\nname";
        assert!(service.issue_mcp_call_grant(invalid).await.is_err());
        let mut empty = input();
        empty.runtime_id = " ";
        assert!(service.issue_mcp_call_grant(empty).await.is_err());
        let mut execute = input();
        execute.access = McpToolAccess::Execute;
        let token = service.issue_mcp_call_grant(execute).await.unwrap();
        let claims: Value = serde_json::from_slice(
            &URL_SAFE_NO_PAD
                .decode(token.split('.').nth(1).unwrap())
                .unwrap(),
        )
        .unwrap();
        assert_eq!(claims["access"], "execute");
    }
}
