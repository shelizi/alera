//! Delivering PTY output to the clients attached to a session, and putting a
//! client that fell behind back in sync.
//!
//! A client falls behind two ways: it asked to be paused because its terminal
//! went off screen, or its bounded queue filled up and frames were dropped.
//! Both are served the same way, from the delivery cursor the host keeps per
//! client, so neither costs a replay of the whole scrollback.

use super::terminal_traffic_tally::{self as traffic, TerminalTraffic};
use super::*;
use crate::terminal_host::client_budget::RELAY_RAW_SNAPSHOT_BYTES;
use crate::terminal_host::relay_send_window::RELAY_OUTPUT_PIECE_BYTES;

impl ServerActor {
    pub(super) fn flush_output_batch(&mut self, session_id: &str) {
        let broadcast = self.sessions.get_mut(session_id).and_then(|session| {
            let batch = session.flush_output_batch()?;
            Some((batch.data, session.output_clients()))
        });
        if let Some((data, clients)) = broadcast {
            if clients.is_empty() {
                return;
            }
            let data = bytes::Bytes::from(data);
            // Keep the common single-client path allocation-free beyond its
            // raw frame. Only broadcasts need the shared wire caches.
            let bytes = data.len();
            if clients.len() == 1 {
                let sent = self.send_terminal_output(
                    session_id,
                    clients[0],
                    ClientFrame::Output {
                        session_id: session_id.to_string(),
                        data,
                    },
                );
                if sent {
                    self.note_traffic(TerminalTraffic::Live, clients[0], bytes);
                }
            } else {
                let frame =
                    std::sync::Arc::new(crate::terminal_host::frame_codec::SharedOutputFrame::new(
                        session_id.to_string(),
                        data,
                    ));
                for client_id in clients {
                    let sent = self.send_terminal_output(
                        session_id,
                        client_id,
                        ClientFrame::SharedOutput(frame.clone()),
                    );
                    if sent {
                        self.note_traffic(TerminalTraffic::Live, client_id, bytes);
                    }
                }
            }
        }
    }

    /// Returns whether the client's queue accepted the frame. Only an accepted
    /// frame advances that client's delivery cursor, so a drop stays visible to
    /// the next resume instead of being silently skipped.
    pub(super) fn send_terminal_output(
        &mut self,
        session_id: &str,
        client_id: u64,
        frame: ClientFrame,
    ) -> bool {
        let bytes = match &frame {
            ClientFrame::Output { data, .. } => data.len(),
            ClientFrame::SharedOutput(frame) => frame.data().len(),
            _ => 0,
        };
        let result = self
            .clients
            .get(&client_id)
            .map(|client| client.handle.try_send_terminal(frame));
        match result {
            Some(Ok(())) => {
                if let Some(session) = self.sessions.get_mut(session_id) {
                    session.advance_delivered_output_cursor(client_id, bytes);
                }
                return true;
            }
            Some(Err(TrySendError::Full(_))) => {
                let newly_backpressured = self
                    .sessions
                    .get_mut(session_id)
                    .is_some_and(|session| session.mark_output_backpressured(client_id));
                if newly_backpressured {
                    self.spawn_output_resync_timer(session_id.to_string(), client_id);
                }
            }
            Some(Err(TrySendError::Closed(_))) | None => {
                self.disconnect_client_soon(client_id, DisconnectReason::TransportWriteFailed);
            }
        }
        false
    }

    pub(super) fn set_output_paused_for_client(
        &mut self,
        session_id: &str,
        client_id: u64,
        paused: bool,
    ) -> Value {
        if !paused {
            return self.resume_output_for_client(session_id, client_id);
        }
        let output_cursor = self.sessions.get_mut(session_id).and_then(|session| {
            session.set_output_paused(client_id, true);
            session.delivered_output_cursor(client_id)
        });
        json!({ "outputCursor": output_cursor })
    }

