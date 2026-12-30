use super::client::ClientFrame;
use super::relay_send_window::{OutputPlaces, RelaySendWindow};
use std::sync::Arc;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

pub const RELAY_PEER_BYTES: usize = 4 * 1024 * 1024;
/// Room of one peer for putting fragmented requests together, apart from what it
/// is sent. Requests that wait for the Host take up to half of it, so there is
/// always room for the next one.
pub const RELAY_REQUEST_BYTES: usize = 2 * RELAY_ASSEMBLY_BYTES;
/// The largest encrypted Relay message.
pub const RELAY_ASSEMBLY_BYTES: usize = 1024 * 1024;
/// All peers together, whatever their own budgets still allow.
pub const RELAY_RUNTIME_BYTES: usize = 32 * 1024 * 1024;
/// Raw terminal bytes of one reply. As base64 inside JSON they fit the encrypted
/// Relay message of 1 MiB, and its 13 frames fit the 16 the Relay keeps for a
/// client.
pub const RELAY_RAW_SNAPSHOT_BYTES: usize = 448 * 1024;

#[derive(Clone, Debug)]
pub struct ClientBudget {
    peer: Arc<Semaphore>,
    requests: Arc<Semaphore>,
    exhausted: Arc<std::sync::atomic::AtomicBool>,
    runtime: Arc<Semaphore>,
    window: Arc<RelaySendWindow>,
}

#[derive(Debug)]
pub struct FrameReservation {
    _peer: OwnedSemaphorePermit,
    _runtime: OwnedSemaphorePermit,
    _places: Option<OutputPlaces>,
}

impl ClientBudget {
    pub fn new(runtime: Arc<Semaphore>) -> Self {
        Self {
            peer: Arc::new(Semaphore::new(RELAY_PEER_BYTES)),
            requests: Arc::new(Semaphore::new(RELAY_REQUEST_BYTES)),
            runtime,
            exhausted: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            window: Arc::default(),
        }
    }

    pub fn window(&self) -> &Arc<RelaySendWindow> {
        &self.window
    }

    pub fn disconnect(&self) {
        self.exhausted
            .store(true, std::sync::atomic::Ordering::Release);
    }
    pub fn is_exhausted(&self) -> bool {
        self.exhausted.load(std::sync::atomic::Ordering::Acquire)
    }

    pub fn reserve(&self, frame: ClientFrame) -> Result<ClientFrame, ClientFrame> {
        self.reserve_with(frame, None)
    }

    /// Terminal output is refused as well while too much of it is on its way.
    pub fn reserve_terminal(&self, frame: ClientFrame) -> Result<ClientFrame, ClientFrame> {
        let Some(places) = self.window.accept_output(message_bytes(&frame)) else {
            return Err(frame);
        };
        self.reserve_with(frame, Some(places))
    }

    fn reserve_with(
        &self,
        frame: ClientFrame,
        places: Option<OutputPlaces>,
    ) -> Result<ClientFrame, ClientFrame> {
        let bytes = frame_bytes(&frame).saturating_mul(2).saturating_add(256);
        let Some(reservation) = self.reserve_places(bytes, places) else {
            return Err(frame);
        };
        Ok(ClientFrame::Budgeted {
            reservation,
            frame: Box::new(frame),
        })
    }

    pub fn reserve_bytes(&self, bytes: usize) -> Option<Arc<FrameReservation>> {
        self.reserve_places(bytes, None)
    }

    /// Room for one fragmented request, or None when this peer has to go.
    ///
    /// Never wait for it: a waiting semaphore keeps every permit that is left,
    /// so all other peers would fail to reserve and be disconnected as well.
    pub fn reserve_assembly(&self) -> Option<Arc<FrameReservation>> {
        self.reserve_from(&self.requests, RELAY_ASSEMBLY_BYTES, None)
    }

    fn reserve_places(
        &self,
        bytes: usize,
        places: Option<OutputPlaces>,
    ) -> Option<Arc<FrameReservation>> {
        self.reserve_from(&self.peer, bytes, places)
    }

    fn reserve_from(
        &self,
        own: &Arc<Semaphore>,
        bytes: usize,
        places: Option<OutputPlaces>,
    ) -> Option<Arc<FrameReservation>> {
        let bytes = u32::try_from(bytes).ok()?;
        let peer = own.clone().try_acquire_many_owned(bytes).ok()?;
        let runtime = self.runtime.clone().try_acquire_many_owned(bytes).ok()?;
        Some(Arc::new(FrameReservation {
            _peer: peer,
            _runtime: runtime,
            _places: places,
        }))
    }
}

