//! PostgreSQL implementation of the private backend contract. HTTP policy
//! and route declarations live in private_api.
use crate::{
    accounts::{private_postgres::PrivatePostgresAccounts, service::AccountService},
    api_models::*,
    auth::{private_postgres::PrivatePostgresAuth, AuthContext, TokenService},
    configuration::{
        service::{ConfigurationKind, ConfigurationService},
        PublishConfiguration,
    },
    database::DatabaseDriver,
    error::ApiError,
    mcp_relay::{McpAccess, McpRelay, RuntimeIdentity},
    mcp_websocket::{RelayMonitor, RuntimeAuthorizer},
    mobile_relay::PeerIdentity,
    oauth::OAuthProviderRegistry,
    private_admission::PrivateAdmission,
    private_api::{self, LocalLoginRequest, PrivateBackend},
    private_postgres_store::{issued_session_live, peer_access, PrivatePostgresStore},
    relay::{
        devices::{
            ChangeDeviceRequest, DeviceChallenge, DeviceChallenges, DeviceList, DeviceService,
        },
        grant::RelayGrantService,
        identity::DeviceIdentityService,
        private_postgres_devices::PrivatePostgresDevices,
        private_postgres_grant::PrivatePostgresGrant,
        private_postgres_identity::PrivatePostgresIdentity,
    },
};
use async_trait::async_trait;
use axum::{http::HeaderMap, Router};
use chrono::Utc;
use serde_json::Value;
use std::sync::Arc;
use url::Url;
#[path = "private_postgres_configuration.rs"]
mod configuration;
use configuration::PrivatePostgresConfiguration;

/// A session-bound authorizer, specific to the private API. A correctly
/// signed but unrecorded grant is not enough to connect.
#[derive(Clone)]
struct PrivatePostgresAuthorizer(PrivatePostgresStore);
#[async_trait]
impl RuntimeAuthorizer for PrivatePostgresAuthorizer {
    async fn authorize(&self, _identity: &RuntimeIdentity) -> Result<Option<McpAccess>, ()> {
        Ok(None)
    }
    async fn authorize_peer(&self, identity: &PeerIdentity) -> Result<Option<McpAccess>, ()> {
        let mut tx = self.0.read().await.map_err(|_| ())?;
        let now = Utc::now().timestamp();
        if !issued_session_live(&mut tx, identity, now)
            .await
            .map_err(|_| ())?
        {
            return Ok(None);
        }
        let policy = peer_access(&mut tx, identity).await.map_err(|_| ())?;
        tx.commit().await.map_err(|_| ())?;
        Ok(policy)
    }
    async fn admit_lease(&self, identity: &PeerIdentity, policy: McpAccess) -> Result<bool, ()> {
        self.0
            .consume_issued(identity, policy)
            .await
            .map_err(|_| ())
    }
}

