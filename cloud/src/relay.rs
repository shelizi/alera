use axum::{extract::State, http::HeaderMap, Json};

use crate::{
    api_models::{
        RegisterRelayIdentityRequest, RelayGrantRequest, RelayGrantResponse, RelayIdentityResponse,
        RuntimeDiscoveryResponse,
    },
    auth::authenticate,
    error::ApiError,
    state::AppState,
};

pub(crate) mod challenges;
pub(crate) mod devices;
pub(crate) mod grant;
mod postgres_grant;
pub(crate) mod private_postgres_devices;
pub(crate) mod private_postgres_grant;
pub(crate) mod private_postgres_identity;
pub(crate) mod sqlite_devices;
pub(crate) mod sqlite_grant;
use grant::RelayGrantService;
use postgres_grant::PostgresGrant;
pub(crate) mod identity;
mod postgres_identity;
pub(crate) mod sqlite_identity;
use identity::DeviceIdentityService;
use postgres_identity::PostgresIdentity;
#[cfg(test)]
use postgres_identity::ACTIVE_RUNTIME_SECONDS;

pub async fn register_identity(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<RegisterRelayIdentityRequest>,
) -> Result<Json<RelayIdentityResponse>, ApiError> {
    let auth = authenticate(&headers, &state, "relay:identity").await?;
    Ok(Json(
        DeviceIdentityService(PostgresIdentity(&state.pool))
            .register(&auth, request)
            .await?,
    ))
}

pub async fn discover_runtimes(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<RuntimeDiscoveryResponse>, ApiError> {
    let auth = authenticate(&headers, &state, "runtime:discover").await?;
    Ok(Json(
        DeviceIdentityService(PostgresIdentity(&state.pool))
            .discover(&auth)
            .await?,
    ))
}

pub async fn create_grant(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<RelayGrantRequest>,
) -> Result<Json<RelayGrantResponse>, ApiError> {
    let auth = authenticate(&headers, &state, "relay:grant").await?;
    Ok(Json(
        RelayGrantService {
            repository: PostgresGrant(&state.pool),
            tokens: &state.tokens,
            base: &state.config.relay_base_url,
            challenges: None,
        }
        .issue(&auth, request)
        .await?,
    ))
}

#[cfg(test)]
mod tests {
    #[test]
    fn active_window_is_longer_than_a_normal_poll() {
        const { assert!(super::ACTIVE_RUNTIME_SECONDS >= 120) };
    }
}
