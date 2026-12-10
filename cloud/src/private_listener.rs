//! Private listener admission before Hyper creates a connection task.
//! The permit follows the IO, including HTTP keepalive and upgraded sockets.
use axum::{
    extract::connect_info::Connected,
    serve::{IncomingStream, Listener},
};
use std::{
    io,
    net::SocketAddr,
    pin::Pin,
    sync::Arc,
    task::{Context, Poll},
};
use tokio::{
    io::{AsyncRead, AsyncWrite, ReadBuf},
    net::{TcpListener, TcpStream},
    sync::{OwnedSemaphorePermit, Semaphore},
};

pub(crate) const TCP_LIMIT: usize = 128;
pub(crate) struct BoundedListener {
    listener: TcpListener,
    permits: Arc<Semaphore>,
}
impl BoundedListener {
    pub(crate) fn new(listener: TcpListener, limit: usize) -> Self {
        assert!(limit > 0);
        Self {
            listener,
            permits: Arc::new(Semaphore::new(limit)),
        }
    }
}
pub(crate) struct BoundedIo {
    io: TcpStream,
    _permit: OwnedSemaphorePermit,
}
impl AsyncRead for BoundedIo {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.io).poll_read(cx, buf)
    }
}
impl AsyncWrite for BoundedIo {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.io).poll_write(cx, buf)
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.io).poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.io).poll_shutdown(cx)
    }
}
impl Listener for BoundedListener {
    type Io = BoundedIo;
    type Addr = SocketAddr;
    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        // No accepted socket/task waits for a permit. The OS backlog is the
        // only queue, and cancellation of accept releases the reserved slot.
        let permit = match self.permits.clone().acquire_owned().await {
            Ok(p) => p,
            Err(_) => std::future::pending().await, // never closed by this listener
        };
        let (io, addr) = Listener::accept(&mut self.listener).await;
        (
            BoundedIo {
                io,
                _permit: permit,
            },
            addr,
        )
    }
    fn local_addr(&self) -> io::Result<SocketAddr> {
        self.listener.local_addr()
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct PrivatePeer(pub(crate) SocketAddr);
impl Connected<IncomingStream<'_, BoundedListener>> for PrivatePeer {
    fn connect_info(stream: IncomingStream<'_, BoundedListener>) -> Self {
        Self(*stream.remote_addr())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    #[tokio::test]
    async fn private_tcp_acceptance_waits_for_socket_drop_without_leaking_permit() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let mut listener = BoundedListener::new(listener, 1);
        let client = TcpStream::connect(addr).await.unwrap();
        let (first, _) = listener.accept().await;
        let client2 = TcpStream::connect(addr).await.unwrap();
        assert!(
            tokio::time::timeout(Duration::from_millis(80), listener.accept())
                .await
                .is_err()
        );
        drop(first);
        let (second, _) = tokio::time::timeout(Duration::from_secs(2), listener.accept())
            .await
            .unwrap();
        drop(second);
        // Cancel an accept that already reserved a slot, with no queued peer.
        assert!(
            tokio::time::timeout(Duration::from_millis(80), listener.accept())
                .await
                .is_err()
        );
        assert_eq!(listener.permits.available_permits(), 1);
        drop((client, client2));
    }
}
