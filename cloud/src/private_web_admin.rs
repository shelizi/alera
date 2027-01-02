//! Separate opt-in Web Admin, sharing the private operator repository.
//! Never mounted on the public Relay router.
use super::{
    account_id, admin, admin_console, configured_secret, diagnostics_overview::Observation,
    optional_value, role, shutdown_signal, storage::PrivateStore, valid,
};
use anyhow::Context;
use axum::{
    extract::{DefaultBodyLimit, Path, State},
    http::{header, HeaderMap, StatusCode},
    middleware,
    response::{Html, IntoResponse},
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{net::SocketAddr, sync::Arc};

#[path = "private_web_admin_auth.rs"]
mod auth;
#[path = "private_web_admin_database.rs"]
mod database_admin;
#[path = "private_web_admin_external.rs"]
mod external;
#[path = "private_web_admin_maintenance.rs"]
mod maintenance;
#[path = "private_web_admin_operations.rs"]
mod operations;
use auth::Auth;
use database_admin::{DatabaseAdmin, Preflight};
use operations::Operations;

#[derive(Clone)]
struct WebState<S> {
    store: S,
    auth: Arc<Auth>,
    database: Arc<DatabaseAdmin>,
    ops: Arc<Operations>,
}

type ApiResult = Result<Json<Value>, StatusCode>;

fn result(value: anyhow::Result<Value>) -> ApiResult {
    value.map(Json).map_err(|_| StatusCode::SERVICE_UNAVAILABLE)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Login {
    key: String,
}

async fn login<S: PrivateStore>(
    State(state): State<WebState<S>>,
    headers: HeaderMap,
    Json(body): Json<Login>,
) -> Result<impl IntoResponse, StatusCode> {
    let cookie = state.auth.login(&headers, &body.key)?;
    Ok((
        [(header::SET_COOKIE, cookie)],
        Json(json!({"authenticated":true})),
    ))
}

async fn logout<S: PrivateStore>(
    State(state): State<WebState<S>>,
    headers: HeaderMap,
) -> Result<impl IntoResponse, StatusCode> {
    let cookie = state.auth.logout(&headers)?;
    Ok((
        [(header::SET_COOKIE, cookie)],
        Json(json!({"authenticated":false})),
    ))
}

async fn status<S: PrivateStore>(State(state): State<WebState<S>>) -> ApiResult {
    result(admin_console::status(&state.store).await)
}

async fn history<S: PrivateStore>(State(state): State<WebState<S>>) -> ApiResult {
    let driver = state.store.driver();
    let observation = tokio::task::spawn_blocking(move || {
        Observation::read(driver, chrono::Utc::now().timestamp())
    })
    .await
    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    Ok(Json(json!({
        "observedAt":observation.now, "live":observation.live,
        "history":observation.history, "resources":observation.resources,
        "backups":observation.backups
    })))
}

async fn accounts<S: PrivateStore>(State(state): State<WebState<S>>) -> ApiResult {
    let mut rows = admin(&state.store, &["accounts".into()])
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    let local = state
        .store
        .local_accounts()
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    if let Some(rows) = rows.as_array_mut() {
        for row in rows {
            let enabled = row["id"]
                .as_str()
                .is_some_and(|id| local.iter().any(|value| value == id));
            row["localLogin"] = json!(enabled);
        }
    }
    Ok(Json(rows))
}

async fn devices<S: PrivateStore>(
    State(state): State<WebState<S>>,
    Path(account): Path<String>,
) -> ApiResult {
    let id = account_id(&account).map_err(|_| StatusCode::BAD_REQUEST)?;
    let mut rows = admin(&state.store, &["devices".into(), account])
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    let counts = state
        .store
        .device_login_counts(id, chrono::Utc::now().timestamp())
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    let driver = state.store.driver();
    let presence = tokio::task::spawn_blocking(move || {
        super::live_diagnostics::presence_from_env(driver, chrono::Utc::now().timestamp())
    })
    .await
    .ok()
    .flatten();
    if let Some(rows) = rows.as_array_mut() {
        for row in rows {
            let count = counts
                .iter()
                .find(|(kind, id, _)| {
                    row["kind"].as_str() == Some(kind.as_str())
                        && row["id"].as_str() == Some(id.as_str())
                })
                .map_or(0, |(_, _, n)| *n);
            row["activeLoginFamilies"] = json!(count);
            let online = presence.as_ref().and_then(|keys| {
                let kind = row["kind"].as_str()?;
                let device = row["id"].as_str()?;
                Some(keys.contains(&crate::mobile_relay::presence_key(id, kind, device)))
            });
            row["online"] = json!(online);
        }
    }
    Ok(Json(rows))
}

async fn backups<S: PrivateStore>(State(state): State<WebState<S>>) -> ApiResult {
    let driver = state.store.driver();
    let ops = state.ops.clone();
    result(
        tokio::task::spawn_blocking(move || ops.backup_inventory(driver))
            .await
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?,
    )
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ReviewedPolicy {
    kind: String,
    device_id: String,
    key_fingerprint_sha256: String,
    key_version: i32,
    relay_enabled: bool,
    mcp_access: String,
    policy: String,
    confirmation: String,
}

async fn update_policy<S: PrivateStore>(
    State(state): State<WebState<S>>,
    Path(account): Path<String>,
    Json(body): Json<ReviewedPolicy>,
) -> ApiResult {
    let account = account_id(&account).map_err(|_| StatusCode::BAD_REQUEST)?;
    role(&body.kind).map_err(|_| StatusCode::BAD_REQUEST)?;
    // Web Admin can take access away. Only a desktop of the account, or the
    // operator CLI on the server, can grant it.
    if !valid(&body.device_id, 128) || body.policy != "off" || body.confirmation != "APPLY" {
        return Err(StatusCode::BAD_REQUEST);
    }
    let rows = state
        .store
        .devices(account)
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    let reviewed = rows
        .into_iter()
        .find(|row| {
            row.0 == body.kind
                && row.1 == body.device_id
                && row.7.is_none()
                && row.4 == Some(body.key_version)
                && row.5 == body.relay_enabled
                && row.6 == body.mcp_access
                && row.3.as_ref().is_some_and(|key| {
                    hex::encode(Sha256::digest(key)) == body.key_fingerprint_sha256
                })
        })
        .ok_or(StatusCode::CONFLICT)?;
    // Atomic compare-and-set also rejects key/policy changes after our lookup.
    state
        .store
        .set_reviewed_policy(account, &reviewed, false, crate::mcp_relay::McpAccess::Off)
        .await
        .map_err(|_| StatusCode::CONFLICT)?;
    tracing::info!(
        action = "device_policy",
        "Web Admin operator turned off a device"
    );
    Ok(Json(json!({"updated":true})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ResetDevices {
    confirmation: String,
}

async fn reset_devices<S: PrivateStore>(
    State(state): State<WebState<S>>,
    Path(account): Path<String>,
    Json(body): Json<ResetDevices>,
) -> ApiResult {
    let account = account_id(&account).map_err(|_| StatusCode::BAD_REQUEST)?;
    if body.confirmation != "RESET DEVICES" {
        return Err(StatusCode::BAD_REQUEST);
    }
    state
        .store
        .reset_device_approvals(account)
        .await
        .map_err(|_| StatusCode::CONFLICT)?;
    Ok(Json(json!({"updated":true})))
}

async fn settings<S: PrivateStore>(State(state): State<WebState<S>>) -> ApiResult {
    let ops = state.ops.clone();
    result(
        tokio::task::spawn_blocking(move || ops.settings_report())
            .await
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?,
    )
}

async fn database_description<S: PrivateStore>(State(state): State<WebState<S>>) -> Json<Value> {
    Json(state.database.describe())
}

async fn database_preflight<S: PrivateStore>(
    State(state): State<WebState<S>>,
    Json(body): Json<Preflight>,
) -> ApiResult {
    state.database.preflight(&state.store, body).await
}

fn asset(content_type: &'static str, content: &'static str) -> impl IntoResponse {
    ([(header::CONTENT_TYPE, content_type)], content)
}

#[cfg(test)]
fn router<S: PrivateStore>(store: S, auth: Arc<Auth>, database: DatabaseAdmin) -> Router {
    router_with_ops(
        store,
        auth,
        database,
        Arc::new(Operations::new(None, None).unwrap()),
    )
}

fn router_with_ops<S: PrivateStore>(
    store: S,
    auth: Arc<Auth>,
    database: DatabaseAdmin,
    ops: Arc<Operations>,
) -> Router {
    Router::new()
        .route(
            "/",
            get(|| async { Html(include_str!("web_admin/index.html")) }),
        )
        .route(
            "/app.css",
            get(|| async { asset("text/css; charset=utf-8", include_str!("web_admin/app.css")) }),
        )
        .route(
            "/app.js",
            get(|| async {
                asset(
                    "text/javascript; charset=utf-8",
                    include_str!("web_admin/app.js"),
                )
            }),
        )
        .route(
            "/sw.js",
            get(|| async {
                asset(
                    "text/javascript; charset=utf-8",
                    include_str!("web_admin/sw.js"),
                )
            }),
        )
        .route(
            "/manifest.webmanifest",
            get(|| async {
                asset(
                    "application/manifest+json",
                    include_str!("web_admin/manifest.webmanifest"),
                )
            }),
        )
        .route(
            "/icon.svg",
            get(|| async { asset("image/svg+xml", include_str!("web_admin/icon.svg")) }),
        )
        .route(
            "/icon-192.png",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "image/png")],
                    include_bytes!("web_admin/icon-192.png").as_slice(),
                )
            }),
        )
        .route(
            "/icon-512.png",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "image/png")],
                    include_bytes!("web_admin/icon-512.png").as_slice(),
                )
            }),
        )
        .route("/api/login", post(login::<S>))
        .route("/api/logout", post(logout::<S>))
        .route("/api/status", get(status::<S>))
        .route("/api/history", get(history::<S>))
        .route(
            "/api/accounts",
            get(accounts::<S>).post(operations::create_account::<S>),
        )
        .route(
            "/api/accounts/{account}/password",
            post(operations::reset_password::<S>),
        )
        .route(
            "/api/accounts/{account}/revoke",
            post(operations::revoke_account::<S>),
        )
        .route(
            "/api/accounts/{account}/admin",
            post(operations::set_account_admin::<S>),
        )
        .route(
            "/api/accounts/{account}/device-revoke",
            post(operations::revoke_device::<S>),
        )
        .route(
            "/api/accounts/{account}/devices",
            get(devices::<S>).post(reset_devices::<S>),
        )
        .route("/api/accounts/{account}/policy", post(update_policy::<S>))
        .route(
            "/api/oauth-clients",
            get(external::clients::<S>).post(external::add_client::<S>),
        )
        .route(
            "/api/oauth-clients/{client}/revoke",
            post(external::revoke_client::<S>),
        )
        .route("/api/accounts/{account}/grants", get(external::grants::<S>))
        .route(
            "/api/oauth-grants/{grant}/revoke",
            post(external::revoke_grant::<S>),
        )
        .route("/api/backups", get(backups::<S>))
        .route("/api/backups/action", post(operations::backup_action::<S>))
        .route(
            "/api/settings",
            get(settings::<S>).post(operations::save_settings::<S>),
        )
        .route("/api/audit", get(operations::audit::<S>))
        .route("/api/database", get(database_description::<S>))
        .route("/api/database/preflight", post(database_preflight::<S>))
        .route(
            "/api/maintenance",
            get(maintenance::status::<S>).post(maintenance::enqueue::<S>),
        )
        .route("/api/maintenance/cancel", post(maintenance::cancel::<S>))
        .route("/api/maintenance/restart", post(maintenance::restart::<S>))
        .layer(DefaultBodyLimit::max(16 * 1024))
        .layer(middleware::from_fn_with_state(
            ops.clone(),
            operations::audit_request,
        ))
        .layer(middleware::from_fn_with_state(auth.clone(), auth::guard))
        .with_state(WebState {
            store,
            auth,
            database: Arc::new(database),
            ops,
        })
}

pub(super) async fn serve<S: PrivateStore>(store: S) -> anyhow::Result<()> {
    let bind: SocketAddr = optional_value("ALERA_WEB_ADMIN_BIND")?
        .unwrap_or_else(|| "127.0.0.1:6770".into())
        .parse()
        .context("invalid Web Admin bind")?;
    let auth = Arc::new(Auth::from_env(bind)?);
    let database = DatabaseAdmin::from_env(store.driver())?;
    let ops = Arc::new(Operations::from_env(store.driver())?);
    let listener = tokio::net::TcpListener::bind(bind)
        .await
        .context("bind Web Admin")?;
    tracing::info!(address=%bind, "Alera private Web Admin listening");
    let listener = crate::private_listener::BoundedListener::new(listener, 32);
    axum::serve(listener, router_with_ops(store, auth, database, ops))
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    Ok(())
}

#[cfg(test)]
#[path = "private_web_admin_tests.rs"]
mod tests;
