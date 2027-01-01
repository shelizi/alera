//! Why a client socket could not be written, as a fixed word: the error text of
//! a socket may name the device or the address.

use std::io::ErrorKind;
use tokio_tungstenite::tungstenite;

use super::log_repeats;

pub(super) fn io_cause(error: &std::io::Error) -> &'static str {
    match error.kind() {
        ErrorKind::BrokenPipe
        | ErrorKind::ConnectionReset
        | ErrorKind::ConnectionAborted
        | ErrorKind::NotConnected => "peer_closed",
        ErrorKind::TimedOut => "timeout",
        _ => "io_error",
    }
}

pub(super) fn websocket_cause(error: &anyhow::Error) -> &'static str {
    match error.downcast_ref::<tungstenite::Error>() {
        Some(tungstenite::Error::Io(error)) => io_cause(error),
        Some(tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed) => {
            "peer_closed"
        }
        Some(tungstenite::Error::WriteBufferFull(_)) => "queue_full",
        _ => "protocol_error",
    }
}

pub(super) fn log_write_failure(client_id: u64, cause: &'static str) {
    match log_repeats::admit("client_write_failed", cause) {
        Some(repeats) => tracing::info!(client_id, cause, repeats, "client write failed"),
        None => tracing::debug!(client_id, cause, "client write failed"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_write_failure_is_named_without_its_text() {
        let reset = std::io::Error::new(ErrorKind::ConnectionReset, "10.0.0.1 reset");
        assert_eq!(io_cause(&reset), "peer_closed");
        let closed = anyhow::Error::from(tungstenite::Error::AlreadyClosed);
        assert_eq!(websocket_cause(&closed), "peer_closed");
        assert_eq!(websocket_cause(&anyhow::anyhow!("other")), "protocol_error");
    }
}
