use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc,
};

use futures_util::{stream::SplitSink, SinkExt as _, StreamExt as _};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpListener;
use tokio::sync::mpsc::{self, error::TryRecvError, Receiver, UnboundedReceiver, UnboundedSender};
use tokio::task::{JoinHandle, JoinSet};
use tokio_rustls::TlsAcceptor;
use tokio_tungstenite::{
    accept_async,
    tungstenite::{Message, Utf8Bytes},
};

use crate::terminal_host::client::{
    ClientFrame, ClientFrameOrdering, ClientHandle, MOBILE_CLIENT_TERMINAL_OUT_QUEUE_CAPACITY,
};
use crate::terminal_host::client_write_failure::{log_write_failure, websocket_cause};
use crate::terminal_host::frame_codec::{encode_output_json_payload, encode_output_payload};
use crate::terminal_host::server::{AccessDesk, ClientKind, DisconnectReason, ServerCommand};

pub fn spawn_mobile_gateway_accept_loop(
    listener: TcpListener,
    inbox: UnboundedSender<ServerCommand>,
    next_client_id: Arc<AtomicU64>,
    tls: Option<TlsAcceptor>,
    desk: Arc<AccessDesk>,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        let handshakes = Arc::new(tokio::sync::Semaphore::new(32));
        // A gateway replacement must also cancel incomplete TLS/WS handshakes
        // and established sockets from the old mode, not only its listener.
        let mut connections = JoinSet::new();
        loop {
            let (stream, peer_addr) = tokio::select! {
                result = listener.accept() => match result {
                    Ok(accepted) => accepted,
                    Err(_) => break,
                },
                _ = connections.join_next(), if !connections.is_empty() => continue,
            };
            let peer_ip = Some(normalize_peer_ip(peer_addr.ip()).to_string());
            let Ok(permit) = handshakes.clone().try_acquire_owned() else {
                continue;
            };
            let _ = stream.set_nodelay(true);
            let id = next_client_id.fetch_add(1, Ordering::Relaxed);
            let inbox = inbox.clone();
            let tls = tls.clone();
            let desk = desk.clone();
            connections.spawn(async move {
                let result = async {
                    if let Some(tls) = tls {
                        let stream =
                            tokio::time::timeout(Duration::from_secs(10), tls.accept(stream))
                                .await??;
                        accept_mobile_connection(stream, id, peer_ip, inbox, desk, permit).await
                    } else {
                        accept_mobile_connection(stream, id, peer_ip, inbox, desk, permit).await
                    }
                }
                .await;
                if let Err(error) = result {
                    tracing::warn!("alera mobile gateway connection failed: {error}");
                }
            });
        }
    })
}

fn normalize_peer_ip(ip: std::net::IpAddr) -> std::net::IpAddr {
    match ip {
        std::net::IpAddr::V6(v6) => v6
            .to_ipv4_mapped()
            .map_or(std::net::IpAddr::V6(v6), std::net::IpAddr::V4),
        v4 => v4,
    }
}

async fn accept_mobile_connection<S: AsyncRead + AsyncWrite + Unpin>(
    stream: S,
    id: u64,
    peer_ip: Option<String>,
    inbox: UnboundedSender<ServerCommand>,
    desk: Arc<AccessDesk>,
    permit: tokio::sync::OwnedSemaphorePermit,
) -> anyhow::Result<()> {
    let socket = tokio::time::timeout(Duration::from_secs(10), accept_async(stream)).await??;
    drop(permit);
    let (control_out_tx, control_out_rx) = mpsc::unbounded_channel::<ClientFrame>();
    let (terminal_out_tx, terminal_out_rx) =
        mpsc::channel::<ClientFrame>(MOBILE_CLIENT_TERMINAL_OUT_QUEUE_CAPACITY);
    inbox.send(ServerCommand::ClientConnected {
        id,
        handle: ClientHandle::new(control_out_tx, terminal_out_tx),
        kind: ClientKind::Mobile,
        peer_ip,
    })?;
    mobile_websocket_loop(socket, id, inbox, desk, control_out_rx, terminal_out_rx).await;
    Ok(())
}

