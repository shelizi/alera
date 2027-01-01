//! The check the public MCP endpoint makes before every call: token, grant,
//! account, computer policy and rate. It trusts nothing it did not look up.
use super::{policy, ExternalOAuth};
use crate::auth::McpToolAccess;
use axum::{
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use uuid::Uuid;

const CALLS_PER_MINUTE: usize = 60;
const CALLS_AT_ONCE: usize = 4;
const WINDOW: Duration = Duration::from_secs(60);
const TRACKED_GRANTS: usize = 1024;

struct GrantUse {
    recent: VecDeque<Instant>,
    slots: Arc<Semaphore>,
}

#[derive(Default)]
pub(super) struct CallLimits(Mutex<HashMap<Uuid, GrantUse>>);

impl CallLimits {
    pub(super) fn take(&self, grant: Uuid, now: Instant) -> Result<OwnedSemaphorePermit, Denied> {
        let mut grants = self.0.lock().map_err(|_| Denied::Unavailable)?;
        let old = |at: &Instant| now.saturating_duration_since(*at) >= WINDOW;
        if grants.len() >= TRACKED_GRANTS && !grants.contains_key(&grant) {
            grants.retain(|_, used| {
                used.slots.available_permits() < CALLS_AT_ONCE
                    || used.recent.back().is_some_and(|at| !old(at))
            });
            if grants.len() >= TRACKED_GRANTS {
                return Err(Denied::Unavailable);
            }
        }
        let used = grants.entry(grant).or_insert_with(|| GrantUse {
            recent: VecDeque::new(),
            slots: Arc::new(Semaphore::new(CALLS_AT_ONCE)),
        });
        while used.recent.front().is_some_and(old) {
            used.recent.pop_front();
        }
        if used.recent.len() >= CALLS_PER_MINUTE {
            return Err(Denied::RateLimited);
        }
        let permit = used
            .slots
            .clone()
            .try_acquire_owned()
            .map_err(|_| Denied::Busy)?;
        used.recent.push_back(now);
        Ok(permit)
    }
}

/// An allowed call. Dropping it frees its place among the four at once.
pub(crate) struct ExternalCall {
    pub(crate) account_id: Uuid,
    pub(crate) runtime_id: String,
    pub(crate) grant_id: Uuid,
    pub(crate) client_id: String,
    pub(crate) client_name: String,
    /// Both the token and the computer allow writing.
    #[allow(dead_code)] // The endpoint decides from the tool's own access.
    pub(crate) can_write: bool,
    _slot: OwnedSemaphorePermit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Denied {
    /// No token, or one that is not valid any more: 401.
    Unauthenticated,
    /// The token may read but not write: 403 `insufficient_scope`.
    InsufficientScope,
    /// The computer or its policy no longer allows this: 403.
    AccessDenied,
    RateLimited,
    Busy,
    Unavailable,
}

impl ExternalOAuth {
    /// The value of `WWW-Authenticate` that starts or widens the sign-in.
    pub(crate) fn challenge(&self, denied: Denied) -> String {
        let metadata = format!("{}/.well-known/oauth-protected-resource/mcp", self.issuer());
        match denied {
            Denied::InsufficientScope => format!(
                "Bearer error=\"insufficient_scope\", scope=\"{} {}\", resource_metadata=\"{metadata}\"",
                policy::SCOPE_READ,
                policy::SCOPE_WRITE
            ),
            _ => format!(
                "Bearer resource_metadata=\"{metadata}\", scope=\"{}\"",
                policy::SCOPE_READ
            ),
        }
    }

    pub(crate) fn refusal(&self, denied: Denied) -> Response {
        let (status, error) = match denied {
            Denied::Unauthenticated => (StatusCode::UNAUTHORIZED, "invalid_token"),
            Denied::InsufficientScope => (StatusCode::FORBIDDEN, "insufficient_scope"),
            Denied::AccessDenied => (StatusCode::FORBIDDEN, "access_denied"),
            Denied::RateLimited => (StatusCode::TOO_MANY_REQUESTS, "rate_limited"),
            Denied::Busy => (StatusCode::TOO_MANY_REQUESTS, "runtime_busy"),
            Denied::Unavailable => (StatusCode::SERVICE_UNAVAILABLE, "temporarily_unavailable"),
        };
        let mut response = (status, Json(json!({ "error": error }))).into_response();
        if matches!(denied, Denied::Unauthenticated | Denied::InsufficientScope) {
            if let Ok(value) = HeaderValue::from_str(&self.challenge(denied)) {
                response
                    .headers_mut()
                    .insert(header::WWW_AUTHENTICATE, value);
            }
        }
        response
    }

    /// `access` is what the requested tool needs.
    pub(crate) async fn authorize_call(
        &self,
        headers: &HeaderMap,
        access: McpToolAccess,
    ) -> Result<ExternalCall, Denied> {
        if headers.get_all(header::AUTHORIZATION).iter().count() != 1 {
            return Err(Denied::Unauthenticated);
        }
        let claims = headers
            .get(header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix("Bearer "))
            .and_then(|token| self.tokens().verify_mcp_access(token, &self.resource()))
            .ok_or(Denied::Unauthenticated)?;
        let call = self
            .store()
            .live_call(
                &claims.grant_id.to_string(),
                &claims.sub.to_string(),
                chrono::Utc::now().timestamp(),
            )
            .await
            .map_err(|_| Denied::Unavailable)?
            .filter(|call| {
                call.client_id == claims.client_id && call.runtime_id == claims.runtime_id
            })
            .ok_or(Denied::Unauthenticated)?;
        let token_writes = claims
            .scope
            .split(' ')
            .any(|scope| scope == policy::SCOPE_WRITE)
            && call.can_write != 0;
        let computer_writes = call.mcp_access == "full";
        if !(computer_writes || call.mcp_access == "read") {
            return Err(Denied::AccessDenied);
        }
        if access == McpToolAccess::Execute {
            if !token_writes {
                return Err(Denied::InsufficientScope);
            }
            if !computer_writes {
                return Err(Denied::AccessDenied);
            }
        }
        let slot = self.0.limits.take(claims.grant_id, Instant::now())?;
        Ok(ExternalCall {
            account_id: claims.sub,
            runtime_id: call.runtime_id,
            grant_id: claims.grant_id,
            client_id: call.client_id,
            client_name: call.client_name,
            can_write: token_writes && computer_writes,
            _slot: slot,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_grant_has_four_slots_and_sixty_calls_a_minute() {
        let limits = CallLimits::default();
        let grant = Uuid::new_v4();
        let start = Instant::now();
        let held: Vec<_> = (0..4).map(|_| limits.take(grant, start)).collect();
        assert!(held.iter().all(Result::is_ok));
        assert_eq!(limits.take(grant, start).err(), Some(Denied::Busy));
        assert!(limits.take(Uuid::new_v4(), start).is_ok());
        drop(held);
        for _ in 4..60 {
            assert!(limits.take(grant, start).is_ok());
        }
        assert_eq!(limits.take(grant, start).err(), Some(Denied::RateLimited));
        assert!(limits.take(grant, start + WINDOW).is_ok());
    }
}
