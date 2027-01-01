//! Access tokens of external agents. Their type and audience differ from the
//! account API tokens, so neither can be used in place of the other.
use chrono::Utc;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::TokenService;
use crate::error::ApiError;

pub(crate) const MCP_ACCESS_TOKEN_SECONDS: i64 = 15 * 60;
const TOKEN_TYPE: &str = "mcp-access+jwt";

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct McpAccessClaims {
    pub iss: String,
    pub sub: Uuid,
    pub aud: String,
    pub exp: i64,
    pub iat: i64,
    pub nbf: i64,
    pub jti: Uuid,
    pub grant_id: Uuid,
    pub client_id: String,
    pub runtime_id: String,
    pub scope: String,
}

pub(crate) struct McpAccessInput<'a> {
    pub account_id: Uuid,
    pub grant_id: Uuid,
    pub client_id: &'a str,
    pub runtime_id: &'a str,
    pub scope: &'a str,
    pub resource: &'a str,
}

impl TokenService {
    pub(crate) fn issuer(&self) -> &str {
        &self.issuer
    }

    pub(crate) async fn issue_mcp_access(
        &self,
        input: McpAccessInput<'_>,
    ) -> Result<String, ApiError> {
        let now = Utc::now().timestamp();
        let claims = McpAccessClaims {
            iss: self.issuer.clone(),
            sub: input.account_id,
            aud: input.resource.to_owned(),
            exp: now + MCP_ACCESS_TOKEN_SECONDS,
            iat: now,
            nbf: now - 5,
            jti: Uuid::now_v7(),
            grant_id: input.grant_id,
            client_id: input.client_id.to_owned(),
            runtime_id: input.runtime_id.to_owned(),
            scope: input.scope.to_owned(),
        };
        self.sign_jwt(TOKEN_TYPE, &claims).await
    }

    /// A valid signature is not enough: the caller still checks the grant.
    pub(crate) fn verify_mcp_access(&self, token: &str, resource: &str) -> Option<McpAccessClaims> {
        if token.len() > 4096 {
            return None;
        }
        let claims: McpAccessClaims = self.verify_signed_claims(token, TOKEN_TYPE).ok()?;
        let now = Utc::now().timestamp();
        let valid = claims.iss == self.issuer
            && claims.aud == resource
            && claims.exp > now
            && claims.exp.saturating_sub(claims.iat) <= MCP_ACCESS_TOKEN_SECONDS
            && claims.nbf <= now + 30
            && claims.iat <= now + 30
            && !claims.sub.is_nil()
            && !claims.grant_id.is_nil();
        valid.then_some(claims)
    }
}
