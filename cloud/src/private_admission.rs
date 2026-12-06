//! Bounded, per-operation admission for the single-instance private API.
//! No caller-controlled keys, IP-header trust, or queues. A local proxy/VPN
//! still needs its own client/IP admission controls.
use crate::error::ApiError;
use axum::{
    extract::{MatchedPath, Request, State},
    http::{header, HeaderValue},
    middleware::Next,
    response::{IntoResponse, Response},
};
use std::{
    sync::{Arc, Mutex},
    time::Instant,
};
use tokio::sync::Semaphore;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Lane {
    Public,
    Start,
    Exchange,
    Redeem,
    Refresh,
    Revoke,
    Grant,
    Handshake,
    Api,
}

impl Lane {
    const ALL: [Self; 9] = [
        Self::Public,
        Self::Start,
        Self::Exchange,
        Self::Redeem,
        Self::Refresh,
        Self::Revoke,
        Self::Grant,
        Self::Handshake,
        Self::Api,
    ];

    // Burst, requests per minute, simultaneous HTTP handlers. Separate lanes
    // keep a slow OAuth exchange from occupying refresh/revoke/relay slots.
    fn limits(self) -> (u32, u32, usize) {
        match self {
            Self::Public => (64, 600, 4),
            Self::Start => (16, 120, 2),
            Self::Exchange => (8, 60, 2),
            Self::Redeem => (16, 120, 2),
            Self::Refresh => (64, 240, 4),
            Self::Revoke => (32, 120, 2),
            Self::Grant => (128, 600, 8),
            Self::Handshake => (64, 240, 4),
            Self::Api => (64, 600, 4),
        }
    }

    fn from_path(path: &str) -> Self {
        match path {
            "/health" | "/.well-known/jwks.json" => Self::Public,
            "/v1/auth/transactions" => Self::Start,
            "/v1/auth/exchange" => Self::Exchange,
            "/v1/mobile/enrollments/redeem" => Self::Redeem,
            "/v1/auth/refresh" => Self::Refresh,
            "/v1/auth/revoke" => Self::Revoke,
            "/v1/relay/grants" => Self::Grant,
            "/v1/relay/{runtime_id}" => Self::Handshake,
            _ => Self::Api,
        }
    }
}

struct Bucket {
    remaining: f64,
    burst: f64,
    per_second: f64,
    updated: Instant,
}
impl Bucket {
    fn new(burst: u32, per_minute: u32, now: Instant) -> Self {
        assert!(burst > 0 && per_minute > 0);
        Self {
            remaining: f64::from(burst),
            burst: f64::from(burst),
            per_second: f64::from(per_minute) / 60.0,
            updated: now,
        }
    }
    fn take(&mut self, now: Instant) -> Result<(), u64> {
        self.remaining = (self.remaining
            + now.saturating_duration_since(self.updated).as_secs_f64() * self.per_second)
            .min(self.burst);
        self.updated = self.updated.max(now);
        if self.remaining >= 1.0 {
            self.remaining -= 1.0;
            Ok(())
        } else {
            Err(((1.0 - self.remaining) / self.per_second).ceil().max(1.0) as u64)
        }
    }
}

struct Budget {
    bucket: Mutex<Bucket>,
    slots: Semaphore,
}
#[derive(Clone)]
pub(crate) struct PrivateAdmission(Arc<[Budget; 9]>);

impl PrivateAdmission {
    pub(crate) fn new() -> Self {
        Self::with_limits(Lane::limits)
    }
    fn with_limits(limits: impl Fn(Lane) -> (u32, u32, usize)) -> Self {
        let now = Instant::now();
        Self(Arc::new(Lane::ALL.map(|lane| {
            let (burst, rate, slots) = limits(lane);
            Budget {
                bucket: Mutex::new(Bucket::new(burst, rate, now)),
                slots: Semaphore::new(slots),
            }
        })))
    }
    fn budget(&self, lane: Lane) -> &Budget {
        &self.0[lane as usize]
    }

    #[cfg(test)]
    pub(crate) fn fixture(lane: Lane, burst: u32, rate: u32, slots: usize) -> Self {
        Self::with_limits(|current| {
            if current == lane {
                (burst, rate, slots)
            } else {
                current.limits()
            }
        })
    }
}

fn reject(error: ApiError, retry: u64) -> Response {
    let mut response = error.into_response();
    if let Ok(value) = HeaderValue::from_str(&retry.to_string()) {
        response.headers_mut().insert(header::RETRY_AFTER, value);
    }
    response
}
fn busy() -> Response {
    reject(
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
    request: Request,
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
    let budget = state.budget(lane);
    let Ok(_slot) = budget.slots.try_acquire() else {
        return busy();
    };
    let decision = match budget.bucket.lock() {
        Ok(mut bucket) => bucket.take(Instant::now()),
        Err(_) => return busy(),
    };
    if let Err(retry) = decision {
        return reject(
            ApiError::too_many(
                "private_rate_limited",
                "Too many requests. Try again later.",
            ),
            retry,
        );
    }
    next.run(request).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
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
}
