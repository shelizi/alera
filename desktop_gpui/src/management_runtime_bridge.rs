//! Persistent, multiplexed pipe to the desktop App-authenticated management CLI.
//! All requests run off the UI thread. Never automatically retry mutations.
use crate::management_session_changes::SessionChanges;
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
const SPAWN_COOLDOWN: Duration = Duration::from_secs(2);

#[derive(Clone)]
pub struct ManagementRelay {
    executable: PathBuf,
    runtime_dir: PathBuf,
    state: Arc<Mutex<RelayState>>,
    changes: SessionChanges,
}

impl fmt::Debug for ManagementRelay {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ManagementRelay")
            .field("executable", &self.executable)
            .field("runtime_dir", &self.runtime_dir)
            .finish_non_exhaustive()
    }
}

struct RelayState {
    process: Option<Arc<RelayProcess>>,
    last_spawn_failure: Option<Instant>,
}

struct RelayWriter {
    stdin: ChildStdin,
    next: u64,
}

type PendingMap = Arc<Mutex<HashMap<u64, mpsc::SyncSender<io::Result<Value>>>>>;

struct RelayProcess {
    child: Mutex<Child>,
    writer: Mutex<RelayWriter>,
    pending: PendingMap,
    alive: AtomicBool,
}

impl Drop for RelayProcess {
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
            "Invalid management response frame",
        ));
    }
    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(io::Error::other)
}

/// Why the Host refused, in a sentence it wrote for the user.
#[derive(Debug)]
pub struct HostReason(pub String, pub Option<String>);

impl fmt::Display for HostReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for HostReason {}

/// Which refusal it is, such as `taken_over`. A bridge or Host that names none
/// leaves only the sentence.
pub fn host_code(error: &io::Error) -> Option<&str> {
    error.get_ref()?.downcast_ref::<HostReason>()?.1.as_deref()
}

pub fn host_reason(error: &io::Error) -> Option<&str> {
    let reason = error.get_ref()?.downcast_ref::<HostReason>()?;
    Some(&reason.0)
}

fn error_from_response(response: &Value) -> io::Error {
    let kind = match response["errorKind"].as_str() {
        Some("timeout") => ErrorKind::TimedOut,
        Some("not_running" | "disconnected" | "heartbeat_exhausted") => ErrorKind::NotConnected,
        _ => ErrorKind::Other,
    };
    let code = response["errorCode"].as_str().map(str::to_owned);
    // The code is kept also when the sentence could not be shown.
    let unsaid = code.is_some().then_some("Alera refused the request.");
    if let Some(reason) = response["reason"].as_str().or(unsaid) {
        return io::Error::new(kind, HostReason(reason.to_owned(), code));
    }
    let message = response["error"]
        .as_str()
        .unwrap_or("Management request failed or outcome unknown; refresh before retrying");
    io::Error::new(kind, message)
}

fn response_value(response: Value, id: u64) -> io::Result<Value> {
    if response["id"].as_u64() != Some(id) {
        return Err(io::Error::other(
            "Management request failed or outcome unknown; refresh before retrying",
        ));
    }
    if response.get("error").is_some() {
        return Err(error_from_response(&response));
    }
    response
        .get("result")
        .filter(|v| v.is_object())
        .cloned()
        .ok_or_else(|| io::Error::other("Missing management response"))
}

fn fail_all_pending(pending: &PendingMap, reason: &str) {
    if let Ok(mut map) = pending.lock() {
        for (_, tx) in map.drain() {
            let _ = tx.send(Err(io::Error::new(ErrorKind::NotConnected, reason)));
        }
    }
}

