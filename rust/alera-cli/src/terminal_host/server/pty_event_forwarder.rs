use tokio::sync::mpsc::UnboundedSender;

use crate::terminal_host::session::PtyEvent;

use super::ServerCommand;

pub(super) fn forward_pty_event(
    inbox: &UnboundedSender<ServerCommand>,
    session_id: &str,
    instance_id: u64,
    event: PtyEvent,
) {
    let (handled, handled_rx) = std::sync::mpsc::sync_channel(0);
    if let Err(error) = inbox.send(ServerCommand::Pty {
        session_id: session_id.to_owned(),
        instance_id,
        event,
        handled,
    }) {
        // A fixture that drops the inbox never paints this output. Keep a
        // short copy so a conformance test can answer ConPTY and show what
        // the shell actually printed.
        #[cfg(test)]
        if let ServerCommand::Pty {
            event: PtyEvent::Output(data),
            ..
        } = error.0
        {
            record_discarded_pty_output(&data);
        }
        #[cfg(not(test))]
        let _ = error;
    } else {
        let _ = handled_rx.recv();
    }
}

#[cfg(test)]
const DISCARDED_PTY_OUTPUT_CAP: usize = 16 * 1024;

#[cfg(test)]
static DISCARDED_PTY_OUTPUT: std::sync::Mutex<Vec<u8>> = std::sync::Mutex::new(Vec::new());

#[cfg(test)]
fn discarded_output_lock() -> std::sync::MutexGuard<'static, Vec<u8>> {
    DISCARDED_PTY_OUTPUT
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
}

#[cfg(test)]
fn record_discarded_pty_output(data: &[u8]) {
    let mut buffer = discarded_output_lock();
    let room = DISCARDED_PTY_OUTPUT_CAP.saturating_sub(buffer.len());
    if room > 0 {
        buffer.extend_from_slice(&data[..data.len().min(room)]);
    }
}

#[cfg(test)]
pub(super) fn clear_discarded_pty_output() {
    discarded_output_lock().clear();
}

#[cfg(test)]
pub(super) fn discarded_pty_output() -> Vec<u8> {
    discarded_output_lock().clone()
}
