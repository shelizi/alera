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
    if inbox
        .send(ServerCommand::Pty {
            session_id: session_id.to_owned(),
            instance_id,
            event,
            handled,
        })
        .is_ok()
    {
        let _ = handled_rx.recv();
    }
}