impl RelayProcess {
    fn spawn(
        executable: &Path,
        runtime_dir: &Path,
        changes: SessionChanges,
    ) -> io::Result<Arc<Self>> {
        let mut child = windowless_command(executable)
            .arg("native-management-bridge")
            .arg("--runtime-dir")
            .arg(runtime_dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::Error::other("Management CLI pipes unavailable"));
        };
        let process = Arc::new(Self {
            child: Mutex::new(child),
            writer: Mutex::new(RelayWriter { stdin, next: 1 }),
            pending: Arc::new(Mutex::new(HashMap::new())),
            alive: AtomicBool::new(true),
        });
        let reader_process = Arc::clone(&process);
        let link = changes.open_link();
        thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                match read_frame(&mut reader) {
                    Ok(Some(value)) => {
                        if value["event"].is_string() {
                            changes.note(link, &value);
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
                        changes.close_link(link);
                        reader_process.alive.store(false, Ordering::Release);
                        fail_all_pending(
                            &reader_process.pending,
                            "Management relay disconnected",
                        );
                        break;
                    }
                    Err(_) => {
                        changes.close_link(link);
                        reader_process.alive.store(false, Ordering::Release);
                        fail_all_pending(
                            &reader_process.pending,
                            "Management relay frame error",
                        );
                        break;
                    }
                }
            }
        });
        Ok(process)
    }

    fn request(&self, method: &str, payload: &Value) -> io::Result<Value> {
        let (tx, rx) = mpsc::sync_channel(1);
        let id = {
            let mut writer = self
                .writer
                .lock()
                .map_err(|_| io::Error::other("Management relay writer lock failed"))?;
            let id = writer.next;
            writer.next = writer
                .next
                .checked_add(1)
                .ok_or_else(|| io::Error::other("Management request ID exhausted"))?;
            let mut frame =
                serde_json::to_vec(&json!({"id": id, "method": method, "payload": payload}))
                    .map_err(io::Error::other)?;
            if frame.len() > 1024 * 1024 {
                return Err(io::Error::other("Management request exceeded limit"));
            }
            frame.push(b'\n');
            if let Ok(mut pending) = self.pending.lock() {
                pending.insert(id, tx);
            } else {
                return Err(io::Error::other("Management relay pending lock failed"));
            }
            if let Err(error) = writer.stdin.write_all(&frame).and_then(|()| writer.stdin.flush()) {
                self.alive.store(false, Ordering::Release);
                if let Ok(mut pending) = self.pending.lock() {
                    pending.remove(&id);
                }
                return Err(io::Error::new(ErrorKind::NotConnected, error.to_string()));
            }
            id
        };
        let timeout = match method {
            "actionDecision" => Duration::from_secs(190),
            "usageProfiles" => Duration::from_secs(100),
            "startRoomWorker" | "startRemoteRoomWorker" | "roomAgentModels" | "roomReview"
            | "reopenRoomWorker" => {
                Duration::from_secs(70)
            }
            "remoteAgentModels" => Duration::from_secs(100),
            // Longer than the relay, which waits 100 seconds for these.
            "remoteResults" | "remoteResultDiff" => Duration::from_secs(110),
            _ => Duration::from_secs(20),
        };
        match rx.recv_timeout(timeout) {
            Ok(Ok(response)) => response_value(response, id),
            Ok(Err(error)) => Err(error),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if let Ok(mut pending) = self.pending.lock() {
                    pending.remove(&id);
                }
                // Keep the multiplexed relay alive for concurrent reads and
                // Classic-style heartbeat probing on the underlying Host socket.
                Err(io::Error::new(
                    ErrorKind::TimedOut,
                    "Management request timed out; outcome unknown",
                ))
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                self.alive.store(false, Ordering::Release);
                Err(io::Error::new(
                    ErrorKind::NotConnected,
                    "Management relay disconnected",
                ))
            }
        }
    }
}

impl ManagementRelay {
    pub fn new(executable: PathBuf, runtime_dir: PathBuf) -> Self {
        Self {
            executable,
            runtime_dir,
            state: Arc::new(Mutex::new(RelayState {
                process: None,
                last_spawn_failure: None,
            })),
            changes: SessionChanges::default(),
        }
    }

    /// What the Host said about changed conversations.
    pub fn changes(&self) -> &SessionChanges {
        &self.changes
    }