async fn mobile_websocket_loop<S: AsyncRead + AsyncWrite + Unpin>(
    socket: tokio_tungstenite::WebSocketStream<S>,
    id: u64,
    inbox: UnboundedSender<ServerCommand>,
    desk: Arc<AccessDesk>,
    mut control_out_rx: UnboundedReceiver<ClientFrame>,
    mut terminal_out_rx: Receiver<ClientFrame>,
) {
    let (mut write, mut read) = socket.split();
    // False once the Host is gone.
    let hand_over = |line: String| {
        desk.ask(id, &line) || inbox.send(ServerCommand::ClientLine { id, line }).is_ok()
    };
    let mut binary = false;
    let mut ordering = ClientFrameOrdering::default();
    loop {
        if ordering.has_pending_terminal() {
            match control_out_rx.try_recv() {
                Ok(control) => {
                    if send_mobile_control_frame(
                        &mut write,
                        control,
                        &mut terminal_out_rx,
                        &mut ordering,
                        &mut binary,
                    )
                    .await
                    .inspect_err(|error| log_write_failure(id, websocket_cause(error)))
                    .is_err()
                    {
                        let _ = inbox.send(ServerCommand::ClientDisconnected {
                            id,
                            reason: DisconnectReason::TransportWriteFailed,
                        });
                        break;
                    }
                    continue;
                }
                Err(TryRecvError::Empty) => {
                    let frame = ordering
                        .take_pending_terminal()
                        .expect("pending terminal frame just checked");
                    if send_mobile_value(&mut write, &frame, &mut binary)
                        .await
                        .inspect_err(|error| log_write_failure(id, websocket_cause(error)))
                        .is_err()
                    {
                        let _ = inbox.send(ServerCommand::ClientDisconnected {
                            id,
                            reason: DisconnectReason::TransportWriteFailed,
                        });
                        break;
                    }
                    continue;
                }
                Err(TryRecvError::Disconnected) => break,
            }
        }
        tokio::select! {
            inbound = read.next() => {
                match inbound {
                    Some(Ok(Message::Text(text))) => {
                        if !hand_over(text.to_string()) {
                            break;
                        }
                    }
                    Some(Ok(Message::Binary(bytes))) => {
                        if let Ok(line) = String::from_utf8(bytes.to_vec()) {
                            if !hand_over(line) {
                                break;
                            }
                        }
                    }
                    Some(Ok(Message::Ping(payload))) => {
                        if write.send(Message::Pong(payload)).await.is_err() {
                            let _ = inbox.send(ServerCommand::ClientDisconnected {
                                id,
                                reason: DisconnectReason::TransportWriteFailed,
                            });
                            break;
                        }
                    }
                    Some(Ok(Message::Close(_))) | None => {
                        let _ = inbox.send(ServerCommand::ClientDisconnected {
                            id,
                            reason: DisconnectReason::PeerClosed,
                        });
                        break;
                    }
                    Some(Ok(_)) => {}
                    Some(Err(_)) => {
                        let _ = inbox.send(ServerCommand::ClientDisconnected {
                            id,
                            reason: DisconnectReason::PeerClosed,
                        });
                        break;
                    }
                }
            }
            outbound = control_out_rx.recv() => {
                match outbound {
                    Some(control) => {
                        if send_mobile_control_frame(
                            &mut write,
                            control,
                            &mut terminal_out_rx,
                            &mut ordering,
                            &mut binary,
                        )
                        .await
                        .inspect_err(|error| log_write_failure(id, websocket_cause(error)))
                        .is_err() {
                            let _ = inbox.send(ServerCommand::ClientDisconnected {
                                id,
                                reason: DisconnectReason::TransportWriteFailed,
                            });
                            break;
                        }
                    }
                    None => break,
                }
            }
            outbound = terminal_out_rx.recv() => {
                match outbound {
                    Some(terminal) => {
                        ordering.stage_terminal(terminal);
                        let result = match control_out_rx.try_recv() {
                            Ok(control) => {
                                send_mobile_control_frame(
                                    &mut write,
                                    control,
                                    &mut terminal_out_rx,
                                    &mut ordering,
                                    &mut binary,
                                )
                                .await
                            }
                            Err(TryRecvError::Empty) => {
                                let frame = ordering
                                    .take_pending_terminal()
                                    .expect("terminal frame was just staged");
                                send_mobile_value(&mut write, &frame, &mut binary).await
                            }
                            Err(TryRecvError::Disconnected) => break,
                        };
                        if result
                            .inspect_err(|error| log_write_failure(id, websocket_cause(error)))
                            .is_err()
                        {
                            let _ = inbox.send(ServerCommand::ClientDisconnected {
                                id,
                                reason: DisconnectReason::TransportWriteFailed,
                            });
                            break;
                        }
                    }
                    None => break,
                }
            }
        }
    }
}

