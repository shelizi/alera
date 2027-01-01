use std::sync::Arc;

use bytes::Bytes;
use serde_json::Value;
use tokio::io::{AsyncWriteExt as _, BufReader};
use tokio::net::TcpStream;
use tokio::sync::mpsc::{error::TryRecvError, Receiver, UnboundedReceiver, UnboundedSender};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use crate::terminal_host::client_write_failure::{io_cause, log_write_failure};
use crate::terminal_host::frame_codec::{
    encode_json_frame, encode_output_frame, encode_output_json_line, SharedJsonFrame,
    SharedOutputFrame,
};
use crate::terminal_host::protocol::BINARY_FRAMES_ENABLED_EVENT;
use crate::terminal_host::server::{DisconnectReason, ServerCommand};

#[path = "client_line_reader.rs"]
mod client_line_reader;

/// One outbound item on a client's lane.
///
/// The upgrade travels in band rather than through a shared flag: the server
/// queues the hello response and then the upgrade on the same channel, so the
/// writer is guaranteed to emit the response as a line before switching. A
/// shared flag could flip before the response was written and frame it, while
/// the client was still reading lines.
#[derive(Debug, Clone)]
pub enum ClientFrame {
    Budgeted {
        // Read only by the Internet relay writer, which the portable privacy build does not start.
        #[allow(dead_code)]
        reservation: Arc<super::client_budget::FrameReservation>,
        frame: Box<ClientFrame>,
    },
    Json(Value),
    SharedJson(Arc<SharedJsonFrame>),
    Output {
        session_id: String,
        data: Bytes,
    },
    SharedOutput(Arc<SharedOutputFrame>),
    UpgradeToBinary,
    /// Re-enters the actor only after this connection has written every frame
    /// queued before the marker. Restart uses it so disposing the actor cannot
    /// drop the successful response the caller needs before reconnecting.
    RestartRuntimeAfterWrite {
        inbox: UnboundedSender<ServerCommand>,
    },
    /// Re-enters the actor only after this connection has written every frame
    /// queued before the marker. Shutdown uses it so the caller receives the
    /// successful response before disposal drops the connection.
    ShutdownRuntimeAfterWrite {
        inbox: UnboundedSender<ServerCommand>,
    },
    /// Control frames carry the last terminal sequence accepted before them.
    /// The writer uses it as a causal barrier between snapshot replies and
    /// output produced after that snapshot.
    OrderedControl {
        terminal_watermark: u64,
        frame: Box<ClientFrame>,
    },
    /// Terminal sequence numbers are internal to one connection and never
    /// appear on the wire.
    SequencedTerminal {
        sequence: u64,
        frame: Box<ClientFrame>,
    },
}

impl From<Value> for ClientFrame {
    fn from(value: Value) -> Self {
        ClientFrame::Json(value)
    }
}

impl ClientFrame {
    pub(crate) fn shared_json(value: Value) -> Self {
        Self::SharedJson(Arc::new(SharedJsonFrame::new(value)))
    }

    /// The JSON this frame would be on a text-only transport, or None for the
    /// upgrade marker, which has no representation there.
    pub fn as_json(&self) -> Option<Value> {
        match self.payload() {
            ClientFrame::Json(value) => Some(value.clone()),
            ClientFrame::SharedJson(frame) => Some(frame.value().clone()),
            ClientFrame::Output { session_id, data } => {
                Some(crate::terminal_host::protocol::event(
                    "output",
                    serde_json::json!({
                        "sessionId": session_id,
                        "dataBase64": crate::terminal_host::protocol::encode_bytes(data),
                    }),
                ))
            }
            ClientFrame::SharedOutput(frame) => Some(crate::terminal_host::protocol::event(
                "output",
                serde_json::json!({
                    "sessionId": frame.session_id(),
                    "dataBase64": crate::terminal_host::protocol::encode_bytes(frame.data()),
                }),
            )),
            ClientFrame::UpgradeToBinary
            | ClientFrame::RestartRuntimeAfterWrite { .. }
            | ClientFrame::ShutdownRuntimeAfterWrite { .. } => None,
            ClientFrame::OrderedControl { .. }
            | ClientFrame::SequencedTerminal { .. }
            | ClientFrame::Budgeted { .. } => {
                unreachable!("payload strips internal ordering envelopes")
            }
        }
    }

    fn payload(&self) -> &ClientFrame {
        let mut frame = self;
        loop {
            frame = match frame {
                ClientFrame::OrderedControl { frame, .. }
                | ClientFrame::SequencedTerminal { frame, .. }
                | ClientFrame::Budgeted { frame, .. } => frame,
                _ => return frame,
            };
        }
    }

