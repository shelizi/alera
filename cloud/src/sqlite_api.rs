//! SQLite implementation of the private backend contract. HTTP policy
//! and route declarations live in private_api.
use crate::external_oauth::{ExternalOAuth, ExternalSettings};
use crate::{
    accounts::{service::AccountService, sqlite::SqliteAccounts},
    api_models::*,
    auth::{sqlite::SqliteAuth, AuthContext, TokenService},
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
    relay::{
        devices::{
            ChangeDeviceRequest, DeviceChallenge, DeviceChallenges, DeviceList, DeviceService,
        },
        grant::RelayGrantService,
        identity::DeviceIdentityService,
        sqlite_devices::SqliteDevices,
        sqlite_grant::SqliteGrant,
        sqlite_identity::SqliteIdentity,
    },
    sqlite_store::{issued_session_live, peer_access, SqliteStore},
};
#[cfg(test)]
use crate::{
    auth::RelayGrantInput, mobile_relay::Role, private_admission, private_api::validate_relay_base,
    relay::grant::relay_url,
};
use async_trait::async_trait;
use axum::{http::HeaderMap, Router};
#[cfg(test)]
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use chrono::Utc;
#[cfg(test)]
use serde_json::json;
use serde_json::Value;
use std::sync::Arc;
use url::Url;
#[cfg(test)]
use uuid::Uuid;
#[path = "sqlite_configuration.rs"]
mod configuration;
use configuration::SqliteConfiguration;

