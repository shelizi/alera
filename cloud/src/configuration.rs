use axum::{
    extract::{Path, State},
    http::HeaderMap,
    Json,
};
use serde::Deserialize;
#[cfg(test)]
use serde_json::json;
use serde_json::Value;
use uuid::Uuid;

use crate::{auth::authenticate, error::ApiError, state::AppState};
mod bots;
mod postgres;
pub(crate) mod service;
use bots::validate_bots;
use postgres::PostgresConfiguration;
use service::ConfigurationService;

pub const MAX_DOCUMENT_BYTES: usize = 512 * 1024;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PublishConfiguration {
    pub operation_id: Uuid,
    pub expected_revision: Option<i64>,
    pub document: Value,
    pub device_name: String,
    pub summary: String,
}

pub async fn head(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    let auth = authenticate(&headers, &state, "configuration:read").await?;
    Ok(Json(
        ConfigurationService(PostgresConfiguration(&state.pool))
            .head(&auth)
            .await?,
    ))
}

pub async fn history(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    let auth = authenticate(&headers, &state, "configuration:read").await?;
    Ok(Json(
        ConfigurationService(PostgresConfiguration(&state.pool))
            .history(&auth)
            .await?,
    ))
}

pub async fn revision(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(revision): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    let auth = authenticate(&headers, &state, "configuration:read").await?;
    Ok(Json(
        ConfigurationService(PostgresConfiguration(&state.pool))
            .revision(&auth, revision)
            .await?,
    ))
}

pub async fn publish(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<PublishConfiguration>,
) -> Result<Json<Value>, ApiError> {
    let auth = authenticate(&headers, &state, "configuration:write").await?;
    Ok(Json(
        ConfigurationService(PostgresConfiguration(&state.pool))
            .publish(&auth, request)
            .await?,
    ))
}

pub(crate) fn validate(request: &PublishConfiguration) -> Result<(), ApiError> {
    let fail = || {
        ApiError::bad_request(
            "invalid_configuration",
            "Configuration format or size is invalid. Update Alera if necessary.",
        )
    };
    if request
        .document
        .get("schemaVersion")
        .and_then(Value::as_u64)
        != Some(1)
        || ["shared", "desktop", "mobile"]
            .iter()
            .any(|key| !request.document.get(key).is_some_and(Value::is_object))
        || serde_json::to_vec(&request.document)
            .map_err(ApiError::internal)?
            .len()
            > MAX_DOCUMENT_BYTES
        || !valid_envelope(request)
    {
        return Err(fail());
    }
    Ok(())
}

fn valid_envelope(request: &PublishConfiguration) -> bool {
    !request.device_name.trim().is_empty()
        && request.device_name.len() <= 128
        && request.summary.len() <= 512
        && request.expected_revision.is_none_or(|v| v >= 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_unknown_formats_and_oversized_payloads() {
        let mut request = PublishConfiguration {
            operation_id: Uuid::new_v4(),
            expected_revision: None,
            document: json!({"schemaVersion": 1, "shared": {}, "desktop": {}, "mobile": {}}),
            device_name: "Linux".into(),
            summary: String::new(),
        };
        assert!(validate(&request).is_ok());
        request.document["schemaVersion"] = json!(2);
        assert!(validate(&request).is_err());
        request.document["schemaVersion"] = json!(1);
        request.document["desktop"]["prompt"] = json!("a".repeat(MAX_DOCUMENT_BYTES));
        assert!(validate(&request).is_err());
    }
}