impl FrameReservation {
    pub fn shrink_to(&mut self, bytes: usize) {
        let peer_excess = self._peer.num_permits().saturating_sub(bytes);
        let runtime_excess = self._runtime.num_permits().saturating_sub(bytes);
        if peer_excess > 0 {
            drop(self._peer.split(peer_excess));
        }
        if runtime_excess > 0 {
            drop(self._runtime.split(runtime_excess));
        }
    }
}

/// The size of a terminal frame as JSON, the larger of its two forms.
fn message_bytes(frame: &ClientFrame) -> usize {
    let output =
        |session_id: &str, data: &[u8]| data.len().div_ceil(3) * 4 + string_bytes(session_id) + 128;
    match frame {
        ClientFrame::Output { session_id, data } => output(session_id, data),
        ClientFrame::SharedOutput(frame) => output(frame.session_id(), frame.data()),
        frame => frame_bytes(frame),
    }
}

fn frame_bytes(frame: &ClientFrame) -> usize {
    match frame {
        ClientFrame::Output { session_id, data } => session_id.len() + data.len(),
        ClientFrame::SharedOutput(frame) => {
            // The final reservation doubles this estimate. Account for both
            // lazy wire caches even if only the last queued peer retains them.
            frame
                .data()
                .len()
                .saturating_mul(2)
                .saturating_add(frame.session_id().len())
                .saturating_add(string_bytes(frame.session_id()))
        }
        ClientFrame::Json(value) => json_bytes(value),
        ClientFrame::SharedJson(frame) => frame.budget_bytes(),
        ClientFrame::OrderedControl { frame, .. }
        | ClientFrame::SequencedTerminal { frame, .. }
        | ClientFrame::Budgeted { frame, .. } => frame_bytes(frame),
        _ => 0,
    }
}

pub(super) fn json_bytes(value: &serde_json::Value) -> usize {
    // Conservative retained-memory estimate, including JSON escaping and map overhead.
    match value {
        serde_json::Value::String(value) => string_bytes(value) + 32,
        serde_json::Value::Array(values) => {
            values.iter().map(json_bytes).sum::<usize>() + values.len() * 32
        }
        serde_json::Value::Object(values) => values
            .iter()
            .map(|(key, value)| string_bytes(key) + 96 + json_bytes(value))
            .sum(),
        _ => 32,
    }
}