/// A session-bound authorizer, specific to the private API. A correctly
/// signed but unrecorded grant is not enough to connect.
#[derive(Clone)]
struct PrivateAuthorizer(SqliteStore);
#[async_trait]
impl RuntimeAuthorizer for PrivateAuthorizer {
    async fn authorize(&self, _identity: &RuntimeIdentity) -> Result<Option<McpAccess>, ()> {
        Ok(None)
    }
    async fn authorize_peer(&self, identity: &PeerIdentity) -> Result<Option<McpAccess>, ()> {
        let mut tx = self.0.pool().begin().await.map_err(|_| ())?;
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
    async fn record_connection(&self, identity: &PeerIdentity, client_ip: Option<&str>) {
        let (kind, id) = match identity.role {
            crate::mobile_relay::Role::Runtime => ("runtime", identity.runtime.as_str()),
            crate::mobile_relay::Role::Host => ("runtime", identity.client.as_str()),
            crate::mobile_relay::Role::Mobile => ("mobile", identity.client.as_str()),
        };
        record_device_seen(&self.0, &identity.account.to_string(), kind, id, client_ip).await;
    }
}

async fn record_device_seen(
    store: &SqliteStore,
    account_id: &str,
    kind: &str,
    device_id: &str,
    client_ip: Option<&str>,
) {
    let result = sqlx::query(
        "UPDATE relay_devices SET last_ip=COALESCE(?,last_ip),last_connected_at=? WHERE account_id=? AND kind=? AND id=? AND revoked_at IS NULL",
    )
    .bind(client_ip)
    .bind(Utc::now().timestamp())
    .bind(account_id)
    .bind(kind)
    .bind(device_id)
    .execute(store.pool())
    .await;
    if result.is_err() {
        tracing::warn!("failed to record device connection metadata");
    }
}

struct SqliteBackend {
    store: SqliteStore,
    auth: SqliteAuth,
    tokens: TokenService,
    relay: McpRelay,
    relay_base: Url,
    challenges: DeviceChallenges,
}
impl SqliteBackend {
    fn device_service(&self) -> DeviceService<'_, SqliteDevices<'_>> {
        DeviceService {
            repository: SqliteDevices(&self.store),
            relay: &self.relay,
            challenges: &self.challenges,
        }
    }
}
#[async_trait]
impl PrivateBackend for SqliteBackend {
    fn driver(&self) -> DatabaseDriver {
        DatabaseDriver::Sqlite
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
    async fn local_login(
        &self,
        request: LocalLoginRequest,
        client_ip: Option<&str>,
    ) -> Result<TokenEnvelope, ApiError> {
        let envelope = self
            .auth
            .local_login(
                &request.login,
                request.password,
                request.client_id,
                request.client_kind,
                &request.device_name,
            )
            .await?;
        record_device_seen(
            &self.store,
            &envelope.account.id.to_string(),
            &envelope.client.kind,
            &envelope.client.id,
            client_ip,
        )
        .await;
        Ok(envelope)
    }
    async fn exchange(
        &self,
        request: ExchangeAuthRequest,
        client_ip: Option<&str>,
    ) -> Result<TokenEnvelope, ApiError> {
        let envelope = self.auth.exchange(request).await?;
        record_device_seen(
            &self.store,
            &envelope.account.id.to_string(),
            &envelope.client.kind,
            &envelope.client.id,
            client_ip,
        )
        .await;
        Ok(envelope)
    }
    async fn refresh(
        &self,
        request: RefreshRequest,
        client_ip: Option<&str>,
    ) -> Result<TokenEnvelope, ApiError> {
        let envelope = self.auth.rotate(&request.refresh_token).await?;
        record_device_seen(
            &self.store,
            &envelope.account.id.to_string(),
            &envelope.client.kind,
            &envelope.client.id,
            client_ip,
        )
        .await;
        Ok(envelope)
    }
    async fn revoke(&self, request: RefreshRequest) -> Result<(), ApiError> {
        self.auth.revoke_refresh(&request.refresh_token).await
    }
    async fn admin_accounts(
        &self,
        auth: &AuthContext,
    ) -> Result<crate::account_admin::AdminAccountList, ApiError> {
        crate::account_admin::list(&self.store, auth).await
    }
    async fn admin_change(
        &self,
        auth: &AuthContext,
        request: crate::account_admin::ChangeAccountRequest,
    ) -> Result<(), ApiError> {
        crate::account_admin::change(&self.store, auth, request).await
    }
    async fn account(&self, auth: &AuthContext) -> Result<AccountDetail, ApiError> {
        AccountService(SqliteAccounts(&self.store))
            .detail(auth)
            .await
    }
    async fn register_identity(
        &self,
        auth: &AuthContext,
        request: RegisterRelayIdentityRequest,
        client_ip: Option<&str>,
    ) -> Result<RelayIdentityResponse, ApiError> {
        let response = DeviceIdentityService(SqliteIdentity {
            store: &self.store,
            relay: &self.relay,
        })
        .register(auth, request)
        .await?;
        record_device_seen(
            &self.store,
            &auth.account_id.to_string(),
            auth.client_kind.as_str(),
            &auth.client_id,
            client_ip,
        )
        .await;
        Ok(response)
    }
    async fn grant(
        &self,
        auth: &AuthContext,
        request: RelayGrantRequest,
        client_ip: Option<&str>,
    ) -> Result<RelayGrantResponse, ApiError> {
        let response = RelayGrantService {
            repository: SqliteGrant(&self.store),
            tokens: &self.tokens,
            base: &self.relay_base,
            challenges: Some(&self.challenges),
        }
        .issue(auth, request)
        .await?;
        record_device_seen(
            &self.store,
            &auth.account_id.to_string(),
            auth.client_kind.as_str(),
            &auth.client_id,
            client_ip,
        )
        .await;
        Ok(response)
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
    async fn relay_challenge(&self, auth: &AuthContext) -> Result<DeviceChallenge, ApiError> {
        self.device_service().relay_challenge(auth).await
    }
    async fn change_device(
        &self,
        auth: &AuthContext,
        request: ChangeDeviceRequest,
    ) -> Result<(), ApiError> {
        self.device_service().change(auth, request).await
    }
    async fn discover(&self, auth: &AuthContext) -> Result<RuntimeDiscoveryResponse, ApiError> {
        DeviceIdentityService(SqliteIdentity {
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
        client_ip: Option<&str>,
    ) -> Result<MobileEnrollmentTokenResponse, ApiError> {
        let response = self.auth.redeem_enrollment(request).await?;
        record_device_seen(
            &self.store,
            &response.tokens.account.id.to_string(),
            &response.tokens.client.kind,
            &response.tokens.client.id,
            client_ip,
        )
        .await;
        Ok(response)
    }
    async fn require_approved(&self, auth: &AuthContext) -> Result<(), ApiError> {
        self.device_service().require_approved(auth).await
    }
    async fn configuration_head(
        &self,
        kind: ConfigurationKind,
        auth: &AuthContext,
    ) -> Result<Value, ApiError> {
        ConfigurationService(SqliteConfiguration(&self.store, kind))
            .head(auth)
            .await
    }
    async fn configuration_history(
        &self,
        kind: ConfigurationKind,
        auth: &AuthContext,
    ) -> Result<Value, ApiError> {
        ConfigurationService(SqliteConfiguration(&self.store, kind))
            .history(auth)
            .await
    }
    async fn configuration_revision(
        &self,
        kind: ConfigurationKind,
        auth: &AuthContext,
        request: i64,
    ) -> Result<Value, ApiError> {
        ConfigurationService(SqliteConfiguration(&self.store, kind))
            .revision(auth, request)
            .await
    }
    async fn configuration_publish(
        &self,
        kind: ConfigurationKind,
        auth: &AuthContext,
        request: PublishConfiguration,
    ) -> Result<Value, ApiError> {
        ConfigurationService(SqliteConfiguration(&self.store, kind))
            .publish(auth, request)
            .await
    }
}

pub(crate) fn router(
    store: SqliteStore,
    tokens: TokenService,
    oauth: OAuthProviderRegistry,
    relay_base: Url,
    trust_local_proxy: bool,
    monitor: RelayMonitor,
    external: Option<ExternalSettings>,
) -> anyhow::Result<Router> {
    router_with_limits(
        store,
        tokens,
        oauth,
        relay_base,
        PrivateAdmission::new().trust_local_proxy(trust_local_proxy),
        monitor,
        external,
    )
}

fn router_with_limits(
    store: SqliteStore,
    tokens: TokenService,
    oauth: OAuthProviderRegistry,
    relay_base: Url,
    admission: PrivateAdmission,
    monitor: RelayMonitor,
    external: Option<ExternalSettings>,
) -> anyhow::Result<Router> {
    let relay = McpRelay::new(tokens.clone());
    let backend = Arc::new(SqliteBackend {
        auth: SqliteAuth::new(store.clone(), tokens.clone(), oauth),
        store: store.clone(),
        tokens: tokens.clone(),
        relay: relay.clone(),
        relay_base: relay_base.clone(),
        challenges: DeviceChallenges::default(),
    });
    let external = ExternalOAuth::start(Arc::new(store.clone()), tokens.clone(), external, &relay);
    private_api::router(
        backend,
        tokens,
        relay,
        &relay_base,
        Arc::new(PrivateAuthorizer(store)),
        admission,
        monitor,
        external,
    )
}
#[cfg(test)]
#[path = "sqlite_api_tests.rs"]
mod tests;