    fn into_control(self) -> (u64, ClientFrame) {
        match self {
            ClientFrame::OrderedControl {
                terminal_watermark,
                frame,
            } => (terminal_watermark, *frame),
            frame => (u64::MAX, frame),
        }
    }

    fn into_terminal(self) -> (u64, ClientFrame) {
        match self {
            ClientFrame::SequencedTerminal { sequence, frame } => (sequence, *frame),
            frame => (0, frame),
        }
    }
}

#[path = "client_handle.rs"]
mod handle;
pub use handle::ClientHandle;

#[derive(Default)]
pub(crate) struct ClientFrameOrdering {
    pending_terminal: Option<(u64, ClientFrame)>,
}

impl ClientFrameOrdering {
    pub(crate) fn stage_terminal(&mut self, frame: ClientFrame) {
        debug_assert!(self.pending_terminal.is_none());
        self.pending_terminal = Some(frame.into_terminal());
    }

    pub(crate) fn take_pending_terminal(&mut self) -> Option<ClientFrame> {
        self.pending_terminal.take().map(|(_, frame)| frame)
    }

    pub(crate) fn has_pending_terminal(&self) -> bool {
        self.pending_terminal.is_some()
    }

    pub(crate) fn before_control(
        &mut self,
        control: ClientFrame,
        terminal_out_rx: &mut Receiver<ClientFrame>,
    ) -> (Vec<ClientFrame>, ClientFrame) {
        let (terminal_watermark, control) = control.into_control();
        let mut terminal = Vec::new();
        loop {
            let next = self.pending_terminal.take().or_else(|| {
                terminal_out_rx
                    .try_recv()
                    .ok()
                    .map(ClientFrame::into_terminal)
            });
            let Some((sequence, frame)) = next else {
                break;
            };
            if sequence <= terminal_watermark {
                terminal.push(frame);
            } else {
                self.pending_terminal = Some((sequence, frame));
                break;
            }
        }
        (terminal, control)
    }
}

/// Drive one client connection: forward inbound newline-delimited JSON lines to
/// the server as commands, and write outbound frames received on `out_rx`.
///
/// The two outbound lanes are serialized through this single writer. Dropping
/// the [`ClientHandle`] closes both lanes and therefore the socket.
fn reason_for_read_termination(
    result: &std::io::Result<Option<String>>,
) -> Option<DisconnectReason> {
    match result {
        Ok(Some(_)) => None,
        Ok(None) => Some(DisconnectReason::PeerClosed),
        Err(_) => Some(DisconnectReason::TransportReadFailed),
    }
}