    /// Resumes delivery for one client and sends only what it missed.
    ///
    /// The missed bytes go out on the terminal lane ahead of the unpause, not
    /// in the request's reply: the reply travels on the control lane and the
    /// writer drains terminal frames first, so bytes returned inline can land
    /// after output that came later. On the terminal lane the order is the
    /// lane's, and the bytes reach the client's per-session decoder like any
    /// other output, so a code point split at the pause boundary still joins up.
    pub(super) fn resume_output_for_client(&mut self, session_id: &str, client_id: u64) -> Value {
        if self.is_relay_client(client_id) {
            return match self.catch_up_relay_client(session_id, client_id) {
                Some(resumed) => json!({ "delta": true, "resumed": resumed }),
                None => self.resend_output_snapshot(session_id, client_id),
            };
        }
        let missed = self.sessions.get(session_id).and_then(|session| {
            let (base_cursor, end_cursor) = session.output_stream_range();
            match session.delivered_output_cursor(client_id) {
                Some(cursor) if (base_cursor..=end_cursor).contains(&cursor) => {
                    Some(session.buffer.slice_from((cursor - base_cursor) as usize))
                }
                // No recorded cursor, or the ring already dropped the gap:
                // nothing short of a full snapshot can resynchronise this
                // client, and guessing would splice unrelated bytes together.
                _ => None,
            }
        });
        let Some(data) = missed else {
            return self.resend_output_snapshot(session_id, client_id);
        };
        let bytes = data.len();
        let accepted = data.is_empty()
            || self.send_terminal_output(
                session_id,
                client_id,
                ClientFrame::Output {
                    session_id: session_id.to_string(),
                    data: data.into(),
                },
            );
        if accepted {
            if bytes > 0 {
                self.note_traffic(TerminalTraffic::Delta, client_id, bytes);
            }
            if let Some(session) = self.sessions.get_mut(session_id) {
                session.set_output_paused(client_id, false);
            }
        }
        // When it was not accepted the client stays paused and keeps its
        // cursor, and the resync timer the failed send armed asks it to retry.
        json!({ "delta": true, "resumed": accepted })
    }

    pub(super) fn note_traffic(&self, kind: TerminalTraffic, client_id: u64, bytes: usize) {
        traffic::note(kind, bytes, self.is_relay_client(client_id));
    }

    /// Counts the snapshot a reply carries, when it carries one.
    pub(super) fn note_snapshot(&self, client_id: u64, reply: &Value) {
        if let Some(snapshot) = reply.get("snapshotBase64").and_then(Value::as_str) {
            self.note_traffic(TerminalTraffic::Snapshot, client_id, snapshot.len());
        }
    }

    fn is_relay_client(&self, client_id: u64) -> bool {
        self.clients
            .get(&client_id)
            .is_some_and(|client| client.relay_client_id.is_some())
    }

    /// Sends a Relay client what it missed in pieces, as far as it has room, and
    /// resumes it after the last one. Returns whether it got everything, or None
    /// when only a snapshot helps. The output batch has to be flushed before.
    ///
    /// `outputCatchUp` comes before and after the stale part. Clients that do
    /// not know the event ignore it.
    fn catch_up_relay_client(&mut self, session_id: &str, client_id: u64) -> Option<bool> {
        loop {
            let session = self.sessions.get_mut(session_id)?;
            let (base, end) = session.output_stream_range();
            let cursor = session
                .delivered_output_cursor(client_id)
                .filter(|cursor| (base..=end).contains(cursor))?;
            let missed = (end - cursor) as usize;
            if missed > RELAY_RAW_SNAPSHOT_BYTES {
                return None;
            }
            // Nothing is stale any more once the client has everything.
            let stale = session.stale_output_end().min(end).saturating_sub(cursor) as usize;
            if session.sends_stale_output(client_id) != (stale > 0) {
                let mark = event(
                    "outputCatchUp",
                    json!({ "sessionId": session_id, "active": stale > 0 }),
                );
                if !self.send_terminal_output(session_id, client_id, mark.into()) {
                    return Some(false);
                }
                self.sessions
                    .get_mut(session_id)?
                    .set_sends_stale_output(client_id, stale > 0);
                continue;
            }
            if missed == 0 {
                session.set_output_paused(client_id, false);
                return Some(true);
            }
            let start = (cursor - base) as usize;
            let length = if stale > 0 { stale } else { missed };
            let piece = session
                .buffer
                .slice_range(start, start + length.min(RELAY_OUTPUT_PIECE_BYTES));
            let bytes = piece.len();
            let frame = ClientFrame::Output {
                session_id: session_id.to_string(),
                data: piece.into(),
            };
            if !self.send_terminal_output(session_id, client_id, frame) {
                return Some(false);
            }
            self.note_traffic(TerminalTraffic::Delta, client_id, bytes);
        }
    }

