//! Operator authentication for the separate Web Admin listener.
use anyhow::{ensure, Context};
use axum::{
    extract::{Request, State},
    http::{header, HeaderMap, HeaderValue, Method, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    net::SocketAddr,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use subtle::ConstantTimeEq;
use url::{Host, Url};
use uuid::Uuid;

const SESSION_LIFETIME: Duration = Duration::from_secs(1800);
const LOGIN_WINDOW: Duration = Duration::from_secs(60);
const MAX_SESSIONS: usize = 64;
const MAX_ATTEMPTS: usize = 10;
const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self'; connect-src 'self'; manifest-src 'self'; worker-src 'self'; base-uri 'none'; frame-ancestors 'none'; form-action 'self'";

pub(super) struct Auth {
    origin: String,
    authority: String,
    secure: bool,
    key_digest: [u8; 32],
    state: Mutex<SessionState>,
}

struct SessionState {
    sessions: HashMap<[u8; 32], Instant>,
    window_start: Instant,
    attempts: usize,
}

fn digest(value: &str) -> [u8; 32] {
    Sha256::digest(value.as_bytes()).into()
}

fn one_header<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let mut values = headers.get_all(name).iter();
    let value = values.next()?.to_str().ok()?;
    if values.next().is_some() {
        return None;
    }
    Some(value)
}

impl Auth {
    pub(super) fn new(origin: &str, operator_key: &str) -> anyhow::Result<Self> {
        let url = Url::parse(origin).context("invalid Web Admin origin")?;
        let loopback = match url.host() {
            Some(Host::Ipv4(ip)) => ip.is_loopback(),
            Some(Host::Ipv6(ip)) => ip.is_loopback(),
            Some(Host::Domain(name)) => name == "localhost",
            None => false,
        };
        ensure!(
            url.host().is_some()
                && (url.scheme() == "https" || (url.scheme() == "http" && loopback))
                && url.username().is_empty()
                && url.password().is_none()
                && url.path() == "/"
                && url.query().is_none()
                && url.fragment().is_none(),
            "Web Admin requires an HTTPS origin (HTTP only on loopback)"
        );
        ensure!(
            operator_key.len() == 64 && operator_key.bytes().all(|b| b.is_ascii_hexdigit()),
            "Web Admin key must be 64 hexadecimal characters generated from 32 random bytes"
        );
        Ok(Self {
            origin: url.origin().ascii_serialization(),
            authority: url[url::Position::BeforeHost..url::Position::AfterPort].to_owned(),
            secure: url.scheme() == "https",
            key_digest: digest(operator_key),
            state: Mutex::new(SessionState {
                sessions: HashMap::new(),
                window_start: Instant::now(),
                attempts: 0,
            }),
        })
    }

    pub(super) fn from_env(bind: SocketAddr) -> anyhow::Result<Self> {
        ensure!(
            bind.ip().is_loopback() && bind.port() != 0,
            "Web Admin bind must be explicit loopback"
        );
        let origin = super::optional_value("ALERA_WEB_ADMIN_ORIGIN")?
            .unwrap_or_else(|| format!("http://{bind}"));
        ensure!(
            std::env::var_os("ALERA_WEB_ADMIN_KEY").is_none(),
            "configure ALERA_WEB_ADMIN_KEY_FILE, not an environment secret"
        );
        let key = super::configured_secret("ALERA_WEB_ADMIN_KEY")?
            .context("ALERA_WEB_ADMIN_KEY_FILE is required")?;
        Self::new(&origin, &key)
    }

    fn cookie_name(&self) -> &'static str {
        if self.secure {
            "__Host-alera_admin"
        } else {
            "alera_admin"
        }
    }

    fn cookie_value(&self, headers: &HeaderMap) -> Option<[u8; 32]> {
        let mut found = None;
        for header in headers.get_all(header::COOKIE) {
            let value = header.to_str().ok()?;
            for item in value.split(';') {
                let Some((name, token)) = item.trim().split_once('=') else {
                    continue;
                };
                if name == self.cookie_name() {
                    if found.is_some()
                        || token.len() != 64
                        || !token.bytes().all(|b| b.is_ascii_hexdigit())
                    {
                        return None;
                    }
                    found = Some(digest(token));
                }
            }
        }
        found
    }

    fn valid_session(&self, headers: &HeaderMap) -> bool {
        let Some(key) = self.cookie_value(headers) else {
            return false;
        };
        self.state.lock().ok().is_some_and(|mut state| {
            let now = Instant::now();
            state.sessions.retain(|_, expires| *expires > now);
            state.sessions.contains_key(&key)
        })
    }

    fn cookie(&self, token: &str, age: u64) -> String {
        format!(
            "{}={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age={age}{}",
            self.cookie_name(),
            if self.secure { "; Secure" } else { "" }
        )
    }

    pub(super) fn login(&self, headers: &HeaderMap, key: &str) -> Result<String, StatusCode> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        let now = Instant::now();
        if now.duration_since(state.window_start) >= LOGIN_WINDOW {
            state.window_start = now;
            state.attempts = 0;
        }
        if state.attempts >= MAX_ATTEMPTS {
            return Err(StatusCode::TOO_MANY_REQUESTS);
        }
        state.attempts += 1;
        if key.len() != 64 || !bool::from(self.key_digest.ct_eq(&digest(key))) {
            return Err(StatusCode::UNAUTHORIZED);
        }
        state.sessions.retain(|_, expires| *expires > now);
        if let Some(previous) = self.cookie_value(headers) {
            state.sessions.remove(&previous);
        }
        if state.sessions.len() >= MAX_SESSIONS {
            return Err(StatusCode::SERVICE_UNAVAILABLE);
        }
        let token = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
        state
            .sessions
            .insert(digest(&token), now + SESSION_LIFETIME);
        Ok(self.cookie(&token, SESSION_LIFETIME.as_secs()))
    }

    pub(super) fn logout(&self, headers: &HeaderMap) -> Result<String, StatusCode> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        if let Some(key) = self.cookie_value(headers) {
            state.sessions.remove(&key);
        }
        Ok(self.cookie("", 0))
    }
}

pub(super) async fn guard(State(auth): State<Arc<Auth>>, request: Request, next: Next) -> Response {
    let headers = request.headers();
    let method = request.method();
    let path = request.uri().path();
    let is_api = path.starts_with("/api/");
    let host_ok =
        one_header(headers, "host").is_some_and(|host| host.eq_ignore_ascii_case(&auth.authority));
    let same_origin = one_header(headers, "origin") == Some(auth.origin.as_str());
    let api_header = one_header(headers, "x-alera-admin") == Some("1");
    let status =
        if !host_ok || (is_api && (!api_header || (*method != Method::GET && !same_origin))) {
            Some(StatusCode::FORBIDDEN)
        } else if is_api && path != "/api/login" && !auth.valid_session(headers) {
            Some(StatusCode::UNAUTHORIZED)
        } else {
            None
        };
    let mut response = if let Some(status) = status {
        status.into_response()
    } else {
        next.run(request).await
    };
    let headers = response.headers_mut();
    for (name, value) in [
        ("cache-control", "no-store"),
        ("content-security-policy", CSP),
        ("x-content-type-options", "nosniff"),
        ("referrer-policy", "no-referrer"),
        ("x-frame-options", "DENY"),
        ("cross-origin-resource-policy", "same-origin"),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
    response
}
