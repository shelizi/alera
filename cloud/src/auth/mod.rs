mod access;
mod enrollment;
mod handlers;
mod mcp_access_tokens;
mod mcp_call_grants;
pub(crate) mod postgres_access;
pub(crate) mod postgres_enrollment;
pub(crate) mod private_postgres;
mod refresh;
mod sessions;
#[allow(dead_code)]
pub(crate) mod sqlite;
mod tokens;
mod transactions;
mod validation;

use axum::http::HeaderMap;
use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::{api_models::ClientKind, error::ApiError, state::AppState};

pub use handlers::{create_transaction, exchange, jwks, refresh, revoke};
pub(crate) use mcp_access_tokens::{McpAccessInput, MCP_ACCESS_TOKEN_SECONDS};
pub use mcp_call_grants::{
    McpCallGrantInput, McpToolAccess, MCP_CALL_AUDIENCE, MCP_CALL_GRANT_SECONDS,
};
pub use sessions::{create_session, revoke_family, rotate_session};
pub(crate) use tokens::PEER_ROLE;
pub use tokens::{AccessClaims, RelayGrantInput, TokenService};
pub use transactions::create_link_transaction;
pub(crate) use validation::{hash_secret, pkce_challenge, random_secret};

#[derive(Clone, Debug)]
pub struct AuthContext {
    pub account_id: Uuid,
    pub client_id: String,
    pub client_kind: ClientKind,
    pub family_id: Uuid,
    pub auth_time: DateTime<Utc>,
    pub scopes: Vec<String>,
}

impl AuthContext {
    pub fn require_scope(&self, scope: &str) -> Result<(), ApiError> {
        if self.scopes.iter().any(|value| value == scope) {
            Ok(())
        } else {
            Err(ApiError::forbidden(
                "insufficient_scope",
                "The session is not allowed to perform this action.",
            ))
        }
    }
}

pub async fn authenticate(
    headers: &HeaderMap,
    state: &AppState,
    scope: &str,
) -> Result<AuthContext, ApiError> {
    access::authenticate(
        &postgres_access::PostgresAccess(&state.pool),
        &state.tokens,
        headers,
        scope,
    )
    .await
}
