//! Web Admin for external applications. Each action is the operator command of
//! the same name, so both surfaces keep the same rules.
use super::super::admin;
use super::{account_id, result, ApiResult, PrivateStore, WebState};
use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use serde::Deserialize;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct NewClient {
    name: String,
    redirect_uris: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Confirmed {
    confirmation: String,
}

pub(super) async fn clients<S: PrivateStore>(State(state): State<WebState<S>>) -> ApiResult {
    result(admin(&state.store, &["oauth-client-list".into()]).await)
}

/// The response holds the client secret, which is not stored and not audited.
pub(super) async fn add_client<S: PrivateStore>(
    State(state): State<WebState<S>>,
    Json(body): Json<NewClient>,
) -> ApiResult {
    let mut command = vec!["oauth-client-add".to_owned(), body.name];
    command.extend(body.redirect_uris);
    admin(&state.store, &command)
        .await
        .map(Json)
        .map_err(|_| StatusCode::BAD_REQUEST)
}

pub(super) async fn revoke_client<S: PrivateStore>(
    State(state): State<WebState<S>>,
    Path(client): Path<String>,
    Json(body): Json<Confirmed>,
) -> ApiResult {
    if body.confirmation != "REVOKE CLIENT" || client.len() > 64 {
        return Err(StatusCode::BAD_REQUEST);
    }
    result(admin(&state.store, &["oauth-client-revoke".into(), client]).await)
}

pub(super) async fn grants<S: PrivateStore>(
    State(state): State<WebState<S>>,
    Path(account): Path<String>,
) -> ApiResult {
    let id = account_id(&account).map_err(|_| StatusCode::BAD_REQUEST)?;
    result(admin(&state.store, &["oauth-grant-list".into(), id.to_string()]).await)
}

pub(super) async fn revoke_grant<S: PrivateStore>(
    State(state): State<WebState<S>>,
    Path(grant): Path<String>,
    Json(body): Json<Confirmed>,
) -> ApiResult {
    let grant = Uuid::parse_str(&grant).map_err(|_| StatusCode::BAD_REQUEST)?;
    if body.confirmation != "REVOKE ACCESS" {
        return Err(StatusCode::BAD_REQUEST);
    }
    result(
        admin(
            &state.store,
            &["oauth-grant-revoke".into(), grant.to_string()],
        )
        .await,
    )
}
