//! Persistent, multiplexed pipe to `alera native-rpc-bridge`.
//! Keeps one long-lived Host connection per `RuntimeCliBridge` instead of
//! spawning a short-lived CLI process per poll.
use alera_core::child_process::windowless_command;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    fmt,
    io::{self, BufRead, BufReader, ErrorKind, Read, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};

const MAX_FRAME: usize = 2 * 1024 * 1024;
const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const SPAWN_COOLDOWN: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RpcErrorKind {
    NotRunning,
    Timeout,
    Disconnected,
    HeartbeatExhausted,
    UnsupportedBridge,
    HostError,
    InvalidRequest,
    InvalidResponse,
    ResponseTooLarge,
    IoError,
}

impl RpcErrorKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NotRunning => "not_running",
            Self::Timeout => "timeout",
            Self::Disconnected => "disconnected",
            Self::HeartbeatExhausted => "heartbeat_exhausted",
            Self::UnsupportedBridge => "unsupported_bridge",
            Self::HostError => "host_error",
            Self::InvalidRequest => "invalid_request",
            Self::InvalidResponse => "invalid_response",
            Self::ResponseTooLarge => "response_too_large",
            Self::IoError => "io_error",
        }
    }

    pub fn from_wire(value: Option<&str>) -> Self {
        match value {
            Some("not_running") => Self::NotRunning,
            Some("timeout") => Self::Timeout,
            Some("disconnected") => Self::Disconnected,
            Some("heartbeat_exhausted") => Self::HeartbeatExhausted,
            Some("host_error") => Self::HostError,
            Some("invalid_request") => Self::InvalidRequest,
            Some("invalid_response") => Self::InvalidResponse,
            Some("response_too_large") => Self::ResponseTooLarge,
            _ => Self::IoError,
        }
    }
}

#[derive(Clone, Debug)]
pub struct RpcError {
    pub kind: RpcErrorKind,
    pub elapsed_ms: u64,
    pub message: String,
}

impl RpcError {
    pub fn into_io(self) -> io::Error {
        let io_kind = match self.kind {
            RpcErrorKind::Timeout => ErrorKind::TimedOut,
            RpcErrorKind::NotRunning
            | RpcErrorKind::Disconnected
            | RpcErrorKind::HeartbeatExhausted => ErrorKind::NotConnected,
            RpcErrorKind::InvalidRequest => ErrorKind::InvalidInput,
            RpcErrorKind::InvalidResponse | RpcErrorKind::ResponseTooLarge => ErrorKind::InvalidData,
            RpcErrorKind::UnsupportedBridge => ErrorKind::Unsupported,
            RpcErrorKind::HostError | RpcErrorKind::IoError => ErrorKind::Other,
        };
        io::Error::new(io_kind, self.message)
    }
}

impl fmt::Display for RpcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for RpcError {}

pub fn classify_io_error_kind(error: &io::Error) -> &'static str {
    match error.kind() {
        ErrorKind::TimedOut => "timeout",
        ErrorKind::NotConnected => "not_connected",
        ErrorKind::InvalidInput => "invalid_request",
        ErrorKind::InvalidData => "invalid_response",
        ErrorKind::PermissionDenied => "permission_denied",
        ErrorKind::Unsupported => "unsupported",
        ErrorKind::WouldBlock => "would_block",
        ErrorKind::Interrupted => "interrupted",
        _ => "io_error",
    }
}

#[derive(Clone)]
pub struct NativeRpcClient {
    executable: PathBuf,
    runtime_dir: PathBuf,
    state: Arc<Mutex<ClientState>>,
    unsupported: Arc<AtomicBool>,
    event_subscribers: Arc<Mutex<Vec<async_channel::Sender<Value>>>>,
}

impl fmt::Debug for NativeRpcClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NativeRpcClient")
            .field("executable", &self.executable)
            .field("runtime_dir", &self.runtime_dir)
            .finish_non_exhaustive()
    }
}

struct ClientState {
    process: Option<Arc<BridgeProcess>>,
    last_spawn_failure: Option<Instant>,
}

struct BridgeWriter {
    stdin: ChildStdin,
    next: u64,
}

type PendingMap = Arc<Mutex<HashMap<u64, mpsc::SyncSender<Result<Value, RpcError>>>>>;

struct BridgeProcess {
    child: Mutex<Child>,
    writer: Mutex<BridgeWriter>,
    pending: PendingMap,
    alive: AtomicBool,
    saw_output: AtomicBool,
    unsupported_flag: Arc<AtomicBool>,
    stderr_flag: Arc<AtomicBool>,
    event_subscribers: Arc<Mutex<Vec<async_channel::Sender<Value>>>>,
}

