use crate::terminal_host::alera_account::CloudRequestError;
use std::time::Duration;
use tokio_tungstenite::tungstenite::Error;

#[derive(Debug, thiserror::Error)]
#[error("relay protocol or authorization was rejected")]
pub(super) struct RelayRejected;

/// The Relay closed the socket with a protocol or policy code. The next
/// connection asks for a new grant, so authorization is judged again.
#[derive(Debug, thiserror::Error)]
#[error("the relay closed the connection with code {0}")]
pub(super) struct RelayClosed(pub u16);

impl RelayClosed {
    /// The Relay also sends 1007 and 1008 when a read or a forward failed on
    /// its side. A frame that is too large (1009) would be too large again.
    pub(super) fn passes(&self) -> bool {
        matches!(self.0, 1007 | 1008)
    }
}

#[derive(Debug, thiserror::Error)]
#[error("a newer runtime replaced this relay connection")]
pub(super) struct RelayReplaced;

#[derive(Debug, thiserror::Error)]
#[error("relay Retry-After exceeds the supported deadline")]
pub(super) struct RelayRetryLimit;

pub(super) const MAX_RETRY_AFTER: Duration = Duration::from_secs(365 * 86400);

pub(super) fn retry_policy(error: &anyhow::Error) -> (&'static str, bool, Option<Duration>) {
    if let Some(cloud) = error.downcast_ref::<CloudRequestError>() {
        return (
            if cloud.is_permanent_authorization_failure() {
                "authorization_failed"
            } else {
                "cloud_unavailable"
            },
            !cloud.is_permanent_failure(),
            cloud.retry_after(),
        );
    }
    if error.is::<RelayReplaced>() {
        return ("connection_replaced", false, None);
    }
    if error.is::<RelayRetryLimit>() {
        return ("retry_after_exceeds_limit", false, None);
    }
    if let Some(closed) = error.downcast_ref::<RelayClosed>() {
        return ("protocol_rejected", closed.passes(), None);
    }
    if error.is::<RelayRejected>() {
        return ("protocol_rejected", false, None);
    }
    if let Some(Error::Http(response)) = error.downcast_ref::<Error>() {
        let status = response.status();
        let permanent =
            status.is_client_error() && status.as_u16() != 408 && status.as_u16() != 429;
        return (
            if permanent {
                "authorization_failed"
            } else {
                "transport_unavailable"
            },
            !permanent,
            (!permanent)
                .then(|| {
                    response
                        .headers()
                        .get("retry-after")
                        .and_then(|value| value.to_str().ok())
                        .and_then(crate::terminal_host::alera_account::parse_retry_after)
                })
                .flatten(),
        );
    }
    if matches!(
        error.downcast_ref::<Error>(),
        Some(Error::Url(_) | Error::Utf8(_))
    ) {
        return ("protocol_incompatible", false, None);
    }
    ("transport_unavailable", true, None)
}
