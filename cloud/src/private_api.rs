//! Private HTTP and WebSocket boundary, independent of database storage.
//! The backend MUST enforce private policy; hosted handlers are not adapters.
use crate::{
    account_admin::{AdminAccountList, ChangeAccountRequest},
    api_models::*,
    auth::{AuthContext, TokenService},
    configuration::{service::ConfigurationKind, PublishConfiguration},
    database::DatabaseDriver,
    error::ApiError,
    external_oauth::ExternalOAuth,
    mcp_relay::McpRelay,
    mcp_websocket::{self, RelayMonitor, RuntimeAuthorizer},
    private_admission::{self, PrivateAdmission},
    relay::{
        devices::{ChangeDeviceRequest, DeviceChallenge, DeviceList},
        grant::valid_runtime,
    },
    signing::JsonWebKeySet,
};
use async_trait::async_trait;
use axum::{
    extract::{DefaultBodyLimit, Path, Request, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    middleware::{self, Next},
    response::Response,
    routing::{get, post},
    Json, Router,
};
use serde_json::{json, Value};
use std::sync::Arc;
use url::{Host, Url};

// Password remains an ephemeral request value; deliberately no Debug.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct LocalLoginRequest {
    pub login: String,
    pub password: String,
    pub client_id: String,
    pub client_kind: ClientKind,
    pub device_name: String,
}

#[async_trait]
pub(crate) trait PrivateBackend: Send + Sync {
    fn driver(&self) -> DatabaseDriver;
    async fn authenticate(&self, headers: &HeaderMap, scope: &str)
        -> Result<AuthContext, ApiError>;
    async fn transaction(
        &self,
        request: CreateAuthTransactionRequest,
    ) -> Result<AuthTransactionResponse, ApiError>;
    async fn local_login(
        &self,
        request: LocalLoginRequest,
        client_ip: Option<&str>,
    ) -> Result<TokenEnvelope, ApiError>;
    async fn exchange(
        &self,
        request: ExchangeAuthRequest,
        client_ip: Option<&str>,
    ) -> Result<TokenEnvelope, ApiError>;
    async fn refresh(
        &self,
        request: RefreshRequest,
        client_ip: Option<&str>,
    ) -> Result<TokenEnvelope, ApiError>;
    async fn revoke(&self, request: RefreshRequest) -> Result<(), ApiError>;
    async fn account(&self, auth: &AuthContext) -> Result<AccountDetail, ApiError>;
    async fn admin_accounts(&self, auth: &AuthContext) -> Result<AdminAccountList, ApiError>;
    async fn admin_change(
        &self,
        auth: &AuthContext,
        request: ChangeAccountRequest,
    ) -> Result<(), ApiError>;
    async fn register_identity(
        &self,
        auth: &AuthContext,
        request: RegisterRelayIdentityRequest,
        client_ip: Option<&str>,
    ) -> Result<RelayIdentityResponse, ApiError>;
    async fn grant(
        &self,
        auth: &AuthContext,
        request: RelayGrantRequest,
        client_ip: Option<&str>,
    ) -> Result<RelayGrantResponse, ApiError>;
    async fn devices(&self, auth: &AuthContext) -> Result<DeviceList, ApiError>;
    async fn peer_hosts(&self, auth: &AuthContext) -> Result<PeerHostsResponse, ApiError>;
    async fn device_challenge(&self, auth: &AuthContext) -> Result<DeviceChallenge, ApiError>;
    async fn relay_challenge(&self, auth: &AuthContext) -> Result<DeviceChallenge, ApiError>;
    async fn change_device(
        &self,
        auth: &AuthContext,
        request: ChangeDeviceRequest,
    ) -> Result<(), ApiError>;
    async fn discover(&self, auth: &AuthContext) -> Result<RuntimeDiscoveryResponse, ApiError>;
    async fn create_enrollment(
        &self,
        auth: &AuthContext,
        request: CreateEnrollmentRequest,
    ) -> Result<EnrollmentResponse, ApiError>;
    async fn redeem_enrollment(
        &self,
        request: RedeemEnrollmentRequest,
        client_ip: Option<&str>,
    ) -> Result<MobileEnrollmentTokenResponse, ApiError>;
    /// Refuses a session whose device the owner has not approved.
    async fn require_approved(&self, auth: &AuthContext) -> Result<(), ApiError>;
    async fn configuration_head(
        &self,
        kind: ConfigurationKind,
        auth: &AuthContext,
    ) -> Result<Value, ApiError>;
    async fn configuration_history(
        &self,
        kind: ConfigurationKind,
        auth: &AuthContext,
    ) -> Result<Value, ApiError>;
    async fn configuration_revision(
        &self,
        kind: ConfigurationKind,
        auth: &AuthContext,
        request: i64,
    ) -> Result<Value, ApiError>;
    async fn configuration_publish(
        &self,
        kind: ConfigurationKind,
        auth: &AuthContext,
        request: PublishConfiguration,
    ) -> Result<Value, ApiError>;
}
#[derive(Clone)]
struct ApiState {
    backend: Arc<dyn PrivateBackend>,
    tokens: TokenService,
}