impl Drop for BridgeProcess {
    fn drop(&mut self) {
        self.alive.store(false, Ordering::Release);
        if let Ok(mut child) = self.child.lock() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn read_frame(reader: &mut impl BufRead) -> io::Result<Option<Value>> {
    let mut bytes = Vec::new();
    let read = reader
        .take((MAX_FRAME + 1) as u64)
        .read_until(b'\n', &mut bytes)?;
    if read == 0 {
        return Ok(None);
    }
    if bytes.len() > MAX_FRAME || bytes.last() != Some(&b'\n') {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "Invalid RPC response frame",
        ));
    }
    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(io::Error::other)
}

fn fail_all_pending(pending: &PendingMap, kind: RpcErrorKind, message: &str) {
    if let Ok(mut map) = pending.lock() {
        for (_, tx) in map.drain() {
            let _ = tx.send(Err(RpcError {
                kind,
                elapsed_ms: 0,
                message: message.to_owned(),
            }));
        }
    }
}

fn decode_response(frame: Value, id: u64, fallback_elapsed_ms: u64) -> Result<Value, RpcError> {
    if frame["id"].as_u64() != Some(id) {
        return Err(RpcError {
            kind: RpcErrorKind::InvalidResponse,
            elapsed_ms: fallback_elapsed_ms,
            message: "RPC response ID mismatch".to_owned(),
        });
    }
    let elapsed_ms = frame["elapsedMs"].as_u64().unwrap_or(fallback_elapsed_ms);
    if frame["ok"].as_bool() == Some(true) {
        return Ok(frame.get("result").cloned().unwrap_or(Value::Null));
    }
    let kind = RpcErrorKind::from_wire(frame["errorKind"].as_str());
    let message = frame["error"]
        .as_str()
        .unwrap_or("Runtime host request failed")
        .to_owned();
    Err(RpcError {
        kind,
        elapsed_ms,
        message,
    })
}

