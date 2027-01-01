use std::net::Ipv6Addr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use tokio::net::TcpListener;
use tokio::sync::mpsc::{self, UnboundedSender};
use tokio::sync::Semaphore;

use super::{
    connection_loop, ClientFrame, ClientHandle, ClientKind, ServerCommand,
    CLIENT_TERMINAL_OUT_QUEUE_CAPACITY,
};

/// Each local socket can retain one not-yet-admitted request of up to 16 MiB,
/// so request inbox quotas alone cannot protect against connection flooding.
/// This caps those socket loops independently from the 64-command / 32 MiB
/// admitted request budget. Excess localhost clients fail closed immediately.
pub(super) const LOCAL_CLIENT_CONNECTION_LIMIT: usize = 32;
const CONNECTION_LIMIT_WARN_INTERVAL_MS: u64 = 10_000;

/// Rate-limits warning logs when local connection saturation drops excess sockets.
#[derive(Default)]
struct ConnectionLimitLogThrottle {
    last_logged_ms: AtomicU64,
    suppressed: AtomicU64,
}

impl ConnectionLimitLogThrottle {
    fn record_rejection(&self, now_ms: u64) -> Option<u64> {
        let last = self.last_logged_ms.load(Ordering::Relaxed);
        if last != 0 && now_ms.saturating_sub(last) < CONNECTION_LIMIT_WARN_INTERVAL_MS {
            self.suppressed.fetch_add(1, Ordering::Relaxed);
            return None;
        }
        if self
            .last_logged_ms
            .compare_exchange(last, now_ms.max(1), Ordering::AcqRel, Ordering::Relaxed)
            .is_ok()
        {
            Some(self.suppressed.swap(0, Ordering::AcqRel))
        } else {
            self.suppressed.fetch_add(1, Ordering::Relaxed);
            None
        }
    }
}

fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

/// Accept local clients and hand each one to its own connection loop.
pub(super) fn spawn_accept_loop(
    listener: TcpListener,
    inbox: UnboundedSender<ServerCommand>,
    next_client_id: Arc<AtomicU64>,
    ingress_admission: Arc<crate::terminal_host::client::LocalClientIngressAdmission>,
) {
    spawn_accept_loop_with_limit(
        listener,
        inbox,
        next_client_id,
        ingress_admission,
        Arc::new(Semaphore::new(LOCAL_CLIENT_CONNECTION_LIMIT)),
    );
}

fn spawn_accept_loop_with_limit(
    listener: TcpListener,
    inbox: UnboundedSender<ServerCommand>,
    next_client_id: Arc<AtomicU64>,
    ingress_admission: Arc<crate::terminal_host::client::LocalClientIngressAdmission>,
    connection_slots: Arc<Semaphore>,
) {
    tokio::spawn(async move {
        let throttle = ConnectionLimitLogThrottle::default();
        while let Ok((stream, _)) = listener.accept().await {
            let Ok(connection_permit) = connection_slots.clone().try_acquire_owned() else {
                // Do not enqueue a ClientConnected record or allocate per-client
                // output queues when the local socket budget is exhausted.
                if let Some(suppressed) = throttle.record_rejection(now_unix_ms()) {
                    tracing::warn!(
                        target: "alera.host",
                        limit = LOCAL_CLIENT_CONNECTION_LIMIT,
                        suppressed,
                        "local client connection limit reached; dropping excess connection"
                    );
                }
                drop(stream);
                continue;
            };
            // A command of an external Agent could read the token of the Host.
            if crate::terminal_host::external_agent::from_running_command(&stream) {
                drop(stream);
                continue;
            }
            let _ = stream.set_nodelay(true);
            let addresses = stream.local_addr().ok().zip(stream.peer_addr().ok());
            let id = next_client_id.fetch_add(1, Ordering::Relaxed);
            let (control_out_tx, control_out_rx) = mpsc::unbounded_channel::<ClientFrame>();
            let (terminal_out_tx, terminal_out_rx) =
                mpsc::channel::<ClientFrame>(CLIENT_TERMINAL_OUT_QUEUE_CAPACITY);
            // Register the client before its lines can arrive: the
            // ClientConnected command is enqueued before the connection loop
            // (and thus any ClientLine) starts.
            if inbox
                .send(ServerCommand::ClientConnected {
                    id,
                    handle: ClientHandle::new(control_out_tx, terminal_out_tx),
                    kind: ClientKind::Local,
                    peer_ip: None,
                })
                .is_err()
            {
                break;
            }
            let client_inbox = inbox.clone();
            let client_admission = ingress_admission.clone();
            tokio::spawn(async move {
                // The permit follows the socket writer's entire lifecycle,
                // including time spent blocked on request admission.
                let _connection_permit = connection_permit;
                // Before its first line is read, so what it types is already
                // known to come from an app.
                if let Some((local, peer)) = addresses {
                    if super::desktop_peer::connected_from_desktop_app(local, peer).await {
                        let _ = client_inbox.send(ServerCommand::DesktopClient { id });
                    }
                }
                connection_loop(
                    stream,
                    id,
                    client_inbox,
                    control_out_rx,
                    terminal_out_rx,
                    client_admission,
                )
                .await;
            });
        }
    });
}

