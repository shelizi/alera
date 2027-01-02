//! Bounded, per-operation admission for the single-instance private API.
//! Only an explicitly trusted loopback proxy may supply a client IP.
//! Callers without proof are limited mainly by source address. Verified
//! tokens, and sources that recently proved who they are, have budgets that
//! anonymous traffic cannot use up.
use crate::private_admission_ledger::{verified_subject, Bucket, Ledger, Refusal};
use crate::private_listener::PrivatePeer;
use crate::{auth::TokenService, error::ApiError};
use axum::{
    body::{to_bytes, Body},
    extract::{ConnectInfo, MatchedPath, Request, State},
    http::{header, HeaderMap, HeaderValue, Method, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};
use std::{
    net::{IpAddr, Ipv6Addr},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::sync::Semaphore;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Lane {
    Public,
    Start,
    Exchange,
    LocalLogin,
    Configuration,
    Redeem,
    Refresh,
    Revoke,
    Grant,
    Handshake,
    Api,
    OauthMetadata,
    OauthAuthorize,
    OauthConsent,
    OauthToken,
    OauthRevoke,
    Mcp,
}

impl Lane {
    pub(crate) const COUNT: usize = 17;
    pub(crate) const ALL: [Self; Self::COUNT] = [
        Self::Public,
        Self::Start,
        Self::Exchange,
        Self::LocalLogin,
        Self::Configuration,
        Self::Redeem,
        Self::Refresh,
        Self::Revoke,
        Self::Grant,
        Self::Handshake,
        Self::Api,
        Self::OauthMetadata,
        Self::OauthAuthorize,
        Self::OauthConsent,
        Self::OauthToken,
        Self::OauthRevoke,
        Self::Mcp,
    ];

    // Burst, requests per minute, simultaneous HTTP handlers of one caller.
    // Separate lanes keep a slow OAuth exchange from occupying
    // refresh/revoke/relay slots.
    pub(crate) fn limits(self) -> (u32, u32, usize) {
        match self {
            Self::Public => (64, 600, 4),
            Self::Start => (16, 120, 2),
            Self::Exchange => (8, 60, 2),
            Self::LocalLogin => (6, 12, 2),
            Self::Configuration => (16, 120, 2),
            Self::Redeem => (16, 120, 2),
            Self::Refresh => (64, 240, 4),
            Self::Revoke => (32, 120, 2),
            Self::Grant => (128, 600, 8),
            Self::Handshake => (64, 240, 4),
            Self::Api => (64, 600, 4),
            Self::OauthMetadata => (64, 600, 4),
            Self::OauthAuthorize => (16, 60, 2),
            Self::OauthConsent => (8, 12, 2),
            Self::OauthToken => (40, 120, 2),
            Self::OauthRevoke => (32, 120, 2),
            // A call holds its slot while the computer works, up to 30 s.
            Self::Mcp => (64, 600, 16),
        }
    }

    // What all callers of one class may use together. It protects the process,
    // so it is far above what one caller gets.
    fn ceiling(self) -> (u32, u32, usize) {
        let (burst, rate, slots) = self.limits();
        (burst * 10, rate * 10, slots * 4)
    }

    // Burst and requests per minute of one source address: half the lane,
    // except for token exchange, which is fixed at ten a minute.
    pub(crate) fn source_limits(self) -> (u32, u32) {
        if self == Self::OauthToken {
            return (10, 10);
        }
        let (burst, rate, _) = self.limits();
        ((burst / 2).max(1), (rate / 2).max(1))
    }

    fn from_path(path: &str) -> Self {
        match path {
            "/health" | "/.well-known/jwks.json" => Self::Public,
            "/v1/auth/transactions" => Self::Start,
            "/v1/auth/exchange" => Self::Exchange,
            // An account change carries a password, so it is limited like a sign-in.
            "/v1/auth/local/login" | "/v1/account/admin/change" => Self::LocalLogin,
            "/v1/configuration"
            | "/v1/configuration/history"
            | "/v1/configuration/revisions/{revision}"
            | "/v1/configuration/bots"
            | "/v1/configuration/bots/history"
            | "/v1/configuration/bots/revisions/{revision}" => Self::Configuration,
            "/v1/mobile/enrollments/redeem" => Self::Redeem,
            "/v1/auth/refresh" => Self::Refresh,
            "/v1/auth/revoke" => Self::Revoke,
            "/v1/relay/grants" | "/v1/relay/grants/challenge" => Self::Grant,
            "/v1/relay/{runtime_id}" => Self::Handshake,
            "/.well-known/oauth-protected-resource"
            | "/.well-known/oauth-protected-resource/mcp"
            | "/.well-known/oauth-authorization-server" => Self::OauthMetadata,
            "/oauth/authorize" | "/oauth/callback" => Self::OauthAuthorize,
            "/oauth/consent" => Self::OauthConsent,
            "/oauth/token" => Self::OauthToken,
            "/oauth/revoke" => Self::OauthRevoke,
            "/mcp" => Self::Mcp,
            _ => Self::Api,
        }
    }
}

struct Budget {
    bucket: Mutex<Bucket>,
    slots: Semaphore,
}
const BODY_LIMIT: usize = 64 * 1024;
const MCP_BODY_LIMIT: usize = 256 * 1024;
pub(crate) const CONFIGURATION_BODY_LIMIT: usize =
    crate::configuration::MAX_DOCUMENT_BYTES + 32 * 1024;
const PROXY_IP: &str = "x-alera-client-ip";

/// Verified source IP attached by `admit`. Never derived from untrusted headers
/// and never logged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ClientIp(pub(crate) Option<IpAddr>);

fn normalize_ip(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(IpAddr::V6(v6), IpAddr::V4),
        v4 => v4,
    }
}

fn source_key(ip: IpAddr) -> IpAddr {
    match normalize_ip(ip) {
        IpAddr::V6(v6) => IpAddr::V6(Ipv6Addr::from(u128::from(v6) & (!0u128 << 64))),
        v4 => v4,
    }
}

fn exact_client_ip(
    peer: Option<PrivatePeer>,
    headers: &HeaderMap,
    trust_proxy: bool,
    lane: Lane,
) -> Result<Option<IpAddr>, ()> {
    if !trust_proxy {
        return Ok(peer.map(|p| normalize_ip(p.0.ip())));
    }
    let peer = peer.ok_or(())?.0.ip();
    if !peer.is_loopback() {
        return Err(());
    }
    let mut values = headers.get_all(PROXY_IP).iter();
    let Some(value) = values.next() else {
        // The container healthcheck probes the API directly.
        return if lane == Lane::Public {
            Ok(Some(normalize_ip(peer)))
        } else {
            Err(())
        };
    };
    if values.next().is_some() {
        return Err(());
    }
    let value = value.to_str().map_err(|_| ())?;
    if value.len() > 45 {
        return Err(());
    }
    Ok(Some(normalize_ip(value.parse::<IpAddr>().map_err(|_| ())?)))
}

#[cfg(test)]
fn client_source(
    peer: Option<PrivatePeer>,
    headers: &HeaderMap,
    trust_proxy: bool,
    lane: Lane,
) -> Result<Option<IpAddr>, ()> {
    Ok(exact_client_ip(peer, headers, trust_proxy, lane)?.map(source_key))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    Anonymous,
    Trusted,
}

/// Set by a handler that verified a credential the middleware cannot see, such
/// as the password of the consent page.
#[derive(Clone, Copy)]
pub(crate) struct Authenticated;

type Budgets = [Arc<Budget>; Lane::COUNT];

#[derive(Clone)]
pub(crate) struct PrivateAdmission {
    anonymous: Arc<Budgets>,
    trusted: Arc<Budgets>,
    ledger: Arc<Mutex<Ledger>>,
    tokens: Option<TokenService>,
    trust_proxy: bool,
    body_timeout: Duration,
}

fn budgets(limits: impl Fn(Lane) -> (u32, u32, usize)) -> Budgets {
    let now = Instant::now();
    Lane::ALL.map(|lane| {
        let (burst, rate, slots) = limits(lane);
        Arc::new(Budget {
            bucket: Mutex::new(Bucket::new(burst, rate, now)),
            slots: Semaphore::new(slots),
        })
    })
}

impl PrivateAdmission {
    pub(crate) fn new() -> Self {
        Self::with_budgets(budgets(Lane::ceiling), budgets(Lane::ceiling))
    }
    fn with_budgets(anonymous: Budgets, trusted: Budgets) -> Self {
        Self {
            anonymous: Arc::new(anonymous),
            trusted: Arc::new(trusted),
            ledger: Arc::new(Mutex::new(Ledger::new())),
            tokens: None,
            trust_proxy: false,
            body_timeout: Duration::from_secs(8),
        }
    }
    #[cfg(test)]
    fn budget(&self, lane: Lane) -> &Budget {
        self.budget_of(Class::Anonymous, lane)
    }
    fn budget_of(&self, class: Class, lane: Lane) -> &Budget {
        match class {
            Class::Anonymous => &self.anonymous[lane as usize],
            Class::Trusted => &self.trusted[lane as usize],
        }
    }
    pub(crate) fn trust_local_proxy(mut self, enabled: bool) -> Self {
        self.trust_proxy = enabled;
        self
    }
    /// Without this no request counts as one of a verified caller by token.
    pub(crate) fn recognize(mut self, tokens: TokenService) -> Self {
        self.tokens = Some(tokens);
        self
    }

    /// One lane with a single budget that everybody shares.
    #[cfg(test)]
    pub(crate) fn fixture(lane: Lane, burst: u32, rate: u32, slots: usize) -> Self {
        let anonymous = budgets(|current| {
            if current == lane {
                (burst, rate, slots)
            } else {
                current.ceiling()
            }
        });
        let mut trusted = budgets(Lane::ceiling);
        trusted[lane as usize] = anonymous[lane as usize].clone();
        Self::with_budgets(anonymous, trusted)
    }
}

fn reject(lane: Lane, error: ApiError, retry: u64) -> Response {
    let mut response = error.into_response();
    if lane == Lane::OauthToken {
        let body = serde_json::json!({
            "error": "temporarily_unavailable",
            "error_description": "Too many requests. Try again later.",
        });
        response = (response.status(), axum::Json(body)).into_response();
        response
            .headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    if let Ok(value) = HeaderValue::from_str(&retry.to_string()) {
        response.headers_mut().insert(header::RETRY_AFTER, value);
    }
    response
}
fn busy(lane: Lane) -> Response {
    reject(
        lane,
        ApiError::unavailable(
            "private_service_busy",
            "The private service is busy. Try again later.",
        ),
        1,
    )
}

/// Router-level middleware runs before JSON extraction, signature checks or
/// database work, including on the WebSocket handshake route. The HTTP
/// permit is released at response/upgrade; the relay owns a separate permit.
pub(crate) async fn admit(
    State(state): State<PrivateAdmission>,
    mut request: Request,
    next: Next,
) -> Response {
    // Match the actual route template, not arbitrary query/path components.
    let lane = Lane::from_path(
        request
            .extensions()
            .get::<MatchedPath>()
            .map(MatchedPath::as_str)
            .unwrap_or(request.uri().path()),
    );
    let client_ip = match exact_client_ip(
        request
            .extensions()
            .get::<ConnectInfo<PrivatePeer>>()
            .map(|c| c.0),
        request.headers(),
        state.trust_proxy,
        lane,
    ) {
        Ok(source) => source,
        Err(_) => {
            return ApiError::bad_request(
                "invalid_proxy_source",
                "The private proxy source is missing or invalid.",
            )
            .into_response()
        }
    };
    let source = client_ip.map(source_key);
    request.extensions_mut().insert(ClientIp(client_ip));
    let subject = state
        .tokens
        .as_ref()
        .and_then(|tokens| verified_subject(tokens, lane, request.headers()));
    // The caller's own limit first, so that a refused request never counts
    // against the budget others share.
    let now = Instant::now();
    let decision = {
        let Ok(mut ledger) = state.ledger.lock() else {
            return busy(lane);
        };
        match (subject, source) {
            (Some(subject), _) => ledger
                .subject(subject, lane, now)
                .map(|slot| (Class::Trusted, Some(slot))),
            (None, Some(source)) if ledger.is_known(source, now) => ledger
                .known_source(source, lane, now)
                .map(|slot| (Class::Trusted, Some(slot))),
            (None, Some(source)) => ledger
                .anonymous_source(source, lane, now)
                .map(|slot| (Class::Anonymous, Some(slot))),
            (None, None) => Ok((Class::Anonymous, None)),
        }
    };
    let (class, _own_slot) = match decision {
        Ok(found) => found,
        Err(Refusal::Busy) => return busy(lane),
        Err(Refusal::Rate(retry)) => {
            return reject(
                lane,
                ApiError::too_many(
                    "private_source_limited",
                    "Too many requests from this source. Try again later.",
                ),
                retry,
            );
        }
    };
    let budget = state.budget_of(class, lane);
    let Ok(_slot) = budget.slots.try_acquire() else {
        return busy(lane);
    };
    let decision = match budget.bucket.lock() {
        Ok(mut bucket) => bucket.take(Instant::now()),
        Err(_) => return busy(lane),
    };
    if let Err(retry) = decision {
        return reject(
            lane,
            ApiError::too_many(
                "private_rate_limited",
                "Too many requests. Try again later.",
            ),
            retry,
        );
    }
    // Bound only the upload, before any state-changing handler starts.
    // Do not time out refresh/exchange after a credential is consumed.
    if request.method() == Method::POST {
        let limit = match lane {
            Lane::Configuration => CONFIGURATION_BODY_LIMIT,
            Lane::Mcp => MCP_BODY_LIMIT,
            _ => BODY_LIMIT,
        };
        let (parts, body) = request.into_parts();
        let bytes = match tokio::time::timeout(state.body_timeout, to_bytes(body, limit)).await {
            Ok(Ok(bytes)) => bytes,
            Ok(Err(_)) => {
                return ApiError::Request {
                    status: StatusCode::PAYLOAD_TOO_LARGE,
                    code: "private_body_limit",
                    message: "Request body exceeds the limit or could not be read.".into(),
                }
                .into_response()
            }
            Err(_) => {
                return ApiError::Request {
                    status: StatusCode::REQUEST_TIMEOUT,
                    code: "private_body_timeout",
                    message: "Request body upload timed out.".into(),
                }
                .into_response()
            }
        };
        request = Request::from_parts(parts, Body::from(bytes));
    }
    let response = next.run(request).await;
    if let Some(source) = source {
        if proves_identity(lane, subject.is_some(), &response) {
            if let Ok(mut ledger) = state.ledger.lock() {
                ledger.remember(source, Instant::now());
            }
        }
    }
    response
}

/// A success that only somebody with a valid credential gets.
fn proves_identity(lane: Lane, verified_token: bool, response: &Response) -> bool {
    if response.extensions().get::<Authenticated>().is_some() {
        return true;
    }
    if verified_token {
        return response.status().as_u16() < 400;
    }
    matches!(
        lane,
        Lane::LocalLogin
            | Lane::Exchange
            | Lane::Refresh
            | Lane::Redeem
            | Lane::Grant
            | Lane::OauthToken
    ) && response.status().is_success()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::private_admission_ledger::Usage;
    fn ip(value: &str) -> IpAddr {
        value.parse().unwrap()
    }
    #[test]
    fn private_source_trust_requires_loopback_and_single_ip() {
        let local = Some(PrivatePeer("127.0.0.1:1234".parse().unwrap()));
        let remote = Some(PrivatePeer("192.0.2.5:1234".parse().unwrap()));
        let mut headers = HeaderMap::new();
        headers.insert("x-forwarded-for", "198.51.100.1".parse().unwrap());
        assert_eq!(
            client_source(local, &headers, false, Lane::Start),
            Ok(Some(ip("127.0.0.1")))
        );
        assert!(client_source(local, &headers, true, Lane::Start).is_err());
        assert_eq!(
            client_source(local, &headers, true, Lane::Public),
            Ok(Some(ip("127.0.0.1")))
        );
        headers.insert(PROXY_IP, "198.51.100.2".parse().unwrap());
        assert_eq!(
            client_source(local, &headers, true, Lane::Start),
            Ok(Some(ip("198.51.100.2")))
        );
        assert_eq!(
            client_source(local, &headers, false, Lane::Start),
            Ok(Some(ip("127.0.0.1")))
        );
        assert!(client_source(remote, &headers, true, Lane::Start).is_err());
        assert!(client_source(None, &headers, true, Lane::Start).is_err());
        headers.append(PROXY_IP, "198.51.100.3".parse().unwrap());
        assert!(client_source(local, &headers, true, Lane::Start).is_err());
        for value in ["198.51.100.2, 198.51.100.3", "198.51.100.2:99", "garbage"] {
            headers.insert(PROXY_IP, value.parse().unwrap());
            assert!(client_source(local, &headers, true, Lane::Start).is_err());
        }
        assert_eq!(source_key(ip("::ffff:198.51.100.2")), ip("198.51.100.2"));
        assert_eq!(
            source_key(ip("2001:db8:abcd:1::99")),
            ip("2001:db8:abcd:1::")
        );
        headers.insert(PROXY_IP, "2001:db8:abcd:1::99".parse().unwrap());
        assert_eq!(
            exact_client_ip(local, &headers, true, Lane::Start),
            Ok(Some(ip("2001:db8:abcd:1::99")))
        );
        headers.insert(PROXY_IP, "::ffff:203.0.113.9".parse().unwrap());
        assert_eq!(
            exact_client_ip(local, &headers, true, Lane::Start),
            Ok(Some(ip("203.0.113.9")))
        );
    }
    #[test]
    fn private_source_limits_are_independent_and_do_not_evict_live_entries() {
        let t = Instant::now();
        let mut state: Usage<IpAddr> = Usage::new(2, |lane| {
            let (burst, rate) = lane.source_limits();
            (burst, rate, lane.limits().2)
        });
        let one = ip("192.0.2.1");
        let two = ip("192.0.2.2");
        let three = ip("192.0.2.3");
        for _ in 0..8 {
            assert_eq!(state.take(one, Lane::Start, t).map(drop), Ok(()));
        }
        assert!(state.take(one, Lane::Start, t).is_err());
        assert_eq!(state.take(one, Lane::Refresh, t).map(drop), Ok(()));
        assert_eq!(state.take(two, Lane::Start, t).map(drop), Ok(()));
        assert!(state.take(three, Lane::Start, t).is_err());
        assert_eq!(state.len(), 2);
        assert!(state.take(one, Lane::Start, t).is_err());
        assert_eq!(
            state
                .take(one, Lane::Start, t + Duration::from_secs(299))
                .map(drop),
            Ok(())
        );
        assert_eq!(
            state
                .take(three, Lane::Start, t + Duration::from_secs(301))
                .map(drop),
            Ok(())
        );
        assert!(state.contains(&one));
        assert!(!state.contains(&two));
    }

    #[tokio::test]
    async fn private_body_deadline_and_limit_precede_handler_and_release_slot() {
        use axum::{body::Bytes, middleware, routing::post, Router};
        use std::sync::atomic::{AtomicUsize, Ordering};
        use tower::ServiceExt;
        let mut state = PrivateAdmission::fixture(Lane::Start, 16, 60, 1);
        state.body_timeout = Duration::from_millis(50);
        let calls = Arc::new(AtomicUsize::new(0));
        let app = Router::new()
            .route(
                "/v1/auth/transactions",
                post({
                    let calls = calls.clone();
                    move |bytes: Bytes| {
                        let calls = calls.clone();
                        async move {
                            calls.fetch_add(1, Ordering::Relaxed);
                            bytes
                        }
                    }
                }),
            )
            .layer(middleware::from_fn_with_state(state.clone(), admit));
        let request = |body| {
            Request::builder()
                .method(Method::POST)
                .uri("/v1/auth/transactions")
                .body(body)
                .unwrap()
        };
        let slow =
            Body::from_stream(futures_util::stream::pending::<Result<Bytes, std::io::Error>>());
        let response = app.clone().oneshot(request(slow)).await.unwrap();
        assert_eq!(response.status(), StatusCode::REQUEST_TIMEOUT);
        let response = app
            .clone()
            .oneshot(request(Body::from(vec![0_u8; BODY_LIMIT + 1])))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
        assert_eq!(calls.load(Ordering::Relaxed), 0);
        let response = app.oneshot(request(Body::from("valid"))).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            to_bytes(response.into_body(), BODY_LIMIT).await.unwrap(),
            "valid"
        );
        assert_eq!(calls.load(Ordering::Relaxed), 1);
        assert_eq!(state.budget(Lane::Start).slots.available_permits(), 1);
    }
    #[test]
    fn private_bucket_refills_monotonically_without_accumulating_extra_burst() {
        let t = Instant::now();
        let mut b = Bucket::new(2, 60, t);
        assert_eq!(b.take(t), Ok(()));
        assert_eq!(b.take(t), Ok(()));
        assert_eq!(b.take(t), Err(1));
        assert_eq!(b.take(t + Duration::from_millis(500)), Err(1));
        assert_eq!(b.take(t + Duration::from_secs(1)), Ok(()));
        assert_eq!(b.take(t + Duration::from_millis(500)), Err(1));
        assert_eq!(b.take(t + Duration::from_secs(100)), Ok(()));
        assert_eq!(b.take(t + Duration::from_secs(100)), Ok(()));
        assert_eq!(b.take(t + Duration::from_secs(100)), Err(1));
    }

    #[tokio::test]
    async fn private_http_slots_reject_without_waiting_and_recover_after_drop() {
        use axum::{
            body::Body,
            http::{Request, StatusCode},
            middleware,
            routing::get,
            Router,
        };
        use tokio::sync::Notify;
        use tower::ServiceExt;
        let state = PrivateAdmission::fixture(Lane::Exchange, 10, 60, 1);
        let entered = Arc::new(Notify::new());
        let release = Arc::new(Notify::new());
        let app = Router::new()
            .route(
                "/v1/auth/exchange",
                get({
                    let entered = entered.clone();
                    let release = release.clone();
                    move || {
                        let entered = entered.clone();
                        let release = release.clone();
                        async move {
                            entered.notify_one();
                            release.notified().await;
                            StatusCode::OK
                        }
                    }
                }),
            )
            .route("/v1/auth/revoke", get(|| async { StatusCode::NO_CONTENT }))
            .layer(middleware::from_fn_with_state(state.clone(), admit));
        let call = |path| Request::builder().uri(path).body(Body::empty()).unwrap();
        let first = tokio::spawn(app.clone().oneshot(call("/v1/auth/exchange")));
        entered.notified().await;
        let reply = app
            .clone()
            .oneshot(call("/v1/auth/exchange"))
            .await
            .unwrap();
        assert_eq!(reply.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(reply.headers()[header::RETRY_AFTER], "1");
        assert_eq!(
            app.clone()
                .oneshot(call("/v1/auth/revoke"))
                .await
                .unwrap()
                .status(),
            StatusCode::NO_CONTENT
        );
        first.abort();
        assert!(first.await.is_err());
        assert_eq!(state.budget(Lane::Exchange).slots.available_permits(), 1);
    }

    #[tokio::test]
    async fn private_mcp_has_its_own_body_limit_and_oauth_refusals() {
        use axum::{body::Bytes, middleware, routing::post, Router};
        use tower::ServiceExt;
        let state = PrivateAdmission::fixture(Lane::OauthToken, 1, 1, 1);
        let app = Router::new()
            .route(
                "/mcp",
                post(|body: Bytes| async move { body.len().to_string() }),
            )
            .route("/oauth/token", post(|| async { StatusCode::OK }))
            .layer(middleware::from_fn_with_state(state, admit));
        let send = |path: &str, length: usize| {
            let request = Request::builder()
                .method(Method::POST)
                .uri(path)
                .body(Body::from(vec![0_u8; length]))
                .unwrap();
            app.clone().oneshot(request)
        };
        let accepted = send("/mcp", MCP_BODY_LIMIT).await.unwrap();
        assert_eq!(accepted.status(), StatusCode::OK);
        let refused = send("/mcp", MCP_BODY_LIMIT + 1).await.unwrap();
        assert_eq!(refused.status(), StatusCode::PAYLOAD_TOO_LARGE);
        assert_eq!(
            send("/oauth/token", 1).await.unwrap().status(),
            StatusCode::OK
        );
        let limited = send("/oauth/token", 1).await.unwrap();
        assert_eq!(limited.status(), StatusCode::TOO_MANY_REQUESTS);
        assert!(limited.headers().contains_key(header::RETRY_AFTER));
        let body = to_bytes(limited.into_body(), BODY_LIMIT).await.unwrap();
        let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(body["error"], "temporarily_unavailable");
    }
}
