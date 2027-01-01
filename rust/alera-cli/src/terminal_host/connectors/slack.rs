//! The two requests to Slack and what their answers mean. Neither follows a
//! redirect, and nothing here logs an address, a token or an error of the
//! client, which would name the webhook.

use std::time::Duration;

use serde_json::{json, Value};

const TIMEOUT: Duration = Duration::from_secs(10);
const FIRST_RETRY: Duration = Duration::from_secs(10);
const LONGEST_RETRY: Duration = Duration::from_secs(5 * 60);
pub(crate) const MAX_TRIES: i64 = 8;

/// Codes that mean the token cannot be used any more.
const TOKEN_ERRORS: &[&str] = &[
    "invalid_auth",
    "not_authed",
    "token_revoked",
    "token_expired",
    "account_inactive",
    "missing_scope",
    "not_allowed_token_type",
    "no_permission",
    "access_denied",
    "org_login_required",
    "two_factor_setup_required",
    "team_access_not_granted",
    "ekm_access_denied",
];
const CHANNEL_ERRORS: &[&str] = &[
    "channel_not_found",
    "not_in_channel",
    "is_archived",
    "posting_to_channel_denied",
    "restricted_action",
    "restricted_action_read_only_channel",
    "restricted_action_thread_only_channel",
];
/// Slack says these may have partly succeeded.
const UNCERTAIN_ERRORS: &[&str] = &[
    "internal_error",
    "fatal_error",
    "service_unavailable",
    "request_timeout",
];
const WEBHOOK_ERRORS: &[&str] = &[
    "invalid_token",
    "no_service",
    "no_active_hooks",
    "channel_not_found",
    "channel_is_archived",
    "action_prohibited",
    "no_team",
    "team_disabled",
];

/// What is turned off after a refusal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Disable {
    Nothing,
    Connector,
    Notices,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// With the id Slack gave the message.
    Sent(Option<String>),
    /// It certainly did not arrive.
    Retry(Option<Duration>),
    /// It may have arrived, so it is not sent again.
    Uncertain,
    /// With a code of a fixed list, never words of the server.
    Failed(&'static str, Disable),
}

/// How long to wait after this many tries, or None when there are no more.
pub(crate) fn retry_delay(tries: i64, asked: Option<Duration>) -> Option<Duration> {
    if tries >= MAX_TRIES {
        return None;
    }
    let doubled = FIRST_RETRY.saturating_mul(1 << tries.clamp(1, 16).saturating_sub(1) as u32);
    Some(asked.unwrap_or_else(|| doubled.min(LONGEST_RETRY)))
}

fn known(list: &[&'static str], code: &str) -> Option<&'static str> {
    list.iter().copied().find(|known| *known == code)
}

pub(crate) fn post_message_outcome(status: u16, after: Option<Duration>, body: &str) -> Outcome {
    if status == 429 {
        return Outcome::Retry(after);
    }
    let Ok(body) = serde_json::from_str::<Value>(body) else {
        return Outcome::Uncertain;
    };
    match body["ok"].as_bool() {
        Some(true) => return Outcome::Sent(body["ts"].as_str().map(str::to_owned)),
        Some(false) => {}
        None => return Outcome::Uncertain,
    }
    let code = body["error"].as_str().unwrap_or_default();
    if code == "ratelimited" || code == "rate_limited" {
        Outcome::Retry(after)
    } else if let Some(code) = known(TOKEN_ERRORS, code) {
        Outcome::Failed(code, Disable::Connector)
    } else if let Some(code) = known(CHANNEL_ERRORS, code) {
        Outcome::Failed(code, Disable::Connector)
    } else if code == "message_limit_exceeded" {
        Outcome::Failed("message_limit_exceeded", Disable::Nothing)
    } else if UNCERTAIN_ERRORS.contains(&code) {
        Outcome::Uncertain
    } else {
        Outcome::Failed("refused", Disable::Nothing)
    }
}

pub(crate) fn webhook_outcome(status: u16, after: Option<Duration>, body: &str) -> Outcome {
    let body = body.trim();
    if status == 200 && body == "ok" {
        Outcome::Sent(None)
    } else if status == 429 {
        Outcome::Retry(after)
    } else if let Some(code) = known(WEBHOOK_ERRORS, body) {
        Outcome::Failed(code, Disable::Notices)
    } else if (400..500).contains(&status) {
        Outcome::Failed("refused", Disable::Nothing)
    } else {
        Outcome::Uncertain
    }
}

/// Where the requests go. Only tests use another place than [`Default`].
#[derive(Clone, Debug)]
pub(crate) struct SlackEndpoints {
    pub(crate) post_message: String,
    pub(crate) webhook_prefix: String,
}

impl Default for SlackEndpoints {
    fn default() -> Self {
        Self {
            post_message: "https://slack.com/api/chat.postMessage".to_owned(),
            webhook_prefix: "https://hooks.slack.com/services/".to_owned(),
        }
    }
}

/// Only an incoming webhook of Slack, written plainly.
pub(crate) fn is_slack_webhook(address: &str) -> bool {
    url::Url::parse(address).is_ok_and(|url| {
        url.as_str() == address
            && url.scheme() == "https"
            && url.host_str() == Some("hooks.slack.com")
            && url.port().is_none()
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none()
            && url.path().starts_with("/services/")
            && url.path().len() > "/services/".len()
    })
}

#[derive(Clone)]
pub(crate) struct SlackClient {
    endpoints: SlackEndpoints,
    http: reqwest::Client,
}

impl SlackClient {
    pub(crate) fn new(endpoints: SlackEndpoints) -> Option<Self> {
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(TIMEOUT)
            .build()
            .ok()?;
        Some(Self { endpoints, http })
    }

    pub(crate) async fn post_message(&self, token: &str, channel: &str, text: &str) -> Outcome {
        let request = self
            .http
            .post(&self.endpoints.post_message)
            .bearer_auth(token)
            .json(&json!({"channel": channel, "text": text}));
        send(request, post_message_outcome).await
    }

    pub(crate) async fn post_webhook(&self, address: &str, text: &str) -> Outcome {
        if !address.starts_with(&self.endpoints.webhook_prefix) {
            return Outcome::Failed("refused", Disable::Notices);
        }
        let request = self.http.post(address).json(&json!({"text": text}));
        send(request, webhook_outcome).await
    }
}

async fn send(
    request: reqwest::RequestBuilder,
    outcome: fn(u16, Option<Duration>, &str) -> Outcome,
) -> Outcome {
    let response = match request.send().await {
        Ok(response) => response,
        // Without a connection nothing left this computer.
        Err(error) if error.is_connect() => return Outcome::Retry(None),
        Err(error) if error.is_builder() => return Outcome::Failed("refused", Disable::Nothing),
        Err(_) => return Outcome::Uncertain,
    };
    let status = response.status().as_u16();
    let after = response
        .headers()
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse().ok())
        .map(Duration::from_secs);
    match response.text().await {
        Ok(body) => outcome(status, after, &body),
        Err(_) if status == 429 => Outcome::Retry(after),
        Err(_) => Outcome::Uncertain,
    }
}
