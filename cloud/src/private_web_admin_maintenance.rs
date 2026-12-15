//! Authenticated request/status endpoints. No endpoint executes offline work.
use super::super::{
    maintenance_jobs::{Queue, Request},
    storage::PrivateStore,
};
use super::{ApiResult, WebState};
use axum::{extract::State, http::StatusCode, Json};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Enqueue {
    request: Request,
    expected_job_id: Option<Uuid>,
    confirmation: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Cancel {
    job_id: Uuid,
    confirmation: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Restart {
    generation: Uuid,
    confirmation: String,
}
pub(super) async fn restart<S: PrivateStore>(
    State(_): State<WebState<S>>,
    Json(body): Json<Restart>,
) -> ApiResult {
    if body.confirmation != "RESTART" || body.generation.is_nil() {
        return Err(StatusCode::BAD_REQUEST);
    }
    queue()?;
    let report = tokio::task::spawn_blocking(move || {
        super::super::supervisor::request(
            body.generation,
            super::super::supervisor::Action::Restart,
        )
    })
    .await
    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
    .map_err(|_| StatusCode::CONFLICT)?;
    Ok(Json(report))
}
fn queue() -> Result<Queue, StatusCode> {
    Queue::from_env()
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
        .ok_or(StatusCode::FORBIDDEN)
}
pub(super) async fn status<S: PrivateStore>(State(_): State<WebState<S>>) -> ApiResult {
    match Queue::from_env().map_err(|_| StatusCode::SERVICE_UNAVAILABLE)? {
        Some(queue) => {
            let mut report = queue
                .status()
                .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
            report["supervisor"] =
                super::super::supervisor::status().map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
            Ok(Json(report))
        }
        None => Ok(Json(
            json!({"enabled":false,"job":null,"automaticShutdown":false,"automaticCutover":false}),
        )),
    }
}
pub(super) async fn enqueue<S: PrivateStore>(
    State(state): State<WebState<S>>,
    Json(body): Json<Enqueue>,
) -> ApiResult {
    if body.confirmation != "QUEUE OFFLINE" {
        return Err(StatusCode::BAD_REQUEST);
    }
    let queue = queue()?;
    let driver = state.store.driver();
    if matches!(&body.request, Request::Migrate) {
        state.database.queue_preflight(&state.store).await?;
    }
    if let Request::Restore { backup_id } = &body.request {
        if driver == crate::database::DatabaseDriver::Postgres {
            super::super::postgres_restore::preflight(backup_id)
                .await
                .map_err(|_| StatusCode::CONFLICT)?;
        }
    }
    let value = tokio::task::spawn_blocking(move || {
        queue.enqueue(driver, body.request, body.expected_job_id)
    })
    .await
    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
    .map_err(|_| StatusCode::CONFLICT)?;
    Ok(Json(value))
}
pub(super) async fn cancel<S: PrivateStore>(
    State(_): State<WebState<S>>,
    Json(body): Json<Cancel>,
) -> ApiResult {
    if body.confirmation != "CANCEL" || body.job_id.is_nil() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let queue = queue()?;
    let value = tokio::task::spawn_blocking(move || queue.cancel(body.job_id))
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
        .map_err(|_| StatusCode::CONFLICT)?;
    Ok(Json(value))
}