struct PrivatePostgresBackend {
    store: PrivatePostgresStore,
    auth: PrivatePostgresAuth,
    tokens: TokenService,
    relay: McpRelay,
    relay_base: Url,
    challenges: DeviceChallenges,
}
impl PrivatePostgresBackend {
    fn device_service(&self) -> DeviceService<'_, PrivatePostgresDevices<'_>> {
        DeviceService {
            repository: PrivatePostgresDevices(&self.store),
            relay: &self.relay,
            challenges: &self.challenges,
        }
    }
}
#[async_trait]
impl PrivateBackend for PrivatePostgresBackend {
    fn driver(&self) -> DatabaseDriver {
        DatabaseDriver::Postgres
    }
    async fn authenticate(
        &self,
        headers: &HeaderMap,
        scope: &str,
    ) -> Result<AuthContext, ApiError> {
        self.auth.authenticate(headers, scope).await
    }
    async fn transaction(
        &self,
        request: CreateAuthTransactionRequest,
    ) -> Result<AuthTransactionResponse, ApiError> {
        self.auth.create_transaction(request).await
    }
    async fn local_login(&self, request: LocalLoginRequest) -> Result<TokenEnvelope, ApiError> {
        self.auth
            .local_login(
                &request.login,
                request.password,
                request.client_id,
                request.client_kind,
                &request.device_name,
            )
            .await
    }
    async fn exchange(&self, request: ExchangeAuthRequest) -> Result<TokenEnvelope, ApiError> {
        self.auth.exchange(request).await
    }
    async fn refresh(&self, request: RefreshRequest) -> Result<TokenEnvelope, ApiError> {
        self.auth.rotate(&request.refresh_token).await
    }
    async fn revoke(&self, request: RefreshRequest) -> Result<(), ApiError> {
        self.auth.revoke_refresh(&request.refresh_token).await
    }
    async fn account(&self, auth: &AuthContext) -> Result<AccountDetail, ApiError> {
        AccountService(PrivatePostgresAccounts(&self.store))
            .detail(auth)
            .await
    }
    async fn register_identity(
        &self,
        auth: &AuthContext,
        request: RegisterRelayIdentityRequest,
    ) -> Result<RelayIdentityResponse, ApiError> {
        DeviceIdentityService(PrivatePostgresIdentity {
            store: &self.store,
            relay: &self.relay,
        })
        .register(auth, request)
        .await
    }
    async fn grant(
        &self,
        auth: &AuthContext,
        request: RelayGrantRequest,
    ) -> Result<RelayGrantResponse, ApiError> {
        RelayGrantService {
            repository: PrivatePostgresGrant(&self.store),
            tokens: &self.tokens,
            base: &self.relay_base,
        }
        .issue(auth, request)
        .await
    }
    async fn devices(&self, auth: &AuthContext) -> Result<DeviceList, ApiError> {
        self.device_service().list(auth).await
    }
    async fn peer_hosts(&self, auth: &AuthContext) -> Result<PeerHostsResponse, ApiError> {
        self.device_service().peer_hosts(auth).await
    }
    async fn device_challenge(&self, auth: &AuthContext) -> Result<DeviceChallenge, ApiError> {
        self.device_service().challenge(auth).await
    }
    async fn change_device(
        &self,
        auth: &AuthContext,
        request: ChangeDeviceRequest,
    ) -> Result<(), ApiError> {
        self.device_service().change(auth, request).await
    }
    async fn discover(&self, auth: &AuthContext) -> Result<RuntimeDiscoveryResponse, ApiError> {
        DeviceIdentityService(PrivatePostgresIdentity {
            store: &self.store,
            relay: &self.relay,
        })
        .discover(auth)
        .await
    }
    async fn create_enrollment(
        &self,
        auth: &AuthContext,
        request: CreateEnrollmentRequest,
    ) -> Result<EnrollmentResponse, ApiError> {
        self.auth.create_enrollment(auth, request).await
    }
    async fn redeem_enrollment(
        &self,
        request: RedeemEnrollmentRequest,
    ) -> Result<MobileEnrollmentTokenResponse, ApiError> {
        self.auth.redeem_enrollment(request).await
    }
    async fn require_approved(&self, auth: &AuthContext) -> Result<(), ApiError> {
        self.device_service().require_approved(auth).await
    }
    async fn configuration_head(
        &self,
        kind: ConfigurationKind,
        auth: &AuthContext,
    ) -> Result<Value, ApiError> {
        ConfigurationService(PrivatePostgresConfiguration(&self.store, kind))
            .head(auth)
            .await
    }
    async fn configuration_history(
        &self,
        kind: ConfigurationKind,
        auth: &AuthContext,
    ) -> Result<Value, ApiError> {
        ConfigurationService(PrivatePostgresConfiguration(&self.store, kind))
            .history(auth)
            .await
    }
    async fn configuration_revision(
        &self,
        kind: ConfigurationKind,
        auth: &AuthContext,
        request: i64,
    ) -> Result<Value, ApiError> {
        ConfigurationService(PrivatePostgresConfiguration(&self.store, kind))
            .revision(auth, request)
            .await
    }
    async fn configuration_publish(
        &self,
        kind: ConfigurationKind,
        auth: &AuthContext,
        request: PublishConfiguration,
    ) -> Result<Value, ApiError> {
        ConfigurationService(PrivatePostgresConfiguration(&self.store, kind))
            .publish(auth, request)
            .await
    }
}

pub(crate) fn router(
    store: PrivatePostgresStore,
    tokens: TokenService,
    oauth: OAuthProviderRegistry,
    relay_base: Url,
    trust_local_proxy: bool,
    monitor: RelayMonitor,
) -> anyhow::Result<Router> {
    router_with_limits(
        store,
        tokens,
        oauth,
        relay_base,
        PrivateAdmission::new().trust_local_proxy(trust_local_proxy),
        monitor,
    )
}

fn router_with_limits(
    store: PrivatePostgresStore,
    tokens: TokenService,
    oauth: OAuthProviderRegistry,
    relay_base: Url,
    admission: PrivateAdmission,
    monitor: RelayMonitor,
) -> anyhow::Result<Router> {
    let relay = McpRelay::new(tokens.clone());
    let backend = Arc::new(PrivatePostgresBackend {
        auth: PrivatePostgresAuth::new(store.clone(), tokens.clone(), oauth),
        store: store.clone(),
        tokens: tokens.clone(),
        relay: relay.clone(),
        relay_base: relay_base.clone(),
        challenges: DeviceChallenges::default(),
    });
    private_api::router(
        backend,
        tokens,
        relay,
        &relay_base,
        Arc::new(PrivatePostgresAuthorizer(store)),
        admission,
        monitor,
    )
}

#[cfg(test)]
#[path = "private_postgres_api_tests.rs"]
mod tests;