/// Admission, cache policy, request parsing and WebSocket routes are shared.
/// A backend cannot add hosted-only routes to this boundary.
#[allow(clippy::too_many_arguments)] // One value per shared boundary part.
pub(crate) fn router(
    backend: Arc<dyn PrivateBackend>,
    tokens: TokenService,
    relay: McpRelay,
    relay_base: &Url,
    authorizer: Arc<dyn RuntimeAuthorizer>,
    admission: PrivateAdmission,
    monitor: RelayMonitor,
    external: Option<ExternalOAuth>,
) -> anyhow::Result<Router> {
    validate_relay_base(relay_base)?;
    let recognized = tokens.clone();
    let state = ApiState { backend, tokens };
    let mut app = Router::new()
        .route("/health", get(health))
        .route("/.well-known/jwks.json", get(jwks))
        .route("/v1/auth/transactions", post(transaction))
        .route("/v1/auth/exchange", post(exchange))
        .route("/v1/auth/local/login", post(local_login))
        .route("/v1/auth/refresh", post(refresh))
        .route("/v1/auth/revoke", post(revoke))
        .route("/v1/account", get(account))
        .route("/v1/account/admin/accounts", get(admin_accounts))
        .route("/v1/account/admin/change", post(admin_change))
        .merge(configuration_routes(
            "/v1/configuration",
            ConfigurationKind::Settings,
        ))
        .merge(configuration_routes(
            "/v1/configuration/bots",
            ConfigurationKind::Bots,
        ))
        .route("/v1/devices", get(devices))
        .route("/v1/devices/challenge", post(device_challenge))
        .route("/v1/devices/change", post(change_device))
        .route("/v1/runtime/peers", get(peer_hosts))
        .route("/v1/relay/identity", post(register_identity))
        .route("/v1/relay/grants", post(grant))
        .route("/v1/relay/grants/challenge", post(relay_challenge))
        .route("/v1/mobile/runtimes", get(discover))
        .route("/v1/mobile/enrollments", post(create_enrollment))
        .route("/v1/mobile/enrollments/redeem", post(redeem_enrollment))
        .layer(DefaultBodyLimit::max(
            private_admission::CONFIGURATION_BODY_LIMIT,
        ))
        .with_state(state)
        .merge(mcp_websocket::router_with_monitor(
            relay, authorizer, monitor,
        ));
    // Without configuration none of the OAuth routes exist.
    if let Some(external) = external {
        app = app.merge(external.router());
    }
    Ok(app
        .route_layer(middleware::from_fn_with_state(
            admission.recognize(recognized),
            private_admission::admit,
        ))
        .layer(middleware::from_fn(no_store)))
}

async fn no_store(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}
pub(crate) fn validate_relay_base(url: &Url) -> anyhow::Result<()> {
    let loopback = match url.host() {
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        Some(Host::Domain(host)) => host == "localhost",
        None => false,
    };
    anyhow::ensure!(
        url.host().is_some()
            && (url.scheme() == "wss" || (url.scheme() == "ws" && loopback))
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none()
            && url.path().trim_end_matches('/') == "/v1/relay",
        "relay base must be wss://host/v1/relay (ws only on loopback)"
    );
    Ok(())
}

async fn health(State(s): State<ApiState>) -> Json<Value> {
    Json(json!({"status":"ok","storage":s.backend.driver().as_str()}))
}
async fn jwks(State(s): State<ApiState>) -> Json<JsonWebKeySet> {
    Json(s.tokens.jwks())
}