fn string_bytes(value: &str) -> usize {
    value
        .bytes()
        .map(|byte| match byte {
            b'"' | b'\\' | b'\n' | b'\r' | b'\t' | 8 | 12 => 2,
            0..=31 => 6,
            _ => 1,
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reservation_survives_clones_and_releases_when_the_last_owner_drops() {
        let runtime = Arc::new(Semaphore::new(RELAY_RUNTIME_BYTES));
        let budget = ClientBudget::new(runtime.clone());
        let frame = || ClientFrame::Output {
            session_id: "s".into(),
            data: vec![0; 1024 * 1024].into(),
        };
        let first = budget.reserve(frame()).unwrap();
        let clone = first.clone();
        assert!(budget.reserve(frame()).is_err());
        drop(first);
        assert!(budget.reserve(frame()).is_err());
        drop(clone);
        assert_eq!(runtime.available_permits(), RELAY_RUNTIME_BYTES);
        assert!(budget.reserve(frame()).is_ok());
    }
    #[test]
    fn shared_output_reservation_accounts_for_both_cached_wire_formats() {
        let runtime = Arc::new(Semaphore::new(RELAY_RUNTIME_BYTES));
        let a = ClientBudget::new(runtime.clone());
        let b = ClientBudget::new(runtime.clone());
        let shared = Arc::new(crate::terminal_host::frame_codec::SharedOutputFrame::new(
            "s".into(),
            bytes::Bytes::from(vec![0xff; 64 * 1024]),
        ));
        let frame = ClientFrame::SharedOutput(shared.clone());
        let first = a.reserve(frame.clone()).unwrap();
        let cost = RELAY_RUNTIME_BYTES - runtime.available_permits();
        let retained =
            shared.data().len() + shared.binary_frame().len() + shared.json_line().unwrap().len();
        assert!(cost >= retained);
        let second = b.reserve(frame).unwrap();
        assert_eq!(runtime.available_permits(), RELAY_RUNTIME_BYTES - 2 * cost);
        drop(first);
        assert_eq!(runtime.available_permits(), RELAY_RUNTIME_BYTES - cost);
        drop(second);
        assert_eq!(runtime.available_permits(), RELAY_RUNTIME_BYTES);
    }

    #[test]
    fn shared_broadcast_still_charges_each_relay_peer() {
        let runtime = Arc::new(Semaphore::new(RELAY_RUNTIME_BYTES));
        let a = ClientBudget::new(runtime.clone());
        let b = ClientBudget::new(runtime.clone());
        let value = serde_json::json!({"payload": "x\n\t\u{0000}\\\"".repeat(1024), "nested": [{"report":"中文"}]});
        let expected = json_bytes(&value).saturating_mul(2).saturating_add(256);
        let frame = ClientFrame::shared_json(value);
        let first = a.reserve(frame.clone()).unwrap();
        let cost = RELAY_RUNTIME_BYTES - runtime.available_permits();
        assert_eq!(cost, expected);
        let second = b.reserve(frame).unwrap();
        assert_eq!(runtime.available_permits(), RELAY_RUNTIME_BYTES - 2 * cost);
        drop(first);
        assert_eq!(runtime.available_permits(), RELAY_RUNTIME_BYTES - cost);
        drop(second);
        assert_eq!(runtime.available_permits(), RELAY_RUNTIME_BYTES);
    }

    #[test]
    fn relay_peers_cannot_exceed_the_shared_runtime_budget() {
        let runtime = Arc::new(Semaphore::new(RELAY_RUNTIME_BYTES));
        let peers = (0..9)
            .map(|_| ClientBudget::new(runtime.clone()))
            .collect::<Vec<_>>();
        let mut reservations = Vec::new();
        for peer in peers.iter().take(8) {
            reservations.push(peer.reserve_bytes(RELAY_PEER_BYTES).unwrap());
        }
        assert!(peers[8].reserve_bytes(1).is_none());
        assert_eq!(runtime.available_permits(), 0);
        reservations.pop();
        assert!(peers[8].reserve_bytes(RELAY_PEER_BYTES).is_some());
    }

    #[test]
    fn a_large_request_does_not_compete_with_waiting_output() {
        let runtime = Arc::new(Semaphore::new(RELAY_RUNTIME_BYTES));
        let budget = ClientBudget::new(runtime.clone());
        let output = budget.reserve_bytes(RELAY_PEER_BYTES - 1024).unwrap();
        let mut waiting = budget.reserve_assembly().unwrap();
        // The next fragments and small replies still find room meanwhile.
        assert!(budget.reserve_bytes(1024).is_some());
        // The largest request may wait while the next one is put together.
        Arc::get_mut(&mut waiting)
            .unwrap()
            .shrink_to(RELAY_ASSEMBLY_BYTES);
        let next = budget.reserve_assembly().unwrap();
        // One peer cannot take more than its two budgets.
        assert!(budget.reserve_assembly().is_none());
        assert_eq!(
            RELAY_RUNTIME_BYTES - runtime.available_permits(),
            RELAY_PEER_BYTES - 1024 + RELAY_REQUEST_BYTES
        );
        drop((output, waiting, next));
        assert_eq!(runtime.available_permits(), RELAY_RUNTIME_BYTES);
        assert_eq!(budget.peer.available_permits(), RELAY_PEER_BYTES);
        assert_eq!(budget.requests.available_permits(), RELAY_REQUEST_BYTES);
    }

    #[test]
    fn a_request_without_shared_room_takes_nothing_from_other_peers() {
        let runtime = Arc::new(Semaphore::new(RELAY_RUNTIME_BYTES));
        let peer = || ClientBudget::new(runtime.clone());
        let mut held = Vec::new();
        for _ in 0..7 {
            held.push(peer().reserve_bytes(RELAY_PEER_BYTES).unwrap());
        }
        held.push(
            peer()
                .reserve_bytes(RELAY_PEER_BYTES - RELAY_ASSEMBLY_BYTES / 2)
                .unwrap(),
        );
        let (refused, other) = (peer(), peer());
        assert!(refused.reserve_assembly().is_none());
        assert_eq!(runtime.available_permits(), RELAY_ASSEMBLY_BYTES / 2);
        assert_eq!(refused.requests.available_permits(), RELAY_REQUEST_BYTES);
        let reply = other.reserve(ClientFrame::Json(serde_json::json!({"ok":true})));
        assert!(reply.is_ok());
        assert!(!other.is_exhausted());
        drop((reply, held));
        assert_eq!(runtime.available_permits(), RELAY_RUNTIME_BYTES);
        assert!(refused.reserve_assembly().is_some());
    }

    #[test]
    fn many_peers_cannot_put_together_more_than_the_shared_budget() {
        let runtime = Arc::new(Semaphore::new(RELAY_RUNTIME_BYTES));
        let peers = (0..40)
            .map(|_| ClientBudget::new(runtime.clone()))
            .collect::<Vec<_>>();
        let held = peers
            .iter()
            .filter_map(ClientBudget::reserve_assembly)
            .collect::<Vec<_>>();
        assert_eq!(held.len(), RELAY_RUNTIME_BYTES / RELAY_ASSEMBLY_BYTES);
        assert_eq!(runtime.available_permits(), 0);
        drop(held);
        assert_eq!(runtime.available_permits(), RELAY_RUNTIME_BYTES);
    }
}