    /// How much raw history one reply may carry to this client. A Relay peer
    /// whose reply exceeds one message is disconnected, and would then ask for
    /// the same oversized snapshot on every reconnect.
    pub(super) fn raw_snapshot_bytes(&self, client_id: u64) -> usize {
        let configured = self.config.restore_snapshot_bytes as usize;
        match self.clients.get(&client_id) {
            Some(client) if client.relay_client_id.is_some() => {
                configured.min(RELAY_RAW_SNAPSHOT_BYTES)
            }
            _ => configured,
        }
    }

    fn resend_output_snapshot(&mut self, session_id: &str, client_id: u64) -> Value {
        let restore_bytes = self.raw_snapshot_bytes(client_id);
        let Some(session) = self.sessions.get_mut(session_id) else {
            return json!({});
        };
        session.set_output_paused(client_id, false);
        // The client drops the mark together with what the snapshot replaces.
        session.set_sends_stale_output(client_id, false);
        let (_, end_cursor) = session.output_stream_range();
        session.set_delivered_output_cursor(client_id, end_cursor);
        let mut payload = session.restore_payload(restore_bytes);
        payload["delta"] = json!(false);
        self.note_snapshot(client_id, &payload);
        payload
    }

    pub(super) fn handle_output_resync_tick(&mut self, session_id: String, client_id: u64) {
        if !self
            .sessions
            .get(&session_id)
            .is_some_and(|session| session.output_resync_pending(client_id))
        {
            return;
        }
        // Asking a Relay client first would leave a slow line idle for a round
        // trip after every few pieces.
        if self.is_relay_client(client_id) {
            let has_room = self
                .clients
                .get(&client_id)
                .is_some_and(|client| client.handle.has_output_room());
            if has_room {
                self.flush_output_batch(&session_id);
            }
            if !has_room || self.catch_up_relay_client(&session_id, client_id) == Some(false) {
                self.spawn_output_resync_timer(session_id, client_id);
                return;
            }
            if !self
                .sessions
                .get(&session_id)
                .is_some_and(|session| session.output_resync_pending(client_id))
            {
                return;
            }
        }
        let frame = event("outputResyncRequired", json!({ "sessionId": session_id }));
        let result = self
            .clients
            .get(&client_id)
            .map(|client| client.handle.try_send_terminal(frame.into()));
        match result {
            Some(Ok(())) => {
                if let Some(session) = self.sessions.get_mut(&session_id) {
                    session.mark_output_resync_sent(client_id);
                }
            }
            Some(Err(TrySendError::Full(_))) => {
                self.spawn_output_resync_timer(session_id, client_id);
            }
            Some(Err(TrySendError::Closed(_))) | None => {
                if let Some(session) = self.sessions.get_mut(&session_id) {
                    session.mark_output_resync_sent(client_id);
                }
                self.disconnect_client_soon(client_id, DisconnectReason::TransportWriteFailed);
            }
        }
    }
}
