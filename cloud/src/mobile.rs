use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use chrono::Utc;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::{
    api_models::{
        CreateEnrollmentRequest, EnrollmentResponse, MobileEnrollmentTokenResponse,
        PushTokenRequest, PushTokenResponse, RedeemEnrollmentRequest, SubscriptionResponse,
        UpsertSubscriptionRequest,
    },
    auth::{authenticate, postgres_enrollment},
    error::ApiError,
    state::AppState,
};

pub async fn create_enrollment(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<CreateEnrollmentRequest>,
) -> Result<Json<EnrollmentResponse>, ApiError> {
    let auth = authenticate(&headers, &state, "enrollment:write").await?;
    Ok(Json(
        postgres_enrollment::create(&state, &auth, request).await?,
    ))
}
pub async fn redeem_enrollment(
    State(state): State<AppState>,
    Json(request): Json<RedeemEnrollmentRequest>,
) -> Result<Json<MobileEnrollmentTokenResponse>, ApiError> {
    Ok(Json(postgres_enrollment::redeem(&state, request).await?))
}

pub async fn put_push_token(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<PushTokenRequest>,
) -> Result<Json<PushTokenResponse>, ApiError> {
    let auth = authenticate(&headers, &state, "push:register").await?;
    require_mobile_device(&state, auth.account_id, &auth.client_id).await?;
    validate_fcm_token(&request.token)?;
    let token_hash = hash_secret(&request.token);
    let tombstoned = sqlx::query_scalar::<_, bool>(
        r#"
        SELECT EXISTS(
            SELECT 1 FROM abuse_tombstones
            WHERE subject_kind = 'fcm_token' AND subject_hash = $1 AND expires_at > $2
        )
        "#,
    )
    .bind(&token_hash)
    .bind(Utc::now())
    .fetch_one(&state.pool)
    .await?;
    if tombstoned {
        return Err(ApiError::conflict(
            "fcm_token_unregistered",
            "FCM previously reported this registration token as unregistered.",
        ));
    }
    let now = Utc::now();
    sqlx::query(
        r#"
        INSERT INTO fcm_tokens (
            account_id, mobile_device_id, token, token_hash, platform,
            registered_at, updated_at
        ) VALUES ($1, $2, $3, $4, $5, $6, $6)
        ON CONFLICT (account_id, mobile_device_id) DO UPDATE
        SET token = EXCLUDED.token,
            token_hash = EXCLUDED.token_hash,
            platform = EXCLUDED.platform,
            updated_at = EXCLUDED.updated_at
        "#,
    )
    .bind(auth.account_id)
    .bind(&auth.client_id)
    .bind(&request.token)
    .bind(token_hash)
    .bind(request.platform.as_str())
    .bind(now)
    .execute(&state.pool)
    .await?;
    Ok(Json(PushTokenResponse { registered_at: now }))
}

pub async fn delete_push_token(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<StatusCode, ApiError> {
    let auth = authenticate(&headers, &state, "push:register").await?;
    sqlx::query("DELETE FROM fcm_tokens WHERE account_id = $1 AND mobile_device_id = $2")
        .bind(auth.account_id)
        .bind(&auth.client_id)
        .execute(&state.pool)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn put_subscription(
    State(state): State<AppState>,
    Path(runtime_id): Path<String>,
    headers: HeaderMap,
    Json(request): Json<UpsertSubscriptionRequest>,
) -> Result<Json<SubscriptionResponse>, ApiError> {
    let auth = authenticate(&headers, &state, "subscription:write").await?;
    require_mobile_device(&state, auth.account_id, &auth.client_id).await?;
    if !runtime_belongs_to(&state, auth.account_id, &runtime_id).await? {
        return Err(ApiError::not_found(
            "runtime_not_found",
            "The runtime is not part of this account.",
        ));
    }
    let now = Utc::now();
    sqlx::query(
        r#"
        INSERT INTO push_subscriptions (
            account_id, mobile_device_id, runtime_id,
            attention, done, terminal_exit, created_at, updated_at
        ) VALUES ($1, $2, $3, $4, $5, $6, $7, $7)
        ON CONFLICT (account_id, mobile_device_id, runtime_id) DO UPDATE
        SET attention = EXCLUDED.attention,
            done = EXCLUDED.done,
            terminal_exit = EXCLUDED.terminal_exit,
            updated_at = EXCLUDED.updated_at
        "#,
    )
    .bind(auth.account_id)
    .bind(&auth.client_id)
    .bind(&runtime_id)
    .bind(request.categories.attention)
    .bind(request.categories.done)
    .bind(request.categories.terminal_exit)
    .bind(now)
    .execute(&state.pool)
    .await?;
    Ok(Json(SubscriptionResponse {
        runtime_id,
        categories: request.categories,
        updated_at: now,
    }))
}

pub async fn delete_subscription(
    State(state): State<AppState>,
    Path(runtime_id): Path<String>,
    headers: HeaderMap,
) -> Result<StatusCode, ApiError> {
    let auth = authenticate(&headers, &state, "subscription:write").await?;
    sqlx::query(
        r#"
        DELETE FROM push_subscriptions
        WHERE account_id = $1 AND mobile_device_id = $2 AND runtime_id = $3
        "#,
    )
    .bind(auth.account_id)
    .bind(&auth.client_id)
    .bind(runtime_id)
    .execute(&state.pool)
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn runtime_belongs_to(
    state: &AppState,
    account_id: Uuid,
    runtime_id: &str,
) -> Result<bool, ApiError> {
    Ok(sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM runtimes WHERE id = $1 AND account_id = $2)",
    )
    .bind(runtime_id)
    .bind(account_id)
    .fetch_one(&state.pool)
    .await?)
}

async fn require_mobile_device(
    state: &AppState,
    account_id: Uuid,
    device_id: &str,
) -> Result<(), ApiError> {
    let exists = sqlx::query_scalar::<_, bool>(
        r#"
        SELECT EXISTS(
            SELECT 1 FROM mobile_devices
            WHERE account_id = $1 AND id = $2 AND revoked_at IS NULL
        )
        "#,
    )
    .bind(account_id)
    .bind(device_id)
    .fetch_one(&state.pool)
    .await?;
    if !exists {
        return Err(ApiError::unauthorized(
            "mobile_device_revoked",
            "The mobile installation is no longer active.",
        ));
    }
    Ok(())
}

fn validate_fcm_token(value: &str) -> Result<(), ApiError> {
    if value.len() < 20 || value.len() > 4096 || value.chars().any(char::is_whitespace) {
        return Err(ApiError::bad_request(
            "invalid_fcm_token",
            "The FCM registration token is invalid.",
        ));
    }
    Ok(())
}

fn hash_secret(value: &str) -> Vec<u8> {
    Sha256::digest(value.as_bytes()).to_vec()
}

#[cfg(test)]
mod tests {
    use super::validate_fcm_token;

    #[test]
    fn rejects_short_or_whitespace_fcm_tokens() {
        assert!(validate_fcm_token("short").is_err());
        assert!(validate_fcm_token(&format!("{} token", "x".repeat(30))).is_err());
        assert!(validate_fcm_token(&"x".repeat(100)).is_ok());
    }
}
