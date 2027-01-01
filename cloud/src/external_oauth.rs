//! OAuth authorization server for external agents (ChatGPT). It only decides
//! who may call; tools, files and permissions stay with the Host. Off unless
//! the operator turns it on.
mod authorize;
mod federation;
mod pages;
mod policy;
mod store;
mod store_clients;
mod store_flow;
mod store_tokens;
mod token;
mod verify;

#[cfg(test)]
mod tests;

pub(crate) use store::{add_client, OAuthStore, CLEANUP};
pub(crate) use verify::{Denied, ExternalCall};

use crate::{auth::TokenService, mcp_relay::McpRelay, oauth::OAuthProviderRegistry};
use axum::{
    extract::State,
    routing::{get, post},
    Json, Router,
};
use serde_json::{json, Value};
use std::{
    sync::{Arc, Weak},
    time::Duration,
};
use uuid::Uuid;

const REVOCATION_POLL: Duration = Duration::from_secs(5);

/// What the operator configured. Its presence turns the feature on.
#[derive(Clone)]
pub(crate) struct ExternalSettings {
    /// Identity providers the consent page offers besides local login. They
    /// need their own redirect URI, so they are configured separately.
    pub(crate) providers: OAuthProviderRegistry,
    pub(crate) google: bool,
    pub(crate) github: bool,
}

/// Tells a Host that a grant ended. True once the Host confirmed it; until
/// then the grant is offered again. Every call is refused in the meantime.
pub(crate) trait RevocationSink: Send + Sync {
    fn revoke_grant(&self, account: Uuid, runtime: &str, grant: Uuid) -> bool;
}

impl RevocationSink for McpRelay {
    fn revoke_grant(&self, account: Uuid, runtime: &str, grant: Uuid) -> bool {
        self.revoke(account, runtime, grant)
    }
}

#[derive(Clone)]
pub(crate) struct ExternalOAuth(Arc<Inner>);

struct Inner {
    store: Arc<dyn OAuthStore>,
    tokens: TokenService,
    settings: ExternalSettings,
    limits: verify::CallLimits,
    relay: McpRelay,
}

impl ExternalOAuth {
    pub(crate) fn new(
        store: Arc<dyn OAuthStore>,
        tokens: TokenService,
        settings: ExternalSettings,
        relay: McpRelay,
    ) -> Self {
        Self(Arc::new(Inner {
            store,
            tokens,
            settings,
            limits: verify::CallLimits::default(),
            relay,
        }))
    }

    fn store(&self) -> &dyn OAuthStore {
        self.0.store.as_ref()
    }
    pub(crate) fn relay(&self) -> &McpRelay {
        &self.0.relay
    }
    pub(crate) fn tokens(&self) -> &TokenService {
        &self.0.tokens
    }
    fn settings(&self) -> &ExternalSettings {
        &self.0.settings
    }
    pub(crate) fn issuer(&self) -> &str {
        self.0.tokens.issuer()
    }
    /// The only resource a token can be for.
    pub(crate) fn resource(&self) -> String {
        format!("{}/mcp", self.issuer())
    }

    /// Starts the revocation sender and returns what the router mounts.
    pub(crate) fn start(
        store: Arc<dyn OAuthStore>,
        tokens: TokenService,
        settings: Option<ExternalSettings>,
        relay: &McpRelay,
    ) -> Option<Self> {
        let server = Self::new(store, tokens, settings?, relay.clone());
        server.spawn_revocations(Arc::new(relay.clone()));
        Some(server)
    }

    pub(crate) fn router(&self) -> Router {
        Router::new()
            .route(
                "/.well-known/oauth-protected-resource",
                get(protected_resource),
            )
            .route(
                "/.well-known/oauth-protected-resource/mcp",
                get(protected_resource),
            )
            .route(
                "/.well-known/oauth-authorization-server",
                get(authorization_server),
            )
            .route("/oauth/authorize", get(authorize::authorize))
            .route("/oauth/consent", post(authorize::consent))
            .route("/oauth/callback", get(federation::callback))
            .route("/oauth/token", post(token::token))
            .route("/oauth/revoke", post(token::revoke))
            .with_state(self.clone())
            // Mounted here, so the endpoint exists only with the feature.
            .merge(crate::mcp_public::router(self.clone()))
    }

    /// Revocations reach the database from the consent page, the CLI and Web
    /// Admin, which may be another process. This is the one place they are sent.
    pub(crate) fn spawn_revocations(&self, sink: Arc<dyn RevocationSink>) {
        let owner: Weak<Inner> = Arc::downgrade(&self.0);
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(REVOCATION_POLL).await;
                let Some(inner) = owner.upgrade() else {
                    return;
                };
                if deliver_revocations(inner.store.as_ref(), sink.as_ref())
                    .await
                    .is_err()
                {
                    tracing::warn!("external grant revocations could not be read");
                }
            }
        });
    }
}

async fn deliver_revocations(
    store: &dyn OAuthStore,
    sink: &dyn RevocationSink,
) -> Result<(), sqlx::Error> {
    for grant in store.pending_revocations().await? {
        if let (Ok(account), Ok(id)) = (
            Uuid::parse_str(&grant.account_id),
            Uuid::parse_str(&grant.id),
        ) {
            if sink.revoke_grant(account, &grant.runtime_id, id) {
                store
                    .mark_notified(&grant.id, chrono::Utc::now().timestamp())
                    .await?;
            }
        }
    }
    Ok(())
}

async fn protected_resource(State(server): State<ExternalOAuth>) -> Json<Value> {
    Json(json!({
        "resource": server.resource(),
        "resource_name": "Alera",
        "authorization_servers": [server.issuer()],
        "scopes_supported": [policy::SCOPE_READ, policy::SCOPE_WRITE],
        "bearer_methods_supported": ["header"],
    }))
}

async fn authorization_server(State(server): State<ExternalOAuth>) -> Json<Value> {
    let issuer = server.issuer();
    Json(json!({
        "issuer": issuer,
        "authorization_endpoint": format!("{issuer}/oauth/authorize"),
        "token_endpoint": format!("{issuer}/oauth/token"),
        "revocation_endpoint": format!("{issuer}/oauth/revoke"),
        "response_types_supported": ["code"],
        "response_modes_supported": ["query"],
        "grant_types_supported": ["authorization_code", "refresh_token"],
        "code_challenge_methods_supported": ["S256"],
        "token_endpoint_auth_methods_supported": ["client_secret_post", "client_secret_basic"],
        "revocation_endpoint_auth_methods_supported": ["client_secret_post", "client_secret_basic"],
        "scopes_supported": [policy::SCOPE_READ, policy::SCOPE_WRITE, policy::SCOPE_OFFLINE],
        "authorization_response_iss_parameter_supported": true,
    }))
}
