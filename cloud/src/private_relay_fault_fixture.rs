//! Test-only loopback proxy. Interrupt real TCP streams without changing
//! the private API, the signed origin, or either production client.
use std::net::SocketAddr;
use tokio::{
    io::copy_bidirectional,
    net::{TcpListener, TcpStream},
    sync::watch,
    task::{JoinHandle, JoinSet},
};

pub(super) struct FaultProxy {
    pub(super) address: SocketAddr,
    available: watch::Sender<bool>,
    task: JoinHandle<()>,
}

impl FaultProxy {
    pub(super) async fn start(upstream: SocketAddr) -> Self {
        assert!(upstream.ip().is_loopback());
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (available, state) = watch::channel(true);
        let task = tokio::spawn(async move {
            let mut streams = JoinSet::new();
            loop {
                tokio::select! {
                    result = listener.accept() => {
                        let Ok((mut client, _)) = result else { break };
                        let mut state = state.clone();
                        if !*state.borrow_and_update() || streams.len() >= 64 {
                            continue;
                        }
                        streams.spawn(async move {
                            // A change closes both sides, including idle HTTP
                            // keepalive connections and active WebSockets.
                            tokio::select! {
                                biased;
                                _ = state.changed() => {},
                                _ = async {
                                    if let Ok(mut server) = TcpStream::connect(upstream).await {
                                        let _ = copy_bidirectional(&mut client, &mut server).await;
                                    }
                                } => {},
                            }
                        });
                    }
                    _ = streams.join_next(), if !streams.is_empty() => {}
                }
            }
        });
        Self {
            address,
            available,
            task,
        }
    }

    pub(super) fn set_available(&self, available: bool) {
        self.available.send_replace(available);
    }
}

impl Drop for FaultProxy {
    fn drop(&mut self) {
        self.task.abort();
    }
}