async fn send_mobile_control_frame<S: AsyncRead + AsyncWrite + Unpin>(
    write: &mut SplitSink<tokio_tungstenite::WebSocketStream<S>, Message>,
    control: ClientFrame,
    terminal_out_rx: &mut Receiver<ClientFrame>,
    ordering: &mut ClientFrameOrdering,
    binary: &mut bool,
) -> anyhow::Result<()> {
    let (terminal, control) = ordering.before_control(control, terminal_out_rx);
    for frame in &terminal {
        send_mobile_value(write, frame, binary).await?;
    }
    send_mobile_value(write, &control, binary).await
}

/// Sends one frame over the WebSocket.
///
/// The WebSocket already delimits messages, so a device that negotiated binary
/// output just gets a `Message::Binary` with the session id and the raw bytes.
/// No length-prefixed framing is needed here, unlike the local TCP socket.
async fn send_mobile_value<S: AsyncRead + AsyncWrite + Unpin>(
    write: &mut SplitSink<tokio_tungstenite::WebSocketStream<S>, Message>,
    frame: &ClientFrame,
    binary: &mut bool,
) -> anyhow::Result<()> {
    if let ClientFrame::UpgradeToBinary = frame {
        *binary = true;
        return Ok(());
    }
    if let ClientFrame::RestartRuntimeAfterWrite { inbox } = frame {
        let _ = inbox.send(ServerCommand::RequestedRestart);
        return Ok(());
    }
    if let ClientFrame::ShutdownRuntimeAfterWrite { inbox } = frame {
        let _ = inbox.send(ServerCommand::RequestedShutdown);
        return Ok(());
    }
    if *binary {
        if let ClientFrame::SharedOutput(shared) = frame {
            write.send(Message::Binary(shared.binary_payload())).await?;
            return Ok(());
        }
        if let ClientFrame::Output { session_id, data } = frame {
            write
                .send(Message::Binary(
                    encode_output_payload(session_id, data).into(),
                ))
                .await?;
            return Ok(());
        }
    }
    let text = match frame {
        ClientFrame::SharedJson(shared) => Utf8Bytes::try_from(shared.json_payload()?)?,
        ClientFrame::SharedOutput(shared) => Utf8Bytes::try_from(shared.json_payload()?)?,
        ClientFrame::Output { session_id, data } => {
            Utf8Bytes::try_from(encode_output_json_payload(session_id, data)?)?
        }
        ClientFrame::Json(value) => serde_json::to_string(value)?.into(),
        _ => {
            let Some(value) = frame.as_json() else {
                return Ok(());
            };
            serde_json::to_string(&value)?.into()
        }
    };
    write.send(Message::Text(text)).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    use tokio_tungstenite::connect_async;

    #[tokio::test]
    async fn control_response_stays_between_mobile_terminal_frames() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let address = listener.local_addr().unwrap();
        let (inbox, _inbox_rx) = mpsc::unbounded_channel();
        let (control_tx, control_rx) = mpsc::unbounded_channel();
        let (terminal_tx, terminal_rx) = mpsc::channel(MOBILE_CLIENT_TERMINAL_OUT_QUEUE_CAPACITY);
        let handle = ClientHandle::new(control_tx, terminal_tx);
        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let socket = accept_async(stream).await.unwrap();
            mobile_websocket_loop(
                socket,
                1,
                inbox,
                Default::default(),
                control_rx,
                terminal_rx,
            )
            .await;
        });
        let (mut client, _) = connect_async(format!("ws://{address}")).await.unwrap();

        handle
            .try_send_terminal(json!({"event": "output-a"}).into())
            .unwrap();
        handle
            .send_control(ClientFrame::shared_json(json!({"response": "attachment"})))
            .unwrap();
        handle
            .try_send_terminal(json!({"event": "output-b"}).into())
            .unwrap();

        let mut frames = Vec::new();
        for _ in 0..3 {
            let message = client.next().await.unwrap().unwrap();
            let text = message.into_text().unwrap();
            frames.push(serde_json::from_str::<Value>(&text).unwrap());
        }
        assert_eq!(frames[0]["event"], json!("output-a"));
        assert_eq!(frames[1]["response"], json!("attachment"));
        assert_eq!(frames[2]["event"], json!("output-b"));

        drop(handle);
        server.await.unwrap();
    }
}
