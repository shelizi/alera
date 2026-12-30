use super::client_budget::FrameReservation;
use super::server::{AccessDesk, ServerCommand};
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
pub(super) const HOST_REQUEST_QUEUE_BYTES: usize = 4 * 1024 * 1024;
const MAX_PENDING_HOST_REQUEST_BYTES: usize = 1024 * 1024;
pub(super) const HOST_REQUEST_QUEUE_PERMITS_BYTES: usize =
    HOST_REQUEST_QUEUE_BYTES - MAX_PENDING_HOST_REQUEST_BYTES;

pub(super) struct QueuedHostRequest {
    line: String,
    expires_at: i64,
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
    expires_at: i64,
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
            expires_at,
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
    expires_at: i64,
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
        result = queue_host_request(sender, byte_budget, line, expires_at, reservation) => result,
    }
}

pub(super) async fn forward_host_requests(
    mut requests: Receiver<QueuedHostRequest>,
    inbox: tokio::sync::mpsc::UnboundedSender<ServerCommand>,
    generation: u64,
    id: u64,
) {
    while let Some(request) = requests.recv().await {
        if request.expires_at <= chrono::Utc::now().timestamp() {
            continue;
        }
        let (accepted, processed) = oneshot::channel();
        if inbox
            .send(ServerCommand::RelayClientLine {
                generation,
                id,
                line: request.line,
                accepted,
                expires_at: request.expires_at,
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
            ClientFrame::OrderedControl { frame, .. } => *frame,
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
        let worker = tokio::spawn(forward_host_requests(request_receiver, inbox, 7, 42));
        let queue_bytes = Arc::new(Semaphore::new(HOST_REQUEST_QUEUE_PERMITS_BYTES));
        queue_host_request(
            requests.clone(),
            queue_bytes,
            serde_json::json!({"id":99,"type":"slow","payload":{}}).to_string(),
            chrono::Utc::now().timestamp() + 120,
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
    async fn ordinary_relay_requests_reach_the_host_in_fifo_order() {
        let (inbox, mut host_requests) = tokio::sync::mpsc::unbounded_channel();
        let (requests, request_receiver) = tokio::sync::mpsc::channel(HOST_REQUEST_QUEUE_CAPACITY);
        let worker = tokio::spawn(forward_host_requests(request_receiver, inbox, 7, 42));
        let byte_budget = Arc::new(Semaphore::new(HOST_REQUEST_QUEUE_PERMITS_BYTES));
        for line in ["first", "second"] {
            queue_host_request(
                requests.clone(),
                byte_budget.clone(),
                line.into(),
                chrono::Utc::now().timestamp() + 120,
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
                chrono::Utc::now().timestamp() + 120,
                reservation(),
            )
            .await
            .unwrap();
        }
        let enqueue = queue_host_request(
            requests,
            byte_budget,
            "next request".into(),
            chrono::Utc::now().timestamp() + 120,
            reservation(),
        );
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
            chrono::Utc::now().timestamp() + 120,
            reservation(),
        )
        .await
        .unwrap();
        let waiting = tokio::spawn(queue_host_request(
            requests,
            byte_budget,
            "d".into(),
            chrono::Utc::now().timestamp() + 120,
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
            chrono::Utc::now().timestamp() + 120,
            reservation(),
        )
        .await
        .unwrap();
        let lifetime = lifetime(chrono::Utc::now().timestamp() + 120);
        let waiting_lifetime = lifetime.clone();
        let waiting = tokio::spawn(queue_host_request_or_stop(
            requests,
            byte_budget,
            "second".into(),
            chrono::Utc::now().timestamp() + 120,
            reservation(),
            &waiting_lifetime,
        ));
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
            chrono::Utc::now().timestamp() + 120,
            reservation(),
        )
        .await
        .unwrap();
        let expires_at = chrono::Utc::now().timestamp() + 5;
        let lifetime = lifetime(expires_at);
        let waiting_lifetime = lifetime.clone();
        let waiting = tokio::spawn(queue_host_request_or_stop(
            requests,
            byte_budget,
            "second".into(),
            expires_at,
            reservation(),
            &waiting_lifetime,
        ));
        tokio::task::yield_now().await;
        tokio::time::advance(Duration::from_secs(5)).await;
        assert!(waiting.await.unwrap().is_err());
    }
}