    /// The program in use. It stays the same for as long as nothing broke.
    pub fn process_id(&self) -> Option<u32> {
        let state = self.state.lock().ok()?;
        let process = state.process.as_ref()?;
        let running = process.alive.load(Ordering::Acquire);
        let child = process.child.lock().ok()?;
        running.then(|| child.id())
    }

    pub fn matches(&self, executable: &Path, runtime_dir: &Path) -> bool {
        self.executable == executable && self.runtime_dir == runtime_dir
    }

    pub fn request(&self, method: &str, payload: Value) -> io::Result<Value> {
        let process = {
            let mut guard = self
                .state
                .lock()
                .map_err(|_| io::Error::other("Management relay lock failed"))?;
            if let Some(existing) = &guard.process {
                if existing.alive.load(Ordering::Acquire) {
                    Arc::clone(existing)
                } else {
                    guard.process = None;
                    self.spawn_locked(&mut guard)?
                }
            } else {
                self.spawn_locked(&mut guard)?
            }
        };
        let result = process.request(method, &payload);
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

    fn spawn_locked(&self, guard: &mut RelayState) -> io::Result<Arc<RelayProcess>> {
        if guard
            .last_spawn_failure
            .is_some_and(|failed_at| failed_at.elapsed() < SPAWN_COOLDOWN)
        {
            return Err(io::Error::new(
                ErrorKind::NotConnected,
                "Management relay reconnecting",
            ));
        }
        match RelayProcess::spawn(&self.executable, &self.runtime_dir, self.changes.clone()) {
            Ok(process) => {
                guard.last_spawn_failure = None;
                guard.process = Some(Arc::clone(&process));
                Ok(process)
            }
            Err(error) => {
                guard.last_spawn_failure = Some(Instant::now());
                Err(error)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_reason_of_the_host_is_a_reason() {
        let refused = |response| response_value(response, 1).unwrap_err();
        let told = refused(json!({"id":1,"error":"x","errorKind":"host_error",
            "reason":"The worktree is being changed."}));
        assert_eq!(host_reason(&told), Some("The worktree is being changed."));
        let silent = refused(json!({"id":1,"error":"x","reason":null}));
        assert_eq!(host_reason(&silent), None);
        assert_eq!(host_code(&told), None);
        let named = refused(json!({"id":1,"error":"x","errorKind":"host_error",
            "reason":"Confirm to go on anyway.","errorCode":"taken_over"}));
        assert_eq!(host_code(&named), Some("taken_over"));
    }

    #[test]
    fn management_relay_frames_are_bounded_and_exact() {
        let mut reader = io::Cursor::new(b"{\"id\":1,\"result\":{}}\n".to_vec());
        let response = read_frame(&mut reader).unwrap().unwrap();
        assert_eq!(response_value(response.clone(), 1).unwrap(), json!({}));
        assert!(response_value(response, 2).is_err());
        assert_eq!(
            response_value(json!({"id":1,"error":"timeout","errorKind":"timeout"}), 1)
                .unwrap_err()
                .kind(),
            ErrorKind::TimedOut
        );
        assert_eq!(
            response_value(
                json!({"id":1,"error":"dead","errorKind":"heartbeat_exhausted"}),
                1
            )
            .unwrap_err()
            .kind(),
            ErrorKind::NotConnected
        );
        assert!(read_frame(&mut io::Cursor::new(b"{}")).is_err());
        assert!(read_frame(&mut io::Cursor::new(vec![b'a'; MAX_FRAME + 1])).is_err());
    }

    #[test]
    fn cloned_management_relay_shares_single_process_state() {
        let first = ManagementRelay::new("alera.exe".into(), "runtime".into());
        let second = first.clone();
        assert!(Arc::ptr_eq(&first.state, &second.state));
        first.changes.open_link();
        first.changes.note(1, &json!({"event":"managementSessionChanged",
            "payload":{"managementSessionId":"a"}}));
        assert_eq!(second.changes().count(), 1);
        assert!(second.matches(Path::new("alera.exe"), Path::new("runtime")));
    }
}