async fn transaction(
    State(s): State<ApiState>,
    Json(request): Json<CreateAuthTransactionRequest>,
) -> Result<Json<AuthTransactionResponse>, ApiError> {
    if request.client_kind == ClientKind::Runtime && !valid_runtime(&request.client_id) {
        return Err(ApiError::bad_request(
            "invalid_runtime_id",
            "The runtime ID is invalid.",
        ));
    }
    Ok(Json(s.backend.transaction(request).await?))
}

fn client_ip(extensions: &axum::http::Extensions) -> Option<String> {
    extensions
        .get::<private_admission::ClientIp>()
        .and_then(|value| value.0)
        .map(|ip| ip.to_string())
}

async fn local_login(
    State(s): State<ApiState>,
    extensions: axum::http::Extensions,
    Json(request): Json<LocalLoginRequest>,
) -> Result<Json<TokenEnvelope>, ApiError> {
    if request.client_kind == ClientKind::Runtime && !valid_runtime(&request.client_id) {
        return Err(ApiError::bad_request(
            "invalid_runtime_id",
            "The runtime ID is invalid.",
        ));
    }
    let ip = client_ip(&extensions);
    Ok(Json(s.backend.local_login(request, ip.as_deref()).await?))
}

async fn exchange(
    State(s): State<ApiState>,
    extensions: axum::http::Extensions,
    Json(request): Json<ExchangeAuthRequest>,
) -> Result<Json<TokenEnvelope>, ApiError> {
    let ip = client_ip(&extensions);
    Ok(Json(s.backend.exchange(request, ip.as_deref()).await?))
}

async fn refresh(
    State(s): State<ApiState>,
    extensions: axum::http::Extensions,
    Json(request): Json<RefreshRequest>,
) -> Result<Json<TokenEnvelope>, ApiError> {
    let ip = client_ip(&extensions);
    Ok(Json(s.backend.refresh(request, ip.as_deref()).await?))
}