impl BridgeProcess {
    fn spawn(
        executable: &Path,
        runtime_dir: &Path,
        unsupported_flag: Arc<AtomicBool>,
        event_subscribers: Arc<Mutex<Vec<async_channel::Sender<Value>>>>,
    ) -> io::Result<Arc<Self>> {
        let mut child = windowless_command(executable)
            .arg("native-rpc-bridge")
            .arg("--runtime-dir")
            .arg(runtime_dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let (Some(stdin), Some(stdout), stderr) = (
            child.stdin.take(),
            child.stdout.take(),
            child.stderr.take(),
        ) else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::Error::other("RPC bridge pipes unavailable"));
        };
        let stderr_flag = Arc::new(AtomicBool::new(false));
        if let Some(stderr) = stderr {
            let stderr_flag_bg = Arc::clone(&stderr_flag);
            thread::spawn(move || {
                let mut bytes = Vec::new();
                let _ = stderr.take(1024).read_to_end(&mut bytes);
                let text = String::from_utf8_lossy(&bytes);
                if text.contains("unrecognized subcommand")
                    && text.contains("native-rpc-bridge")
                {
                    stderr_flag_bg.store(true, Ordering::Release);
                }
            });
        }
        let process = Arc::new(Self {
            child: Mutex::new(child),
            writer: Mutex::new(BridgeWriter { stdin, next: 1 }),
            pending: Arc::new(Mutex::new(HashMap::new())),
            alive: AtomicBool::new(true),
            saw_output: AtomicBool::new(false),
            unsupported_flag,
            stderr_flag,
            event_subscribers,
        });
        let reader_process = Arc::clone(&process);
        thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                match read_frame(&mut reader) {
                    Ok(Some(value)) => {
                        reader_process.saw_output.store(true, Ordering::Release);
                        if value.get("event").and_then(Value::as_str).is_some() {
                            if let Ok(mut subscribers) = reader_process.event_subscribers.lock() {
                                subscribers.retain(|subscriber| match subscriber.try_send(value.clone()) {
                                    Ok(()) | Err(async_channel::TrySendError::Full(_)) => true,
                                    Err(async_channel::TrySendError::Closed(_)) => false,
                                });
                            }
                            continue;
                        }
                        let Some(id) = value["id"].as_u64() else {
                            continue;
                        };
                        let waiter = reader_process
                            .pending
                            .lock()
                            .ok()
                            .and_then(|mut map| map.remove(&id));
                        if let Some(tx) = waiter {
                            let _ = tx.send(Ok(value));
                        }
                    }
                    Ok(None) => {
                        reader_process.alive.store(false, Ordering::Release);
                        // Give the stderr reader a moment to spot an older CLI's
                        // clap error when no frame was ever received.
                        if !reader_process.saw_output.load(Ordering::Acquire) {
                            thread::sleep(Duration::from_millis(25));
                        }
                        if reader_process.stderr_flag.load(Ordering::Acquire) {
                            reader_process.unsupported_flag.store(true, Ordering::Release);
                            fail_all_pending(
                                &reader_process.pending,
                                RpcErrorKind::UnsupportedBridge,
                                "CLI does not support native-rpc-bridge",
                            );
                        } else {
                            fail_all_pending(
                                &reader_process.pending,
                                RpcErrorKind::Disconnected,
                                "RPC bridge disconnected",
                            );
                        }
                        break;
                    }
                    Err(_) => {
                        reader_process.alive.store(false, Ordering::Release);
                        fail_all_pending(
                            &reader_process.pending,
                            RpcErrorKind::InvalidResponse,
                            "RPC bridge frame error",
                        );
                        break;
                    }
                }
            }
        });
        Ok(process)
    }

    fn request(&self, method: &str, payload: &Value, timeout: Duration) -> Result<Value, RpcError> {
        let started = Instant::now();
        let (tx, rx) = mpsc::sync_channel(1);
        let id = {
            let mut writer = self.writer.lock().map_err(|_| RpcError {
                kind: RpcErrorKind::IoError,
                elapsed_ms: started.elapsed().as_millis() as u64,
                message: "RPC bridge writer lock failed".to_owned(),
            })?;
            let id = writer.next;
            writer.next = writer.next.checked_add(1).ok_or_else(|| RpcError {
                kind: RpcErrorKind::IoError,
                elapsed_ms: started.elapsed().as_millis() as u64,
                message: "RPC request ID exhausted".to_owned(),
            })?;
            let mut frame =
                serde_json::to_vec(&json!({"id": id, "method": method, "payload": payload}))
                    .map_err(|error| RpcError {
                        kind: RpcErrorKind::InvalidRequest,
                        elapsed_ms: started.elapsed().as_millis() as u64,
                        message: error.to_string(),
                    })?;
            if frame.len() > 1024 * 1024 {
                return Err(RpcError {
                    kind: RpcErrorKind::InvalidRequest,
                    elapsed_ms: started.elapsed().as_millis() as u64,
                    message: "RPC request exceeded limit".to_owned(),
                });
            }
            frame.push(b'\n');
            if let Ok(mut pending) = self.pending.lock() {
                pending.insert(id, tx);
            } else {
                return Err(RpcError {
                    kind: RpcErrorKind::IoError,
                    elapsed_ms: started.elapsed().as_millis() as u64,
                    message: "RPC pending map lock failed".to_owned(),
                });
            }
            if let Err(error) = writer.stdin.write_all(&frame).and_then(|()| writer.stdin.flush()) {
                self.alive.store(false, Ordering::Release);
                if let Ok(mut pending) = self.pending.lock() {
                    pending.remove(&id);
                }
                return Err(RpcError {
                    kind: RpcErrorKind::Disconnected,
                    elapsed_ms: started.elapsed().as_millis() as u64,
                    message: error.to_string(),
                });
            }
            id
        };
        match rx.recv_timeout(timeout) {
            Ok(Ok(response)) => {
                decode_response(response, id, started.elapsed().as_millis() as u64)
            }
            Ok(Err(error)) => Err(RpcError {
                elapsed_ms: started.elapsed().as_millis() as u64,
                ..error
            }),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if let Ok(mut pending) = self.pending.lock() {
                    pending.remove(&id);
                }
                // Single request timeout leaves the bridge alive so Classic-style
                // heartbeat probing runs on the shared Host socket.
                Err(RpcError {
                    kind: RpcErrorKind::Timeout,
                    elapsed_ms: started.elapsed().as_millis() as u64,
                    message: "Runtime host request timed out".to_owned(),
                })
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                self.alive.store(false, Ordering::Release);
                Err(RpcError {
                    kind: RpcErrorKind::Disconnected,
                    elapsed_ms: started.elapsed().as_millis() as u64,
                    message: "RPC bridge disconnected".to_owned(),
                })
            }
        }
    }
}