pub async fn connection_loop(
    stream: TcpStream,
    id: u64,
    inbox: UnboundedSender<ServerCommand>,
    mut control_out_rx: UnboundedReceiver<ClientFrame>,
    mut terminal_out_rx: Receiver<ClientFrame>,
    ingress_admission: Arc<LocalClientIngressAdmission>,
) {
    let (read_half, mut write_half) = stream.into_split();
    let mut lines = BufReader::new(read_half);
    let mut pending_client_line = Vec::new();
    let mut pending_line_budget = client_line_reader::PendingLocalLineBudget::new(
        ingress_admission.pending_read_bytes.clone(),
    );
    // At most one completed yet-unadmitted message per connection. When the
    // shared semaphore fills, keep writing replies and terminal frames; never
    // park the entire socket on a permit acquire.
    let mut queued_client_line: Option<String> = None;
    let mut binary = false;
    let mut ordering = ClientFrameOrdering::default();
    loop {
        if ordering.has_pending_terminal() {
            match control_out_rx.try_recv() {
                Ok(control) => {
                    if write_control_frame(
                        &mut write_half,
                        control,
                        &mut terminal_out_rx,
                        &mut ordering,
                        &mut binary,
                    )
                    .await
                    .inspect_err(|error| log_write_failure(id, io_cause(error)))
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
                    if write_frame(&mut write_half, frame, &mut binary)
                        .await
                        .inspect_err(|error| log_write_failure(id, io_cause(error)))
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
            line = client_line_reader::next_client_line_budgeted(
                &mut lines,
                client_line_reader::MAX_LOCAL_REQUEST_LINE_BYTES,
                &mut pending_client_line,
                &mut pending_line_budget,
            ), if queued_client_line.is_none() => {
                if let Some(reason) = reason_for_read_termination(&line) {
                    // Never include the raw error: OS socket diagnostics may
                    // contain device details, and input is terminal content.
                    let _ = inbox.send(ServerCommand::ClientDisconnected {
                        id,
                        reason,
                    });
                    break;
                }
                match line {
                    Ok(Some(line)) => {
                        queued_client_line = Some(line);
                    }
                    _ => unreachable!("termination classified before dispatch"),
                }
            }
            admission = ingress_admission.admit(
                queued_client_line.as_ref().map_or(0, String::capacity)
            ), if queued_client_line.is_some() => {
                let Ok((permit, byte_permit)) = admission else {
                    break;
                };
                let line = queued_client_line.take().expect("permit only acquired with a ready line");
                if inbox.send(ServerCommand::AdmittedClientLine { id, line, permit, byte_permit }).is_err() {
                    break;
                }
                pending_line_budget.release_completed_line();
            }
            message = control_out_rx.recv() => {
                match message {
                    Some(control) => {
                        if write_control_frame(
                            &mut write_half,
                            control,
                            &mut terminal_out_rx,
                            &mut ordering,
                            &mut binary,
                        )
                        .await
                        .inspect_err(|error| log_write_failure(id, io_cause(error)))
                        .is_err()
                        {
                            let _ = inbox.send(ServerCommand::ClientDisconnected {
                                id,
                                reason: DisconnectReason::TransportWriteFailed,
                            });
                            break;
                        }
                    }
                    // The server dropped this client's handle.
                    None => break,
                }
            }
            message = terminal_out_rx.recv() => {
                match message {
                    Some(terminal) => {
                        ordering.stage_terminal(terminal);
                        let result = match control_out_rx.try_recv() {
                            Ok(control) => {
                                write_control_frame(
                                    &mut write_half,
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
                                write_frame(&mut write_half, frame, &mut binary).await
                            }
                            Err(TryRecvError::Disconnected) => break,
                        };
                        if result
                            .inspect_err(|error| log_write_failure(id, io_cause(error)))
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

async fn write_control_frame(
    write_half: &mut tokio::net::tcp::OwnedWriteHalf,
    control: ClientFrame,
    terminal_out_rx: &mut Receiver<ClientFrame>,
    ordering: &mut ClientFrameOrdering,
    binary: &mut bool,
) -> std::io::Result<()> {
    let (terminal, control) = ordering.before_control(control, terminal_out_rx);
    for frame in terminal {
        write_frame(write_half, frame, binary).await?;
    }
    write_frame(write_half, control, binary).await
}

/// Writes one outbound item, honouring the mode this connection is currently
/// in. `binary` flips only when an [`ClientFrame::UpgradeToBinary`] is reached
/// in the stream, which is what keeps the switch ordered against the hello
/// response.
async fn write_frame(
    write_half: &mut tokio::net::tcp::OwnedWriteHalf,
    mut frame: ClientFrame,
    binary: &mut bool,
) -> std::io::Result<()> {
    loop {
        frame = match frame {
            ClientFrame::OrderedControl { frame, .. }
            | ClientFrame::SequencedTerminal { frame, .. } => *frame,
            _ => break,
        };
    }
    match frame {
        ClientFrame::UpgradeToBinary => {
            // A sentinel line, not a silent flag flip. The reader may live in
            // another isolate, so the switch has to be visible in the byte
            // stream itself: anything else races with the port round-trip.
            write_json_line(
                write_half,
                &crate::terminal_host::protocol::event(
                    BINARY_FRAMES_ENABLED_EVENT,
                    serde_json::json!({}),
                ),
            )
            .await?;
            *binary = true;
            Ok(())
        }
        ClientFrame::RestartRuntimeAfterWrite { inbox } => {
            let _ = inbox.send(ServerCommand::RequestedRestart);
            Ok(())
        }
        ClientFrame::ShutdownRuntimeAfterWrite { inbox } => {
            let _ = inbox.send(ServerCommand::RequestedShutdown);
            Ok(())
        }
        ClientFrame::SharedJson(frame) => {
            let bytes = if *binary {
                frame.binary_frame()?
            } else {
                frame.line()?
            };
            write_half.write_all(bytes).await
        }
        ClientFrame::Json(value) if *binary => {
            let bytes = encode_json_frame(&value)?;
            write_half.write_all(&bytes).await
        }
        ClientFrame::Json(value) => write_json_line(write_half, &value).await,
        ClientFrame::SharedOutput(frame) => {
            let bytes = if *binary {
                frame.binary_frame()
            } else {
                frame.json_line()?
            };
            write_half.write_all(bytes).await
        }
        ClientFrame::Output { session_id, data } if *binary => {
            write_half
                .write_all(&encode_output_frame(&session_id, &data))
                .await
        }
        ClientFrame::Output { session_id, data } => {
            write_half
                .write_all(&encode_output_json_line(&session_id, &data)?)
                .await
        }
        ClientFrame::OrderedControl { .. } | ClientFrame::SequencedTerminal { .. } => {
            unreachable!("ordering envelopes were stripped before writing")
        }
        // A client that never negotiated the capability still gets the base64
        // JSON event it expects.
        other => match other.as_json() {
            Some(value) => write_json_line(write_half, &value).await,
            None => Ok(()),
        },
    }
}

async fn write_json_line(
    write_half: &mut tokio::net::tcp::OwnedWriteHalf,
    value: &Value,
) -> std::io::Result<()> {
    let mut bytes = serde_json::to_vec(value).map_err(std::io::Error::other)?;
    bytes.push(b'\n');
    write_half.write_all(&bytes).await
}

pub const CLIENT_TERMINAL_OUT_QUEUE_CAPACITY: usize = 8;
/// Maximum localhost client request lines queued or executing in the actor
/// concurrently. This is a command-count admission cap, NOT a total byte cap.
pub const LOCAL_CLIENT_PENDING_COMMAND_LIMIT: usize = 64;
/// Sum of admitted localhost request String capacities, rounded to 4 KiB units.
/// Does not include read buffers and queued-but-not-admitted line per socket.
pub const MAX_LOCAL_PENDING_REQUEST_BYTES: usize = 32 * 1024 * 1024;
/// Also bound buffer capacities of completed *unadmitted* lines and partially
/// read lines held by localhost socket loops. Separate from actor admission.
/// Over-budget readers are disconnected rather than waiting with partial data.
pub const MAX_LOCAL_UNADMITTED_REQUEST_BYTES: usize = 64 * 1024 * 1024;
pub const LOCAL_REQUEST_BYTE_UNIT_BYTES: usize = 4096;

fn local_request_byte_permits(byte_length: usize) -> u32 {
    byte_length.max(1).div_ceil(LOCAL_REQUEST_BYTE_UNIT_BYTES) as u32
}

/// Request-count and byte-weighted admission share one owner across all
/// localhost connections. Both owned permits live until Actor dispatch returns.
pub struct LocalClientIngressAdmission {
    commands: Arc<Semaphore>,
    bytes: Arc<Semaphore>,
    pending_read_bytes: Arc<Semaphore>,
}

impl LocalClientIngressAdmission {
    pub fn new(command_slots: usize, byte_budget_bytes: usize) -> Self {
        Self {
            commands: Arc::new(Semaphore::new(command_slots)),
            bytes: Arc::new(Semaphore::new(
                byte_budget_bytes.div_ceil(LOCAL_REQUEST_BYTE_UNIT_BYTES),
            )),
            pending_read_bytes: Arc::new(Semaphore::new(
                MAX_LOCAL_UNADMITTED_REQUEST_BYTES.div_ceil(LOCAL_REQUEST_BYTE_UNIT_BYTES),
            )),
        }
    }

    async fn admit(
        &self,
        byte_length: usize,
    ) -> Result<(OwnedSemaphorePermit, OwnedSemaphorePermit), tokio::sync::AcquireError> {
        // Acquire bytes first; a client waiting for the byte budget cannot
        // unnecessarily exhaust the independent command-count budget.
        let bytes = self
            .bytes
            .clone()
            .acquire_many_owned(local_request_byte_permits(byte_length))
            .await?;
        let command = self.commands.clone().acquire_owned().await?;
        Ok((command, bytes))
    }
}

/// The mobile gateway writes over a WAN socket where a single `send` can stall
/// for hundreds of milliseconds. The desktop lane's 8 frames is roughly 64 ms of
/// batches, so one stall fills it and parks the phone in the session's paused
/// set; 32 buys around 256 ms without letting the phone render a long tail of
/// stale output once a real stall ends.
pub const MOBILE_CLIENT_TERMINAL_OUT_QUEUE_CAPACITY: usize = 32;

const _: () = assert!(
    MOBILE_CLIENT_TERMINAL_OUT_QUEUE_CAPACITY > CLIENT_TERMINAL_OUT_QUEUE_CAPACITY,
    "the mobile lane exists to be deeper than the local desktop one"
);

#[cfg(test)]
#[path = "client_tests.rs"]
mod tests;
