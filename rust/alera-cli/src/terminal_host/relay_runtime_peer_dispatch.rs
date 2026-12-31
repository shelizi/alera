use super::super::server::{AccessDesk, ServerCommand};
use super::client_budget::{FrameReservation, RELAY_ASSEMBLY_BYTES, RELAY_REQUEST_BYTES};
use crate::terminal_host::client::{ClientFrame, ClientHandle};
use crate::terminal_host::relay_send_window::RelaySendWindow;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{
    mpsc::{Receiver, Sender},
    oneshot, OwnedSemaphorePermit, Semaphore,
};

pub(super) const MAX_OUTSTANDING_HOST_REQUESTS: usize = 32;
// The worker may hold one request and the reader may hold one while backpressured.
pub(super) const HOST_REQUEST_QUEUE_CAPACITY: usize = MAX_OUTSTANDING_HOST_REQUESTS - 2;
const MAX_PENDING_HOST_REQUEST_BYTES: usize = RELAY_ASSEMBLY_BYTES;
// Queued requests leave room in the request budget for one more assembly.
pub(super) const HOST_REQUEST_QUEUE_PERMITS_BYTES: usize =
    RELAY_REQUEST_BYTES - MAX_PENDING_HOST_REQUEST_BYTES;

pub(super) struct QueuedHostRequest {
    line: String,
    _reservation: Arc<FrameReservation>,
    _queue_bytes: OwnedSemaphorePermit,
}

pub(super) fn authorization_deadline(
    lifetime: &super::socket_writer::PeerLifetime,
) -> tokio::time::Instant {
    let expiration = chrono::DateTime::<chrono::Utc>::from_timestamp(
        lifetime
            .expires_at
            .load(std::sync::atomic::Ordering::Acquire),
        0,
    );
    let remaining = expiration
        .and_then(|expiration| {
            expiration
                .signed_duration_since(chrono::Utc::now())
                .to_std()
                .ok()
        })
        .unwrap_or_default();
    tokio::time::Instant::now() + remaining
}

async fn queue_host_request(
    sender: Sender<QueuedHostRequest>,
    byte_budget: Arc<Semaphore>,
    line: String,
    reservation: Arc<FrameReservation>,
) -> anyhow::Result<()> {
    let bytes = line.len().max(1);
    if bytes > MAX_PENDING_HOST_REQUEST_BYTES {
        anyhow::bail!("relay request exceeds queue byte limit");
    }
    let queue_bytes = byte_budget.acquire_many_owned(bytes as u32).await?;
    sender
        .send(QueuedHostRequest {
            line,
            _reservation: reservation,
            _queue_bytes: queue_bytes,
        })
        .await
        .map_err(|_| anyhow::anyhow!("relay request queue stopped"))
}

pub(super) async fn queue_host_request_or_stop(
    sender: Sender<QueuedHostRequest>,
    byte_budget: Arc<Semaphore>,
    line: String,
    reservation: Arc<FrameReservation>,
    lifetime: &super::socket_writer::PeerLifetime,
) -> anyhow::Result<()> {
    if !lifetime.valid() {
        anyhow::bail!("relay authorization expired");
    }
    tokio::select! {
        _ = lifetime.wait_stopped() => anyhow::bail!("relay peer stopped"),
        _ = tokio::time::sleep_until(authorization_deadline(lifetime)) => {
            anyhow::bail!("relay authorization expired");
        }
        result = queue_host_request(sender, byte_budget, line, reservation) => result,
    }
}

pub(super) async fn forward_host_requests(
    mut requests: Receiver<QueuedHostRequest>,
    inbox: tokio::sync::mpsc::UnboundedSender<ServerCommand>,
    generation: u64,
    id: u64,
    lifetime: Arc<super::socket_writer::PeerLifetime>,
) {
    while let Some(request) = requests.recv().await {
        if !lifetime.valid() {
            return;
        }
        let expires_at = lifetime
            .expires_at
            .load(std::sync::atomic::Ordering::Acquire);
        if expires_at <= chrono::Utc::now().timestamp() {
            return;
        }
        let (accepted, processed) = oneshot::channel();
        if inbox
            .send(ServerCommand::RelayClientLine {
                generation,
                id,
                line: request.line,
                accepted,
                expires_at,
            })
            .is_err()
            || processed.await.is_err()
        {
            return;
        }
    }
}