pub(super) fn display_socket_address(host: &str, port: u16) -> String {
    if host.parse::<Ipv6Addr>().is_ok() {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::time::{timeout, Duration};

    #[test]
    fn connection_limit_warning_throttle_suppresses_bursts_and_reports_count() {
        let throttle = ConnectionLimitLogThrottle::default();
        assert_eq!(throttle.record_rejection(1_000), Some(0));
        assert_eq!(throttle.record_rejection(2_000), None);
        assert_eq!(throttle.record_rejection(10_999), None);
        assert_eq!(throttle.record_rejection(11_000), Some(2));
        assert_eq!(throttle.record_rejection(11_500), None);
        assert_eq!(throttle.record_rejection(21_000), Some(1));
    }

    #[tokio::test]
    async fn saturated_local_connections_are_rejected_without_leaking_slots_or_blocking_new_clients(
    ) {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let address = listener.local_addr().unwrap();
        let (inbox, mut messages) = mpsc::unbounded_channel();
        let next_id = Arc::new(AtomicU64::new(1));
        let ingress =
            Arc::new(crate::terminal_host::client::LocalClientIngressAdmission::new(2, 4096));
        let slots = Arc::new(tokio::sync::Semaphore::new(1));
        spawn_accept_loop_with_limit(listener, inbox, next_id, ingress, slots.clone());

        let first_client = tokio::net::TcpStream::connect(address).await.unwrap();
        let first = timeout(Duration::from_secs(2), messages.recv())
            .await
            .unwrap()
            .unwrap();
        assert!(matches!(
            first,
            ServerCommand::ClientConnected { id: 1, .. }
        ));
        assert_eq!(slots.available_permits(), 0);

        let mut rejected = tokio::net::TcpStream::connect(address).await.unwrap();
        let mut buf = [0u8; 1];
        let n = timeout(
            Duration::from_secs(2),
            tokio::io::AsyncReadExt::read(&mut rejected, &mut buf),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(n, 0, "excess local connections must be closed, not queued");
        assert!(
            messages.try_recv().is_err(),
            "rejected sockets must not register clients"
        );

        drop(first);
        drop(first_client);
        timeout(Duration::from_secs(2), async {
            while slots.available_permits() == 0 {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        let _third_client = tokio::net::TcpStream::connect(address).await.unwrap();
        let third = timeout(Duration::from_secs(2), messages.recv())
            .await
            .unwrap()
            .unwrap();
        assert!(matches!(
            third,
            ServerCommand::ClientConnected { id: 2, .. }
        ));
    }
}
