use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    Json,
};
use chrono::{TimeDelta, Utc};
use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;
use sqlx::FromRow;
use uuid::Uuid;

use crate::{
    api_models::{
        AccountDetail, AuthTransactionResponse, DeleteAccountRequest, LinkAccountRequest,
    },
    auth::{authenticate, create_link_transaction},
    error::ApiError,
    state::AppState,
};

mod postgres;
pub(crate) mod private_postgres;
pub(crate) mod provisioning;
pub(crate) mod service;
pub(crate) mod sqlite;
pub use postgres::load_account_summary;
pub(crate) use postgres::summary as postgres_summary_in;
use postgres::PostgresAccounts;
use service::AccountService;

#[derive(FromRow)]
struct IdentityKeyRow {
    provider: String,
    provider_user_id: String,
}

pub async fn get_account(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<AccountDetail>, ApiError> {
    let auth = authenticate(&headers, &state, "account:read").await?;
    Ok(Json(
        AccountService(PostgresAccounts {
            pool: &state.pool,
            limits: &state.config.limits,
        })
        .detail(&auth)
        .await?,
    ))
}

pub async fn link_account(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<LinkAccountRequest>,
) -> Result<Json<AuthTransactionResponse>, ApiError> {
    let auth = authenticate(&headers, &state, "account:read").await?;
    Ok(Json(create_link_transaction(&state, &auth, request).await?))
}

pub async fn delete_account(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<DeleteAccountRequest>,
) -> Result<StatusCode, ApiError> {
    let auth = authenticate(&headers, &state, "account:read").await?;
    if request.confirmation != "DELETE" {
        return Err(ApiError::bad_request(
            "invalid_confirmation",
            "Account deletion requires the exact confirmation DELETE.",
        ));
    }
    if Utc::now() - auth.auth_time > TimeDelta::minutes(5) {
        return Err(ApiError::unauthorized(
            "recent_auth_required",
            "Sign in again before deleting the account.",
        ));
    }

    let now = Utc::now();
    let mut transaction = state.pool.begin().await?;
    let identities = sqlx::query_as::<_, IdentityKeyRow>(
        "SELECT provider, provider_user_id FROM account_identities WHERE account_id = $1",
    )
    .bind(auth.account_id)
    .fetch_all(&mut *transaction)
    .await?;
    for identity in identities {
        let subject_hash = identity_tombstone_hash(
            &state.config.tombstone_pepper,
            &identity.provider,
            &identity.provider_user_id,
        )?;
        sqlx::query(
            r#"
            INSERT INTO abuse_tombstones (
                id, subject_kind, subject_hash, reason, created_at, expires_at
            ) VALUES ($1, 'identity', $2, 'account_deleted', $3, $4)
            "#,
        )
        .bind(Uuid::now_v7())
        .bind(subject_hash)
        .bind(now)
        .bind(now + TimeDelta::days(90))
        .execute(&mut *transaction)
        .await?;
    }
    let result = sqlx::query("DELETE FROM accounts WHERE id = $1")
        .bind(auth.account_id)
        .execute(&mut *transaction)
        .await?;
    if result.rows_affected() == 0 {
        return Err(ApiError::not_found(
            "account_not_found",
            "The Alera account no longer exists.",
        ));
    }
    transaction.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) fn identity_tombstone_hash(
    pepper: &str,
    provider: &str,
    provider_user_id: &str,
) -> Result<Vec<u8>, ApiError> {
    let mut mac = Hmac::<Sha256>::new_from_slice(pepper.as_bytes())
        .map_err(|error| ApiError::internal(anyhow::Error::msg(error.to_string())))?;
    mac.update(provider.as_bytes());
    mac.update(b":");
    mac.update(provider_user_id.as_bytes());
    Ok(mac.finalize().into_bytes().to_vec())
}
