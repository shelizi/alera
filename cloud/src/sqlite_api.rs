//! Private SQLite cloud API. The hosted PostgreSQL router is unchanged.
//! Mount only with private configuration and TLS (loopback HTTP for tests).
#[cfg(test)]
use crate::mobile_relay::Role;
use crate::{
    api_models::{
        AccountDetail, AuthTransactionResponse, ClientKind, CreateAuthTransactionRequest,
        ExchangeAuthRequest, MobileDeviceSummary, QuotaSummary, RefreshRequest,
        RegisterRelayIdentityRequest, RelayGrantRequest, RelayGrantResponse, RelayIdentityResponse,
        RuntimeDiscoveryResponse, RuntimeRelaySummary, RuntimeSummary, TokenEnvelope,
    },
    auth::{
        sqlite::{account_summary, SqliteAuth},
        AuthContext, RelayGrantInput, TokenService,
    },
    error::ApiError,
    mcp_relay::{McpAccess, McpRelay, RuntimeIdentity},
    mcp_websocket::{self, RuntimeAuthorizer},
    mobile_relay::PeerIdentity,
    oauth::OAuthProviderRegistry,
    private_admission::{self, PrivateAdmission},
    signing::JsonWebKeySet,
    sqlite_store::{issued_session_live, peer_access, SqliteStore},
};
use async_trait::async_trait;
use axum::{
    extract::{DefaultBodyLimit, Request, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    middleware::{self, Next},
    response::Response,
    routing::{get, post},
    Json, Router,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use chrono::{DateTime, Utc};
use serde_json::json;
use sqlx::{FromRow, SqliteConnection};
use std::sync::Arc;
use url::{Host, Url};
#[cfg(test)]
use uuid::Uuid;

const MAX_ISSUED_GRANTS: i64 = 8192;
const MAX_DEVICES: i64 = 256;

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
}

#[derive(Clone)]
struct ApiState {
    store: SqliteStore,
    auth: SqliteAuth,
    tokens: TokenService,
    relay: McpRelay,
    relay_base: Url,
}

/// Build a separate private router. The URL is trusted operator configuration,
/// not derived from Host or forwarded headers. No hosted endpoint is changed.
pub(crate) fn router(
    store: SqliteStore,
    tokens: TokenService,
    oauth: OAuthProviderRegistry,
    relay_base: Url,
    trust_local_proxy: bool,
) -> anyhow::Result<Router> {
    router_with_limits(
        store,
        tokens,
        oauth,
        relay_base,
        PrivateAdmission::new().trust_local_proxy(trust_local_proxy),
        64,
    )
}

fn router_with_limits(
    store: SqliteStore,
    tokens: TokenService,
    oauth: OAuthProviderRegistry,
    relay_base: Url,
    admission: PrivateAdmission,
    socket_limit: usize,
) -> anyhow::Result<Router> {
    validate_relay_base(&relay_base)?;
    let relay = McpRelay::new(tokens.clone());
    let state = ApiState {
        auth: SqliteAuth::new(store.clone(), tokens.clone(), oauth),
        store: store.clone(),
        tokens,
        relay: relay.clone(),
        relay_base,
    };
    Ok(Router::new()
        .route("/health", get(health))
        .route("/.well-known/jwks.json", get(jwks))
        .route("/v1/auth/transactions", post(transaction))
        .route("/v1/auth/exchange", post(exchange))
        .route("/v1/auth/refresh", post(refresh))
        .route("/v1/auth/revoke", post(revoke))
        .route("/v1/account", get(account))
        .route("/v1/relay/identity", post(register_identity))
        .route("/v1/relay/grants", post(grant))
        .route("/v1/mobile/runtimes", get(discover))
        .route("/v1/mobile/enrollments", post(create_enrollment))
        .route("/v1/mobile/enrollments/redeem", post(redeem_enrollment))
        .layer(DefaultBodyLimit::max(64 * 1024))
        .with_state(state)
        .merge(mcp_websocket::router_with_limit(
            relay,
            Arc::new(PrivateAuthorizer(store)),
            socket_limit,
        ))
        .route_layer(middleware::from_fn_with_state(
            admission,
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
fn validate_relay_base(url: &Url) -> anyhow::Result<()> {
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
fn valid_runtime(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id != "."
        && id != ".."
        && id != "~mcp"
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.~".contains(&b))
}
fn relay_url(base: &Url, runtime: &str) -> Result<String, ApiError> {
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
fn unavailable() -> ApiError {
    ApiError::not_found(
        "runtime_unavailable",
        "The runtime is offline or has not enabled relay access.",
    )
}
fn invalid_session() -> ApiError {
    ApiError::unauthorized(
        "invalid_session",
        "The account session is invalid or revoked.",
    )
}
fn denied() -> ApiError {
    ApiError::forbidden(
        "relay_disabled",
        "Relay access requires an approved registered device.",
    )
}
fn date(value: i64) -> Result<DateTime<Utc>, ApiError> {
    DateTime::from_timestamp(value, 0)
        .ok_or_else(|| ApiError::internal(anyhow::anyhow!("invalid timestamp")))
}
/// Recheck the verified session inside the same database transaction as
/// protected reads/writes. Session, account and device cannot be swapped.
// Shared session check lives alongside the SQLite auth engine.
use crate::auth::sqlite::require_live;
async fn health() -> Json<serde_json::Value> {
    Json(json!({"status":"ok","storage":"sqlite"}))
}
async fn jwks(State(s): State<ApiState>) -> Json<JsonWebKeySet> {
    Json(s.tokens.jwks())
}
async fn transaction(
    State(s): State<ApiState>,
    Json(r): Json<CreateAuthTransactionRequest>,
) -> Result<Json<AuthTransactionResponse>, ApiError> {
    if r.client_kind == ClientKind::Runtime && !valid_runtime(&r.client_id) {
        return Err(ApiError::bad_request(
            "invalid_runtime_id",
            "The runtime ID is invalid.",
        ));
    }
    Ok(Json(s.auth.create_transaction(r).await?))
}
async fn exchange(
    State(s): State<ApiState>,
    Json(r): Json<ExchangeAuthRequest>,
) -> Result<Json<TokenEnvelope>, ApiError> {
    Ok(Json(s.auth.exchange(r).await?))
}
async fn refresh(
    State(s): State<ApiState>,
    Json(r): Json<RefreshRequest>,
) -> Result<Json<TokenEnvelope>, ApiError> {
    Ok(Json(s.auth.rotate(&r.refresh_token).await?))
}
async fn revoke(
    State(s): State<ApiState>,
    Json(r): Json<RefreshRequest>,
) -> Result<StatusCode, ApiError> {
    s.auth.revoke_refresh(&r.refresh_token).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(FromRow)]
struct Device {
    kind: String,
    id: String,
    name: String,
    updated_at: i64,
}
async fn account(
    State(s): State<ApiState>,
    headers: HeaderMap,
) -> Result<Json<AccountDetail>, ApiError> {
    let auth = s.auth.authenticate(&headers, "account:read").await?;
    let mut tx = s.store.pool().begin().await?;
    require_live(&mut tx, &auth).await?;
    let account = account_summary(&mut tx, auth.account_id).await?;
    let rows:Vec<Device>=sqlx::query_as("SELECT kind,id,name,updated_at FROM relay_devices WHERE account_id=? AND revoked_at IS NULL ORDER BY kind,name,id LIMIT ?")
        .bind(auth.account_id.to_string()).bind(MAX_DEVICES).fetch_all(&mut *tx).await?;
    let mut runtimes = Vec::new();
    let mut mobile_devices = Vec::new();
    for d in rows {
        let last_seen_at = date(d.updated_at)?;
        match d.kind.as_str() {
            "runtime" => runtimes.push(RuntimeSummary {
                id: d.id,
                name: d.name,
                last_seen_at,
            }),
            "mobile" => mobile_devices.push(MobileDeviceSummary {
                id: d.id,
                name: d.name,
                last_seen_at,
            }),
            _ => return Err(ApiError::internal(anyhow::anyhow!("invalid device kind"))),
        }
    }
    tx.commit().await?;
    // The private server has no push service. Preserve the client's quota
    // shape and explicitly return zero capacity, not a fictitious quota.
    Ok(Json(AccountDetail {
        account,
        runtimes,
        mobile_devices,
        quota: QuotaSummary {
            daily_used: 0,
            daily_limit: 0,
            hourly_limit: 0,
            burst_limit: 0,
        },
    }))
}

async fn register_identity(
    State(s): State<ApiState>,
    headers: HeaderMap,
    Json(r): Json<RegisterRelayIdentityRequest>,
) -> Result<Json<RelayIdentityResponse>, ApiError> {
    let auth = s.auth.authenticate(&headers, "relay:identity").await?;
    let key = URL_SAFE_NO_PAD
        .decode(&r.public_key)
        .ok()
        .filter(|k| k.len() == 32 && URL_SAFE_NO_PAD.encode(k) == r.public_key)
        .ok_or_else(|| {
            ApiError::bad_request(
                "invalid_relay_public_key",
                "The relay identity public key must contain 32 bytes.",
            )
        })?;
    if !(1..=1_000_000).contains(&r.key_version) {
        return Err(ApiError::bad_request(
            "invalid_relay_key_version",
            "The relay identity key version is invalid.",
        ));
    }
    let mut tx = s.store.pool().begin_with("BEGIN IMMEDIATE").await?;
    require_live(&mut tx, &auth).await?;
    let current:Option<(Option<Vec<u8>>,Option<i32>)>=sqlx::query_as("SELECT public_key,key_version FROM relay_devices WHERE account_id=? AND kind=? AND id=? AND revoked_at IS NULL")
        .bind(auth.account_id.to_string()).bind(auth.client_kind.as_str()).bind(&auth.client_id).fetch_optional(&mut *tx).await?;
    let Some((old_key, old_version)) = current else {
        return Err(denied());
    };
    if let Some(version) = old_version {
        if r.key_version < version
            || (r.key_version == version && old_key.as_deref() != Some(key.as_slice()))
        {
            return Err(ApiError::conflict(
                "relay_key_rotation_conflict",
                "The relay identity key version conflicts with the registered key.",
            ));
        }
    }
    // Only an administrator can enable relay/MCP. Replacing an already
    // approved key revokes that approval, requiring explicit reapproval.
    let changed = old_key.as_deref().is_some_and(|old| old != key.as_slice())
        || old_version.is_some_and(|v| v != r.key_version);
    sqlx::query("UPDATE relay_devices SET public_key=?,key_version=?,updated_at=?,relay_enabled=CASE WHEN ? THEN 0 ELSE relay_enabled END,mcp_access=CASE WHEN ? THEN 'off' ELSE mcp_access END WHERE account_id=? AND kind=? AND id=?")
        .bind(&key).bind(r.key_version).bind(Utc::now().timestamp()).bind(changed).bind(changed)
        .bind(auth.account_id.to_string()).bind(auth.client_kind.as_str()).bind(&auth.client_id).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(Json(RelayIdentityResponse {
        client_id: auth.client_id,
        client_kind: auth.client_kind.as_str().into(),
        public_key: r.public_key,
        key_version: r.key_version,
    }))
}

#[derive(FromRow, PartialEq, Eq)]
struct GrantKeys {
    client_key: Vec<u8>,
    client_version: i32,
    runtime_key: Vec<u8>,
}
async fn grant_keys(
    conn: &mut SqliteConnection,
    auth: &AuthContext,
    runtime: &str,
) -> Result<GrantKeys, ApiError> {
    require_live(conn, auth).await?;
    if auth.client_kind == ClientKind::Runtime && auth.client_id != runtime {
        return Err(ApiError::forbidden(
            "runtime_not_owned",
            "The session cannot request a grant for another runtime.",
        ));
    }
    let keys:Option<GrantKeys>=sqlx::query_as("SELECT c.public_key AS client_key,c.key_version AS client_version,r.public_key AS runtime_key FROM relay_devices c JOIN relay_devices r ON r.account_id=c.account_id AND r.kind='runtime' AND r.id=? WHERE c.account_id=? AND c.kind=? AND c.id=? AND c.revoked_at IS NULL AND c.relay_enabled=1 AND c.public_key IS NOT NULL AND r.revoked_at IS NULL AND r.relay_enabled=1 AND r.public_key IS NOT NULL")
        .bind(runtime).bind(auth.account_id.to_string()).bind(auth.client_kind.as_str()).bind(&auth.client_id).fetch_optional(conn).await?;
    keys.ok_or_else(unavailable)
}
async fn grant(
    State(s): State<ApiState>,
    headers: HeaderMap,
    Json(r): Json<RelayGrantRequest>,
) -> Result<Json<RelayGrantResponse>, ApiError> {
    let auth = s.auth.authenticate(&headers, "relay:grant").await?;
    let relay_url = relay_url(&s.relay_base, &r.runtime_id)?;
    let mut tx = s.store.pool().begin().await?;
    let keys = grant_keys(&mut tx, &auth, &r.runtime_id).await?;
    tx.commit().await?;
    let client_public_key = URL_SAFE_NO_PAD.encode(&keys.client_key);
    let runtime_public_key = URL_SAFE_NO_PAD.encode(&keys.runtime_key);
    let token = s
        .tokens
        .issue_relay_grant(RelayGrantInput {
            account_id: auth.account_id,
            runtime_id: &r.runtime_id,
            client_id: &auth.client_id,
            role: auth.client_kind.as_str(),
            key_version: keys.client_version,
            client_public_key: &client_public_key,
            runtime_public_key: &runtime_public_key,
        })
        .await?;
    let verified = s.tokens.verify_relay_peer(&token)?;
    let claims = verified.claims();
    // Sign outside the write transaction. Recheck all keys and live session
    // before making this grant eligible for WebSocket admission.
    let mut tx = s.store.pool().begin_with("BEGIN IMMEDIATE").await?;
    let now = Utc::now().timestamp();
    if grant_keys(&mut tx, &auth, &r.runtime_id).await? != keys || claims.exp <= now {
        return Err(denied());
    }
    sqlx::query("DELETE FROM relay_issued_grants WHERE expires_at<=?")
        .bind(now)
        .execute(&mut *tx)
        .await?;
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM relay_issued_grants")
        .fetch_one(&mut *tx)
        .await?;
    if count >= MAX_ISSUED_GRANTS {
        return Err(ApiError::too_many(
            "relay_grant_limit",
            "Too many outstanding relay grants.",
        ));
    }
    sqlx::query(
        "INSERT INTO relay_issued_grants(jti,family_id,runtime_id,expires_at) VALUES(?,?,?,?)",
    )
    .bind(&claims.jti)
    .bind(auth.family_id.to_string())
    .bind(&r.runtime_id)
    .bind(claims.exp)
    .execute(&mut *tx)
    .await?;
    sqlx::query("UPDATE relay_devices SET updated_at=? WHERE account_id=? AND kind=? AND id=?")
        .bind(now)
        .bind(auth.account_id.to_string())
        .bind(auth.client_kind.as_str())
        .bind(&auth.client_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Json(RelayGrantResponse {
        grant: token,
        relay_url,
        expires_in: claims.exp - now,
        account_id: auth.account_id,
        runtime_id: r.runtime_id,
        client_id: auth.client_id,
        client_kind: auth.client_kind.as_str().into(),
        client_key_version: keys.client_version,
        client_public_key,
        runtime_public_key: (auth.client_kind == ClientKind::Mobile).then_some(runtime_public_key),
    }))
}

#[derive(FromRow)]
struct RuntimeRow {
    id: String,
    name: String,
    updated_at: i64,
    public_key: Vec<u8>,
    key_version: i32,
}
async fn discover(
    State(s): State<ApiState>,
    headers: HeaderMap,
) -> Result<Json<RuntimeDiscoveryResponse>, ApiError> {
    let auth = s.auth.authenticate(&headers, "runtime:discover").await?;
    if auth.client_kind != ClientKind::Mobile {
        return Err(ApiError::forbidden(
            "mobile_client_required",
            "Runtime discovery is available only to mobile clients.",
        ));
    }
    let online = s.relay.online_runtimes(auth.account_id);
    let mut tx = s.store.pool().begin().await?;
    require_live(&mut tx, &auth).await?;
    let enabled:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM relay_devices WHERE account_id=? AND kind='mobile' AND id=? AND relay_enabled=1 AND public_key IS NOT NULL AND revoked_at IS NULL)")
        .bind(auth.account_id.to_string()).bind(&auth.client_id).fetch_one(&mut *tx).await?;
    if !enabled {
        return Err(denied());
    }
    let rows:Vec<RuntimeRow>=sqlx::query_as("SELECT id,name,updated_at,public_key,key_version FROM relay_devices WHERE account_id=? AND kind='runtime' AND relay_enabled=1 AND public_key IS NOT NULL AND revoked_at IS NULL ORDER BY name,id LIMIT ?")
        .bind(auth.account_id.to_string()).bind(MAX_DEVICES).fetch_all(&mut *tx).await?;
    tx.commit().await?;
    let mut runtimes = Vec::new();
    for row in rows.into_iter().filter(|row| online.contains(&row.id)) {
        runtimes.push(RuntimeRelaySummary {
            id: row.id,
            name: row.name,
            last_seen_at: date(row.updated_at)?,
            relay_public_key: URL_SAFE_NO_PAD.encode(row.public_key),
            relay_key_version: row.key_version,
        });
    }
    Ok(Json(RuntimeDiscoveryResponse { runtimes }))
}

async fn create_enrollment(
    State(s): State<ApiState>,
    headers: HeaderMap,
    Json(request): Json<crate::api_models::CreateEnrollmentRequest>,
) -> Result<Json<crate::api_models::EnrollmentResponse>, ApiError> {
    let auth = s.auth.authenticate(&headers, "enrollment:write").await?;
    Ok(Json(s.auth.create_enrollment(&auth, request).await?))
}
async fn redeem_enrollment(
    State(s): State<ApiState>,
    Json(request): Json<crate::api_models::RedeemEnrollmentRequest>,
) -> Result<Json<crate::api_models::MobileEnrollmentTokenResponse>, ApiError> {
    Ok(Json(s.auth.redeem_enrollment(request).await?))
}

#[cfg(test)]
#[path = "sqlite_api_tests.rs"]
mod tests;