pub(super) fn handle_immediate_request(
    request: &serde_json::Value,
    line: &str,
    desk: &Arc<AccessDesk>,
    client_id: u64,
    handle: &ClientHandle,
    window: &RelaySendWindow,
) -> anyhow::Result<bool> {
    if window.take_answer(request) {
        // The client logs a warning when its request stays unanswered.
        handle.send_control(ClientFrame::Json(serde_json::json!({
            "id": request["id"],
            "ok": true,
            "payload": { "delta": true, "resumed": true }
        })))?;
        return Ok(true);
    }
    Ok(desk.ask(client_id, line))
}

#[cfg(test)]
mod tests {
    use super::super::client_budget::ClientBudget;
    use super::super::socket_writer;
    use super::*;
    use alera_core::management_acp::ManagementProvider;
    use alera_core::runtime::ManagementMobileAccess;
    use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU16};

    fn reservation() -> Arc<FrameReservation> {
        ClientBudget::new(Arc::new(Semaphore::new(1024 * 1024)))
            .reserve_bytes(64)
            .unwrap()
    }

    fn lifetime(expires_at: i64) -> Arc<socket_writer::PeerLifetime> {
        Arc::new(socket_writer::PeerLifetime {
            alive: AtomicBool::new(true),
            expires_at: AtomicI64::new(expires_at),
            announce_connection: AtomicBool::new(false),
            connection_id: std::sync::Mutex::new(None),
            close_code: AtomicU16::new(1013),
            stopped: tokio::sync::Notify::new(),
        })
    }

    async fn receive_json(
        frames: &mut tokio::sync::mpsc::UnboundedReceiver<ClientFrame>,
    ) -> serde_json::Value {
        let frame = tokio::time::timeout(Duration::from_secs(2), frames.recv())
            .await
            .expect("the direct request is answered promptly")
            .unwrap();
        match frame {
            ClientFrame::OrderedControl { frame, .. } => match *frame {
                ClientFrame::Json(value) => value,
                other => panic!("expected a JSON response, got {other:?}"),
            },
            ClientFrame::Json(value) => value,
            _ => panic!("expected a JSON response"),
        }
    }

    async fn mobile_access_desk() -> (
        tempfile::TempDir,
        Arc<AccessDesk>,
        ClientHandle,
        tokio::sync::mpsc::UnboundedReceiver<ClientFrame>,
    ) {
        let directory = tempfile::tempdir().unwrap();
        let store = alera_core::runtime::RuntimeStore::open_for_test(directory.path())
            .await
            .unwrap();
        let mut preferences = store.management_preferences().await.unwrap();
        preferences.preferences.mobile_access = ManagementMobileAccess::Control;
        preferences.preferences.adapter_paths.clear();
        let saved = store
            .compare_and_set_management_preferences(preferences.revision, preferences.preferences)
            .await
            .unwrap();
        let desk = Arc::new(AccessDesk::default());
        desk.test_found(saved.revision, vec![ManagementProvider::Codex]);
        let (handle, frames) = ClientHandle::test_channels();
        desk.test_admit(42, handle.clone(), store);
        (directory, desk, handle, frames)
    }

    #[tokio::test]
    async fn direct_relay_replies_do_not_wait_for_a_slow_host_request() {
        let (_directory, desk, handle, mut responses) = mobile_access_desk().await;
        let window = Arc::new(RelaySendWindow::default());
        let (inbox, mut host_requests) = tokio::sync::mpsc::unbounded_channel();
        let (requests, request_receiver) = tokio::sync::mpsc::channel(HOST_REQUEST_QUEUE_CAPACITY);
        let lifetime = lifetime(chrono::Utc::now().timestamp() + 120);
        let worker = tokio::spawn(forward_host_requests(
            request_receiver,
            inbox,
            7,
            42,
            lifetime,
        ));
        let queue_bytes = Arc::new(Semaphore::new(HOST_REQUEST_QUEUE_PERMITS_BYTES));
        queue_host_request(
            requests.clone(),
            queue_bytes,
            serde_json::json!({"id":99,"type":"slow","payload":{}}).to_string(),
            reservation(),
        )
        .await
        .unwrap();
        let Some(ServerCommand::RelayClientLine {
            line,
            accepted: slow_request_done,
            ..
        }) = host_requests.recv().await
        else {
            panic!("the slow request reaches the Host");
        };
        assert!(line.contains("\"slow\""));
        assert!(host_requests.try_recv().is_err());

        let receipt = window.ask();
        assert!(handle_immediate_request(
            &serde_json::json!({"id": 1, "type": "setOutputPaused", "payload": receipt["payload"]}),
            "",
            &desk,
            42,
            &handle,
            &window,
        )
        .unwrap());
        assert_eq!(receive_json(&mut responses).await["id"], 1);

        assert!(handle_immediate_request(
            &serde_json::json!({"id": 2, "type": "mobile.management.access", "payload": {}}),
            r#"{"id":2,"type":"mobile.management.access","payload":{}}"#,
            &desk,
            42,
            &handle,
            &window,
        )
        .unwrap());
        let access = receive_json(&mut responses).await;
        assert_eq!(access["id"], 2);
        assert_eq!(access["payload"]["mode"], "control");
        slow_request_done.send(()).unwrap();
        worker.abort();
    }

    #[tokio::test]
    async fn queued_host_request_uses_the_renewed_expiry_at_forward_time() {
        let (inbox, mut host_requests) = tokio::sync::mpsc::unbounded_channel();
        let (requests, request_receiver) = tokio::sync::mpsc::channel(HOST_REQUEST_QUEUE_CAPACITY);
        let initial_expiry = chrono::Utc::now().timestamp() + 120;
        let lifetime = lifetime(initial_expiry);
        let worker = tokio::spawn(forward_host_requests(
            request_receiver,
            inbox,
            7,
            42,
            lifetime.clone(),
        ));
        let byte_budget = Arc::new(Semaphore::new(HOST_REQUEST_QUEUE_PERMITS_BYTES));
        queue_host_request(
            requests.clone(),
            byte_budget.clone(),
            "slow request".into(),
            reservation(),
        )
        .await
        .unwrap();
        let Some(ServerCommand::RelayClientLine {
            line: slow_line,
            accepted: slow_done,
            ..
        }) = host_requests.recv().await
        else {
            panic!("the slow request reaches the Host");
        };
        assert_eq!(slow_line, "slow request");

        queue_host_request(
            requests,
            byte_budget,
            "queued before renewal".into(),
            reservation(),
        )
        .await
        .unwrap();
        let renewed_expiry = initial_expiry + 600;
        lifetime
            .expires_at
            .store(renewed_expiry, std::sync::atomic::Ordering::Release);
        slow_done.send(()).unwrap();

        let Some(ServerCommand::RelayClientLine {
            line,
            expires_at,
            accepted,
            ..
        }) = host_requests.recv().await
        else {
            panic!("the queued request reaches the Host");
        };
        assert_eq!(line, "queued before renewal");
        assert_eq!(expires_at, renewed_expiry);
        accepted.send(()).unwrap();
        worker.abort();
    }

    #[tokio::test]
    async fn queued_requests_survive_renewal_once_each_without_loss_or_duplication() {
        let (inbox, mut host_requests) = tokio::sync::mpsc::unbounded_channel();
        let (requests, request_receiver) = tokio::sync::mpsc::channel(HOST_REQUEST_QUEUE_CAPACITY);
        let initial_expiry = chrono::Utc::now().timestamp() + 120;
        let lifetime = lifetime(initial_expiry);
        let worker = tokio::spawn(forward_host_requests(
            request_receiver,
            inbox,
            7,
            42,
            lifetime.clone(),
        ));
        let byte_budget = Arc::new(Semaphore::new(HOST_REQUEST_QUEUE_PERMITS_BYTES));
        for line in ["in-flight", "before-1", "before-2"] {
            queue_host_request(
                requests.clone(),
                byte_budget.clone(),
                line.into(),
                reservation(),
            )
            .await
            .unwrap();
        }
        let Some(ServerCommand::RelayClientLine {
            line: slow_line,
            accepted: slow_done,
            ..
        }) = host_requests.recv().await
        else {
            panic!("the in-flight request reaches the Host");
        };
        assert_eq!(slow_line, "in-flight");

        let renewed_expiry = initial_expiry + 600;
        lifetime
            .expires_at
            .store(renewed_expiry, std::sync::atomic::Ordering::Release);
        queue_host_request(requests, byte_budget, "after-1".into(), reservation())
            .await
            .unwrap();
        slow_done.send(()).unwrap();

        for expected in ["before-1", "before-2", "after-1"] {
            let Some(ServerCommand::RelayClientLine {
                line,
                expires_at,
                accepted,
                ..
            }) = host_requests.recv().await
            else {
                panic!("queued request {expected} reaches the Host");
            };
            assert_eq!(line, expected);
            assert_eq!(expires_at, renewed_expiry);
            accepted.send(()).unwrap();
        }
        worker.await.unwrap();
        assert!(host_requests.recv().await.is_none());
    }

    #[tokio::test]
    async fn several_fragmented_requests_shrink_reservations_and_arrive_in_order() {
        use crate::terminal_host::relay_wire::{fragment, FragmentReassembler};

        let budget = ClientBudget::new(Arc::new(Semaphore::new(32 * 1024 * 1024)));
        let (inbox, mut host_requests) = tokio::sync::mpsc::unbounded_channel();
        let (requests, request_receiver) = tokio::sync::mpsc::channel(HOST_REQUEST_QUEUE_CAPACITY);
        let lifetime = lifetime(chrono::Utc::now().timestamp() + 120);
        let worker = tokio::spawn(forward_host_requests(
            request_receiver,
            inbox,
            7,
            42,
            lifetime,
        ));
        let queue_bytes = Arc::new(Semaphore::new(HOST_REQUEST_QUEUE_PERMITS_BYTES));
        queue_host_request(
            requests.clone(),
            queue_bytes.clone(),
            "slow request".into(),
            budget.reserve_bytes(256 * 1024).unwrap(),
        )
        .await
        .unwrap();
        let Some(ServerCommand::RelayClientLine {
            line: slow_line,
            accepted: slow_done,
            ..
        }) = host_requests.recv().await
        else {
            panic!("the slow request reaches the Host");
        };
        assert_eq!(slow_line, "slow request");

        let lines = (0..3)
            .map(|index| format!("fragmented request {index}:{}", "x".repeat(64 * 1024)))
            .collect::<Vec<_>>();
        for line in &lines {
            let mut reassembler = FragmentReassembler::default();
            let fragments = fragment(line.as_bytes()).unwrap();
            let mut assembly = None;
            let mut assembled = None;
            for fragment in fragments {
                let message = reassembler.accept(&fragment).unwrap();
                if message.is_none() && assembly.is_none() {
                    assembly = Some(budget.reserve_assembly().unwrap());
                }
                if message.is_some() {
                    assembled = message;
                }
            }
            let line = String::from_utf8(assembled.unwrap()).unwrap();
            let mut reservation = assembly.unwrap();
            Arc::get_mut(&mut reservation)
                .expect("the assembly reservation has one owner")
                .shrink_to(line.len());
            queue_host_request(requests.clone(), queue_bytes.clone(), line, reservation)
                .await
                .unwrap();
        }
        let outbound_data = budget.reserve_bytes(3 * 1024 * 1024 + 512 * 1024).unwrap();
        let next_assembly = budget.reserve_assembly();
        assert!(next_assembly.is_some());
        drop((outbound_data, next_assembly));

        slow_done.send(()).unwrap();
        for expected in lines {
            let Some(ServerCommand::RelayClientLine { line, accepted, .. }) =
                host_requests.recv().await
            else {
                panic!("a queued fragmented request reaches the Host");
            };
            assert_eq!(line, expected);
            accepted.send(()).unwrap();
        }
        worker.abort();
    }

    #[tokio::test]
    async fn ordinary_relay_requests_reach_the_host_in_fifo_order() {
        let (inbox, mut host_requests) = tokio::sync::mpsc::unbounded_channel();
        let (requests, request_receiver) = tokio::sync::mpsc::channel(HOST_REQUEST_QUEUE_CAPACITY);
        let lifetime = lifetime(chrono::Utc::now().timestamp() + 120);
        let worker = tokio::spawn(forward_host_requests(
            request_receiver,
            inbox,
            7,
            42,
            lifetime,
        ));
        let byte_budget = Arc::new(Semaphore::new(HOST_REQUEST_QUEUE_PERMITS_BYTES));
        for line in ["first", "second"] {
            queue_host_request(
                requests.clone(),
                byte_budget.clone(),
                line.into(),
                reservation(),
            )
            .await
            .unwrap();
        }
        let Some(ServerCommand::RelayClientLine {
            line: first,
            accepted: first_done,
            ..
        }) = host_requests.recv().await
        else {
            panic!("the first request reaches the Host");
        };
        assert_eq!(first, "first");
        assert!(host_requests.try_recv().is_err());
        first_done.send(()).unwrap();
        let Some(ServerCommand::RelayClientLine {
            line: second,
            accepted: second_done,
            ..
        }) = host_requests.recv().await
        else {
            panic!("the second request reaches the Host");
        };
        assert_eq!(second, "second");
        second_done.send(()).unwrap();
        worker.abort();
    }

    #[tokio::test]
    async fn a_full_relay_request_queue_stops_further_reads() {
        let (requests, mut request_receiver) =
            tokio::sync::mpsc::channel(HOST_REQUEST_QUEUE_CAPACITY);
        let byte_budget = Arc::new(Semaphore::new(HOST_REQUEST_QUEUE_PERMITS_BYTES));
        for index in 0..HOST_REQUEST_QUEUE_CAPACITY {
            queue_host_request(
                requests.clone(),
                byte_budget.clone(),
                format!("request-{index}"),
                reservation(),
            )
            .await
            .unwrap();
        }
        let enqueue =
            queue_host_request(requests, byte_budget, "next request".into(), reservation());
        assert!(tokio::time::timeout(Duration::from_millis(10), enqueue)
            .await
            .is_err());
        assert_eq!(request_receiver.len(), HOST_REQUEST_QUEUE_CAPACITY);
    }

    #[tokio::test]
    async fn queue_byte_budget_blocks_more_requests_until_memory_is_released() {
        let (requests, mut request_receiver) =
            tokio::sync::mpsc::channel(HOST_REQUEST_QUEUE_CAPACITY);
        let byte_budget = Arc::new(Semaphore::new(3));
        queue_host_request(
            requests.clone(),
            byte_budget.clone(),
            "abc".into(),
            reservation(),
        )
        .await
        .unwrap();
        let waiting = tokio::spawn(queue_host_request(
            requests,
            byte_budget,
            "d".into(),
            reservation(),
        ));
        tokio::task::yield_now().await;
        assert!(!waiting.is_finished());
        drop(request_receiver.recv().await.unwrap());
        waiting.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn disconnect_interrupts_a_relay_request_waiting_for_queue_space() {
        let (requests, _request_receiver) = tokio::sync::mpsc::channel(1);
        let byte_budget = Arc::new(Semaphore::new(HOST_REQUEST_QUEUE_PERMITS_BYTES));
        queue_host_request(
            requests.clone(),
            byte_budget.clone(),
            "first".into(),
            reservation(),
        )
        .await
        .unwrap();
        let lifetime = lifetime(chrono::Utc::now().timestamp() + 120);
        let waiting_lifetime = lifetime.clone();
        let waiting = tokio::spawn(async move {
            queue_host_request_or_stop(
                requests,
                byte_budget,
                "second".into(),
                reservation(),
                &waiting_lifetime,
            )
            .await
        });
        tokio::task::yield_now().await;
        lifetime.stop();
        assert!(tokio::time::timeout(Duration::from_secs(1), waiting)
            .await
            .unwrap()
            .unwrap()
            .is_err());
    }

    #[tokio::test(start_paused = true)]
    async fn authorization_expiry_interrupts_a_relay_request_waiting_for_queue_space() {
        let (requests, _request_receiver) = tokio::sync::mpsc::channel(1);
        let byte_budget = Arc::new(Semaphore::new(HOST_REQUEST_QUEUE_PERMITS_BYTES));
        queue_host_request(
            requests.clone(),
            byte_budget.clone(),
            "first".into(),
            reservation(),
        )
        .await
        .unwrap();
        let expires_at = chrono::Utc::now().timestamp() + 5;
        let lifetime = lifetime(expires_at);
        let waiting_lifetime = lifetime.clone();
        let waiting = tokio::spawn(async move {
            queue_host_request_or_stop(
                requests,
                byte_budget,
                "second".into(),
                reservation(),
                &waiting_lifetime,
            )
            .await
        });
        tokio::task::yield_now().await;
        tokio::time::advance(Duration::from_secs(5)).await;
        assert!(waiting.await.unwrap().is_err());
    }
}