async fn revoke(
    State(s): State<ApiState>,
    Json(request): Json<RefreshRequest>,
) -> Result<StatusCode, ApiError> {
    s.backend.revoke(request).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn account(
    State(s): State<ApiState>,
    headers: HeaderMap,
) -> Result<Json<AccountDetail>, ApiError> {
    let auth = s.backend.authenticate(&headers, "account:read").await?;
    Ok(Json(s.backend.account(&auth).await?))
}

/// Managing accounts needs more than a password: an approved device too.
async fn admin_access(s: &ApiState, headers: &HeaderMap) -> Result<AuthContext, ApiError> {
    let auth = s.backend.authenticate(headers, "account:read").await?;
    s.backend.require_approved(&auth).await?;
    Ok(auth)
}

async fn admin_accounts(
    State(s): State<ApiState>,
    headers: HeaderMap,
) -> Result<Json<AdminAccountList>, ApiError> {
    let auth = admin_access(&s, &headers).await?;
    Ok(Json(s.backend.admin_accounts(&auth).await?))
}

async fn admin_change(
    State(s): State<ApiState>,
    headers: HeaderMap,
    Json(request): Json<ChangeAccountRequest>,
) -> Result<StatusCode, ApiError> {
    let auth = admin_access(&s, &headers).await?;
    s.backend.admin_change(&auth, request).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn register_identity(
    State(s): State<ApiState>,
    extensions: axum::http::Extensions,
    headers: HeaderMap,
    Json(request): Json<RegisterRelayIdentityRequest>,
) -> Result<Json<RelayIdentityResponse>, ApiError> {
    let auth = s.backend.authenticate(&headers, "relay:identity").await?;
    let ip = client_ip(&extensions);
    Ok(Json(
        s.backend
            .register_identity(&auth, request, ip.as_deref())
            .await?,
    ))
}

async fn grant(
    State(s): State<ApiState>,
    extensions: axum::http::Extensions,
    headers: HeaderMap,
    Json(request): Json<RelayGrantRequest>,
) -> Result<Json<RelayGrantResponse>, ApiError> {
    let auth = s.backend.authenticate(&headers, "relay:grant").await?;
    let ip = client_ip(&extensions);
    Ok(Json(s.backend.grant(&auth, request, ip.as_deref()).await?))
}

async fn relay_challenge(
    State(s): State<ApiState>,
    headers: HeaderMap,
) -> Result<Json<DeviceChallenge>, ApiError> {
    let auth = s.backend.authenticate(&headers, "relay:grant").await?;
    Ok(Json(s.backend.relay_challenge(&auth).await?))
}

async fn devices(
    State(s): State<ApiState>,
    headers: HeaderMap,
) -> Result<Json<DeviceList>, ApiError> {
    let auth = s.backend.authenticate(&headers, "relay:identity").await?;
    Ok(Json(s.backend.devices(&auth).await?))
}

async fn peer_hosts(
    State(s): State<ApiState>,
    headers: HeaderMap,
) -> Result<Json<PeerHostsResponse>, ApiError> {
    let auth = s.backend.authenticate(&headers, "relay:identity").await?;
    Ok(Json(s.backend.peer_hosts(&auth).await?))
}

async fn device_challenge(
    State(s): State<ApiState>,
    headers: HeaderMap,
) -> Result<Json<DeviceChallenge>, ApiError> {
    let auth = s.backend.authenticate(&headers, "relay:identity").await?;
    Ok(Json(s.backend.device_challenge(&auth).await?))
}

async fn change_device(
    State(s): State<ApiState>,
    headers: HeaderMap,
    Json(request): Json<ChangeDeviceRequest>,
) -> Result<StatusCode, ApiError> {
    let auth = s.backend.authenticate(&headers, "relay:identity").await?;
    s.backend.change_device(&auth, request).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn discover(
    State(s): State<ApiState>,
    headers: HeaderMap,
) -> Result<Json<RuntimeDiscoveryResponse>, ApiError> {
    let auth = s.backend.authenticate(&headers, "runtime:discover").await?;
    Ok(Json(s.backend.discover(&auth).await?))
}

async fn create_enrollment(
    State(s): State<ApiState>,
    headers: HeaderMap,
    Json(request): Json<CreateEnrollmentRequest>,
) -> Result<Json<EnrollmentResponse>, ApiError> {
    let auth = s.backend.authenticate(&headers, "enrollment:write").await?;
    Ok(Json(s.backend.create_enrollment(&auth, request).await?))
}

async fn redeem_enrollment(
    State(s): State<ApiState>,
    extensions: axum::http::Extensions,
    Json(request): Json<RedeemEnrollmentRequest>,
) -> Result<Json<MobileEnrollmentTokenResponse>, ApiError> {
    let ip = client_ip(&extensions);
    Ok(Json(
        s.backend.redeem_enrollment(request, ip.as_deref()).await?,
    ))
}

/// Synchronized configuration holds commands and prompts the owner wrote, and
/// other devices apply it, so a password alone must not reach it.
async fn configuration_access(
    s: &ApiState,
    headers: &HeaderMap,
    scope: &'static str,
) -> Result<AuthContext, ApiError> {
    let auth = s.backend.authenticate(headers, scope).await?;
    s.backend.require_approved(&auth).await?;
    Ok(auth)
}

/// The same requests for each document, which the route decides.
fn configuration_routes(prefix: &str, kind: ConfigurationKind) -> Router<ApiState> {
    let head = move |State(s): State<ApiState>, headers: HeaderMap| async move {
        let auth = configuration_access(&s, &headers, "configuration:read").await?;
        Ok::<_, ApiError>(Json(s.backend.configuration_head(kind, &auth).await?))
    };
    let publish = move |State(s): State<ApiState>,
                        headers: HeaderMap,
                        Json(request): Json<PublishConfiguration>| async move {
        let auth = configuration_access(&s, &headers, "configuration:write").await?;
        let saved = s.backend.configuration_publish(kind, &auth, request);
        Ok::<_, ApiError>(Json(saved.await?))
    };
    let history = move |State(s): State<ApiState>, headers: HeaderMap| async move {
        let auth = configuration_access(&s, &headers, "configuration:read").await?;
        Ok::<_, ApiError>(Json(s.backend.configuration_history(kind, &auth).await?))
    };
    let revision = move |State(s): State<ApiState>,
                         headers: HeaderMap,
                         Path(revision): Path<i64>| async move {
        let auth = configuration_access(&s, &headers, "configuration:read").await?;
        let found = s.backend.configuration_revision(kind, &auth, revision);
        Ok::<_, ApiError>(Json(found.await?))
    };
    Router::new()
        .route(prefix, get(head).post(publish))
        .route(&format!("{prefix}/history"), get(history))
        .route(&format!("{prefix}/revisions/{{revision}}"), get(revision))
}
