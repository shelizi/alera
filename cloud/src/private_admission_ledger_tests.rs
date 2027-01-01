//! Anonymous traffic must not lock out callers who can prove who they are.
use super::*;
use crate::{
    api_models::ClientKind,
    private_admission::{admit, PrivateAdmission},
    private_listener::PrivatePeer,
    signing::LocalEd25519Signer,
};
use axum::{
    body::{Body, Bytes},
    extract::ConnectInfo,
    http::{Request, StatusCode},
    middleware,
    routing::post,
    Router,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use tower::ServiceExt;

const PATH: &str = "/v1/auth/local/login";

fn tokens(seed: u8) -> TokenService {
    let signer =
        LocalEd25519Signer::from_seed_b64url("fixture".into(), &URL_SAFE_NO_PAD.encode([seed; 32]))
            .unwrap();
    TokenService::new(
        Arc::new(signer),
        "https://issuer.example".into(),
        "alera-cloud".into(),
    )
}

async fn access_token(tokens: &TokenService) -> String {
    tokens
        .issue(
            Uuid::new_v4(),
            Uuid::new_v4(),
            "client",
            ClientKind::Runtime,
            chrono::Utc::now(),
        )
        .await
        .unwrap()
}

/// `good` stands for a correct password.
fn app(state: PrivateAdmission) -> Router {
    Router::new()
        .route(
            PATH,
            post(|body: Bytes| async move {
                if body.as_ref() == b"good" {
                    StatusCode::OK
                } else {
                    StatusCode::UNAUTHORIZED
                }
            }),
        )
        .layer(middleware::from_fn_with_state(state, admit))
}

async fn send(app: &Router, source: u8, body: &'static str, bearer: Option<&str>) -> StatusCode {
    let mut request = Request::builder().method("POST").uri(PATH);
    if let Some(bearer) = bearer {
        request = request.header(header::AUTHORIZATION, format!("Bearer {bearer}"));
    }
    let mut request = request.body(Body::from(body)).unwrap();
    let peer = PrivatePeer(std::net::SocketAddr::from(([192, 0, 2, source], 1234)));
    request.extensions_mut().insert(ConnectInfo(peer));
    app.clone().oneshot(request).await.unwrap().status()
}

/// Twenty sources at their own limit use up what all strangers share.
async fn flood(app: &Router) {
    for source in 100..120 {
        for _ in 0..3 {
            send(app, source, "bad", None).await;
        }
    }
}

#[tokio::test]
async fn strangers_cannot_lock_out_a_token_or_a_source_that_signed_in() {
    let tokens = tokens(9);
    let app = app(PrivateAdmission::new().recognize(tokens.clone()));
    assert_eq!(send(&app, 1, "good", None).await, StatusCode::OK);
    flood(&app).await;
    let limited = StatusCode::TOO_MANY_REQUESTS;
    assert_eq!(send(&app, 2, "good", None).await, limited);
    assert_eq!(send(&app, 1, "good", None).await, StatusCode::OK);
    let token = access_token(&tokens).await;
    assert_eq!(send(&app, 3, "good", Some(&token)).await, StatusCode::OK);
}

#[tokio::test]
async fn an_unverified_token_counts_as_a_stranger() {
    let app = app(PrivateAdmission::new().recognize(tokens(9)));
    flood(&app).await;
    let forged = access_token(&tokens(10)).await;
    for bearer in ["junk", forged.as_str()] {
        assert_eq!(
            send(&app, 4, "good", Some(bearer)).await,
            StatusCode::TOO_MANY_REQUESTS
        );
    }
}

#[tokio::test]
async fn a_failed_password_does_not_make_a_source_known() {
    let app = app(PrivateAdmission::new());
    assert_eq!(send(&app, 5, "bad", None).await, StatusCode::UNAUTHORIZED);
    flood(&app).await;
    assert_eq!(
        send(&app, 5, "good", None).await,
        StatusCode::TOO_MANY_REQUESTS
    );
}

#[test]
fn one_site_cannot_fill_the_table_of_sources() {
    let mut ledger = Ledger::new();
    let now = Instant::now();
    let network =
        |site: u16, net: u16| IpAddr::V6(Ipv6Addr::new(0x2001, 0xdb8, site, net, 0, 0, 0, 0));
    for net in 0..64 {
        assert!(ledger
            .anonymous_source(network(1, net), Lane::Start, now)
            .is_ok());
    }
    assert_eq!(
        ledger
            .anonymous_source(network(1, 64), Lane::Start, now)
            .err(),
        Some(Refusal::Rate(60))
    );
    assert!(ledger
        .anonymous_source(network(1, 0), Lane::Start, now)
        .is_ok());
    assert!(ledger
        .anonymous_source(network(2, 0), Lane::Start, now)
        .is_ok());
}

#[test]
fn one_caller_holds_only_its_own_slots() {
    let mut usage: Usage<u8> = Usage::new(8, |_| (16, 60, 1));
    let now = Instant::now();
    let held = usage.take(1, Lane::Mcp, now).unwrap();
    assert_eq!(usage.take(1, Lane::Mcp, now).err(), Some(Refusal::Busy));
    assert!(usage.take(2, Lane::Mcp, now).is_ok());
    drop(held);
    assert!(usage.take(1, Lane::Mcp, now).is_ok());
}