impl NativeRpcClient {
    pub fn new(executable: PathBuf, runtime_dir: PathBuf) -> Self {
        Self {
            executable,
            runtime_dir,
            state: Arc::new(Mutex::new(ClientState {
                process: None,
                last_spawn_failure: None,
            })),
            unsupported: Arc::new(AtomicBool::new(false)),
            event_subscribers: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub fn subscribe_events(&self) -> async_channel::Receiver<Value> {
        let (sender, receiver) = async_channel::unbounded();
        if let Ok(mut subscribers) = self.event_subscribers.lock() {
            subscribers.push(sender);
        }
        receiver
    }

    pub fn is_unsupported(&self) -> bool {
        self.unsupported.load(Ordering::Acquire)
    }

    pub fn request(&self, method: &str, payload: Value) -> Result<Value, RpcError> {
        self.request_with_timeout(method, payload, DEFAULT_REQUEST_TIMEOUT)
    }

    pub fn request_with_timeout(
        &self,
        method: &str,
        payload: Value,
        timeout: Duration,
    ) -> Result<Value, RpcError> {
        if self.unsupported.load(Ordering::Acquire) {
            return Err(RpcError {
                kind: RpcErrorKind::UnsupportedBridge,
                elapsed_ms: 0,
                message: "CLI does not support native-rpc-bridge".to_owned(),
            });
        }
        let process = {
            let mut guard = self.state.lock().map_err(|_| RpcError {
                kind: RpcErrorKind::IoError,
                elapsed_ms: 0,
                message: "RPC client lock failed".to_owned(),
            })?;
            if let Some(existing) = &guard.process {
                if existing.alive.load(Ordering::Acquire) {
                    Arc::clone(existing)
                } else {
                    guard.process = None;
                    Self::spawn_locked(
                        &self.executable,
                        &self.runtime_dir,
                        Arc::clone(&self.unsupported),
                        Arc::clone(&self.event_subscribers),
                        &mut guard,
                    )?
                }
            } else {
                Self::spawn_locked(
                    &self.executable,
                    &self.runtime_dir,
                    Arc::clone(&self.unsupported),
                    Arc::clone(&self.event_subscribers),
                    &mut guard,
                )?
            }
        };
        let result = process.request(method, &payload, timeout);
        if !process.alive.load(Ordering::Acquire) {
            if let Ok(mut guard) = self.state.lock() {
                if guard
                    .process
                    .as_ref()
                    .is_some_and(|current| Arc::ptr_eq(current, &process))
                {
                    guard.process = None;
                }
            }
        }
        result
    }

    fn spawn_locked(
        executable: &Path,
        runtime_dir: &Path,
        unsupported_flag: Arc<AtomicBool>,
        event_subscribers: Arc<Mutex<Vec<async_channel::Sender<Value>>>>,
        guard: &mut ClientState,
    ) -> Result<Arc<BridgeProcess>, RpcError> {
        if guard
            .last_spawn_failure
            .is_some_and(|failed_at| failed_at.elapsed() < SPAWN_COOLDOWN)
        {
            return Err(RpcError {
                kind: RpcErrorKind::Timeout,
                elapsed_ms: 0,
                message: "RPC bridge reconnecting".to_owned(),
            });
        }
        match BridgeProcess::spawn(executable, runtime_dir, unsupported_flag, event_subscribers) {
            Ok(process) => {
                guard.last_spawn_failure = None;
                guard.process = Some(Arc::clone(&process));
                Ok(process)
            }
            Err(error) => {
                guard.last_spawn_failure = Some(Instant::now());
                Err(RpcError {
                    kind: RpcErrorKind::IoError,
                    elapsed_ms: 0,
                    message: error.to_string(),
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_response_preserves_error_kind_and_elapsed_ms() {
        assert_eq!(
            decode_response(json!({"id":1,"ok":true,"result":{"a":1},"elapsedMs":12}), 1, 99)
                .unwrap(),
            json!({"a": 1})
        );
        let timeout = decode_response(
            json!({"id":2,"ok":false,"error":"timed out","errorKind":"timeout","elapsedMs":10012}),
            2,
            0,
        )
        .unwrap_err();
        assert_eq!(timeout.kind, RpcErrorKind::Timeout);
        assert_eq!(timeout.elapsed_ms, 10012);
        assert_eq!(timeout.into_io().kind(), ErrorKind::TimedOut);

        let exhausted = decode_response(
            json!({"id":3,"ok":false,"error":"dead","errorKind":"heartbeat_exhausted","elapsedMs":500}),
            3,
            0,
        )
        .unwrap_err();
        assert_eq!(exhausted.kind, RpcErrorKind::HeartbeatExhausted);
        assert_eq!(exhausted.into_io().kind(), ErrorKind::NotConnected);

        let mismatch = decode_response(json!({"id":4,"ok":true,"result":{}}), 5, 10).unwrap_err();
        assert_eq!(mismatch.kind, RpcErrorKind::InvalidResponse);
    }

    #[test]
    fn classify_io_error_kind_maps_timeout_and_not_connected() {
        assert_eq!(
            classify_io_error_kind(&io::Error::new(ErrorKind::TimedOut, "t")),
            "timeout"
        );
        assert_eq!(
            classify_io_error_kind(&io::Error::new(ErrorKind::NotConnected, "n")),
            "not_connected"
        );
    }
}
