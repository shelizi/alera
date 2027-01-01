//! Reconnectable, loopback-only control plane for isolated Rust PTY Workers.
//!
//! Every Worker owns its native PTY and shell; Windows additionally owns a
//! Job Object. A Host crash closes its socket, but a replacement Host can
//! authenticate to resume its bounded output tail and original shell.
//! This is only used when ALERA_TERMINAL_WORKER_PROCESS is explicitly enabled.

use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
#[cfg(unix)]
use std::os::unix::fs::{MetadataExt, PermissionsExt};
#[cfg(windows)]
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use alera_core::runtime::{create_private_runtime_file, prepare_private_runtime_directory};
use portable_pty::{MasterPty, PtySize};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
#[cfg(windows)]
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
};

use super::{read_frame_bounded, write_frame, MAX_WRITE_BYTES};
use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::resources::{
    seal_shell_process, sealed_process_is_running, ShellProcess,
};

#[path = "pty_worker_recovery_listener.rs"]
mod listener;
use listener::RecoveryAcceptLoop;

#[path = "pty_worker_codex_wrappers.rs"]
mod codex_wrappers;
#[path = "pty_worker_history_alignment.rs"]
mod history_alignment;
pub(super) use codex_wrappers::codex_wrappers_in_use;
pub(super) const MAX_HISTORY_BYTES: usize = history_alignment::MAX_HISTORY_BYTES;

#[cfg(windows)]
#[path = "pty_worker_acl.rs"]
mod acl;

#[cfg(unix)]
fn verify_unix_registry_path(path: &Path, directory: bool) -> io::Result<()> {
    let metadata = std::fs::symlink_metadata(path)?;
    if metadata.file_type().is_symlink()
        || if directory {
            !metadata.is_dir()
        } else {
            !metadata.is_file()
        }
        || metadata.uid() != unsafe { libc::geteuid() }
        || metadata.permissions().mode() & 0o077 != 0
    {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Unix PTY Worker token path must be user-owned and private",
        ));
    }
    Ok(())
}

pub(super) fn protect_registry(path: &Path, directory: bool) -> io::Result<()> {
    #[cfg(windows)]
    return acl::protect_path(path, directory);
    #[cfg(unix)]
    return verify_unix_registry_path(path, directory);
}

const SCHEMA_VERSION: u32 = 2;
const RECOVERY_BACKLOG_MAX: usize = 4 * 1024 * 1024;
const CONNECTION_TIMEOUT: Duration = Duration::from_secs(3);
const FINAL_OUTPUT_IDLE: Duration = Duration::from_millis(250);
const FINAL_OUTPUT_TIMEOUT: Duration = Duration::from_secs(5);
// Each unauthenticated connection previously spawned an unbounded OS thread
// and could request a 4 MiB frame before presenting its token. Keep both
// resource budgets small even if local software opens many idle connections.
const MAX_CLIENT_CONNECTIONS: usize = 8;
const MAX_AUTH_FRAME_BYTES: usize = 4096;

#[derive(Default)]
struct ClientSlots(AtomicUsize);

struct ClientPermit(Arc<ClientSlots>);

impl ClientSlots {
    fn try_acquire(self: &Arc<Self>) -> Option<ClientPermit> {
        self.0
            .try_update(Ordering::AcqRel, Ordering::Acquire, |current| {
                (current < MAX_CLIENT_CONNECTIONS).then_some(current + 1)
            })
            .ok()?;
        Some(ClientPermit(Arc::clone(self)))
    }
}

impl Drop for ClientPermit {
    fn drop(&mut self) {
        self.0 .0.fetch_sub(1, Ordering::AcqRel);
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WorkerRecord {
    schema_version: u32,
    session_id: String,
    workspace_id: String,
    tab_id: String,
    working_directory: String,
    worker_pid: u32,
    worker_start_time: u64,
    shell_pid: u32,
    // Additive schema-2 field. Old workers omit it; old hosts ignore it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    shell_creation_filetime: Option<u64>,
    // Additive as well. Older workers forward and count the startup cursor
    // query that the Host removes, so their cursors may be 4 bytes ahead.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    answers_startup_query: bool,
    // Additive. The folder of the Codex launcher that this shell has on its
    // PATH, empty for none. Older workers omit it, and then nobody knows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    codex_wrapper: Option<String>,
    port: u16,
    token: String,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct AuthRequest {
    session_id: String,
    token: String,
    resume_cursor: u64,
}

fn manifest_path(runtime_dir: &Path, session_id: &str) -> PathBuf {
    let name = hex::encode(Sha256::digest(session_id.as_bytes()));
    runtime_dir.join("pty-workers").join(format!("{name}.json"))
}

/// The final manifest already has a 64-character hashed name. Appending a
/// second full UUID to that name for its atomic temporary file exceeded
/// Windows MAX_PATH in otherwise valid nested worktrees (error 123).
/// Keep the temporary file in the SAME private directory for atomic rename,
/// with an independent 128-bit nonce and no repeated session hash.
fn temporary_manifest_path(registry: &Path) -> PathBuf {
    registry
        .parent()
        .expect("PTY worker registry has a private parent directory")
        .join(format!(".pty-{}.tmp", uuid::Uuid::new_v4().simple()))
}

fn read_record(path: &Path) -> HostResult<Option<WorkerRecord>> {
    if let Some(parent) = path.parent() {
        if parent.exists() {
            #[cfg(windows)]
            acl::protect_path(parent, true)
                .map_err(|e| HostError::state(format!("PTY worker registry ACL: {e}")))?;
            #[cfg(unix)]
            verify_unix_registry_path(parent, true)
                .map_err(|e| HostError::state(format!("PTY worker registry permissions: {e}")))?;
        }
    }
    if path.exists() {
        #[cfg(windows)]
        acl::protect_path(path, false)
            .map_err(|e| HostError::state(format!("PTY worker token ACL: {e}")))?;
        #[cfg(unix)]
        verify_unix_registry_path(path, false)
            .map_err(|e| HostError::state(format!("PTY worker token permissions: {e}")))?;
    }
    let data = match std::fs::read(path) {
        Ok(data) => data,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(HostError::state(format!(
                "PTY worker registry unavailable: {error}"
            )))
        }
    };
    if data.len() > 8192 {
        return Err(HostError::state("PTY worker registry exceeds size limit"));
    }
    let record: WorkerRecord = serde_json::from_slice(&data)
        .map_err(|error| HostError::state(format!("PTY worker registry is invalid: {error}")))?;
    if record.schema_version != SCHEMA_VERSION
        || record.token.len() != 36
        || record.port == 0
        || record.worker_pid == 0
        || record.worker_start_time == 0
    {
        return Err(HostError::state(
            "PTY worker registry has unsupported identity",
        ));
    }
    Ok(Some(record))
}

fn worker_is_alive(record: &WorkerRecord) -> bool {
    sealed_process_is_running(ShellProcess::coarse(
        record.worker_pid,
        record.worker_start_time,
    ))
}

/// Never start a replacement until the sealed old worker has exited. It need
/// not be reaped: its reader thread does that, and may itself wait for the
/// Host actor, which is waiting here.
/// A live worker (even with a closed socket or different tab) stays protected.
fn wait_for_worker_shutdown(record: &WorkerRecord) -> bool {
    wait_for_worker_shutdown_for(record, Duration::from_secs(3))
}

fn wait_for_worker_shutdown_for(record: &WorkerRecord, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        if !worker_is_alive(record) {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        thread::sleep(Duration::from_millis(25));
    }
}

/// An existing worker must never be silently replaced because its host cannot
/// contact it; creating a second shell under the same session id is unsafe.
pub(super) fn has_recoverable_worker(runtime_dir: &Path, session_id: &str, tab_id: &str) -> bool {
    read_record(&manifest_path(runtime_dir, session_id))
        .ok()
        .flatten()
        .is_some_and(|record| {
            record.session_id == session_id && record.tab_id == tab_id && worker_is_alive(&record)
        })
}

pub(super) struct WorkerAttachment {
    pub(super) worker_pid: u32,
    #[cfg(unix)]
    pub(super) worker_start_time: u64,
    pub(super) stream: TcpStream,
    #[cfg(windows)]
    pub(super) process: Arc<OwnedHandle>,
    pub(super) shell_pid: u32,
    #[cfg(windows)]
    pub(super) shell_creation_filetime: Option<u64>,
    pub(super) replay_start_cursor: u64,
    pub(super) working_directory: String,
    /// Output that was read during the handshake and still has to be shown.
    pub(super) unread_output: Vec<u8>,
    /// The Host must not answer the startup cursor query of this terminal.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub(super) startup_query_settled: bool,
}

/// None means there is no live worker and a new shell may be spawned. If a
/// worker still exists, every protocol/authorization failure is a hard error.
/// `history` is the saved output that ends at `resume_cursor`.
pub(super) fn attach_existing(
    runtime_dir: &Path,
    session_id: &str,
    tab_id: &str,
    resume_cursor: u64,
    history: &[u8],
) -> HostResult<Option<WorkerAttachment>> {
    let Some(record) = read_record(&manifest_path(runtime_dir, session_id))? else {
        return Ok(None);
    };
    if record.session_id != session_id {
        return Err(HostError::state(
            "PTY worker registry identity does not match the requested terminal",
        ));
    }
    if record.tab_id != tab_id {
        // A new Tab may reuse a session ID immediately after explicit
        // termination. Only a verifiably dead prior worker may be replaced.
        if wait_for_worker_shutdown(&record) {
            return Ok(None);
        }
        return Err(HostError::state(
            "PTY worker registry identity does not match the requested terminal",
        ));
    }
    if !worker_is_alive(&record) {
        // A stale manifest is not a reason to attach to a recycled PID.
        // A fresh worker will replace it only after this check.
        return Ok(None);
    }
    let address = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), record.port);
    let mut stream = match TcpStream::connect_timeout(&address, CONNECTION_TIMEOUT) {
        Ok(stream) => stream,
        Err(_error) if wait_for_worker_shutdown(&record) => return Ok(None),
        Err(error) => {
            return Err(HostError::state(format!(
                "live PTY worker cannot be reconnected: {error}"
            )));
        }
    };
    stream
        .set_nodelay(true)
        .map_err(|error| HostError::state(error.to_string()))?;
    stream
        .set_read_timeout(Some(CONNECTION_TIMEOUT))
        .map_err(|error| HostError::state(error.to_string()))?;
    stream
        .set_write_timeout(Some(CONNECTION_TIMEOUT))
        .map_err(|error| HostError::state(error.to_string()))?;
    let probe_bytes = if cfg!(windows) && !record.answers_startup_query {
        history_alignment::probe_bytes(resume_cursor, history)
    } else {
        0
    };
    let requested_cursor = resume_cursor - probe_bytes;
    let request = serde_json::to_vec(&AuthRequest {
        session_id: session_id.to_string(),
        token: record.token.clone(),
        resume_cursor: requested_cursor,
    })
    .map_err(|error| HostError::state(error.to_string()))?;
    write_frame(&mut stream, b'A', &request).map_err(|error| {
        HostError::state(format!("PTY worker reconnection handshake failed: {error}"))
    })?;
    let mut header = [0u8; 13];
    stream
        .read_exact(&mut header)
        .map_err(|error| HostError::state(format!("PTY worker reconnection rejected: {error}")))?;
    if header[0] != b'R' {
        return Err(HostError::state(
            "PTY worker reconnection returned invalid response",
        ));
    }
    let shell_pid = u32::from_le_bytes(header[1..5].try_into().unwrap());
    let mut replay_start_cursor = u64::from_le_bytes(header[5..13].try_into().unwrap());
    if shell_pid != record.shell_pid || replay_start_cursor < requested_cursor {
        return Err(HostError::state(
            "PTY worker returned inconsistent stream or shell identity",
        ));
    }
    let mut alignment = history_alignment::Alignment::default();
    if replay_start_cursor < resume_cursor {
        let overlap = (resume_cursor - replay_start_cursor) as usize;
        alignment = history_alignment::align(&mut stream, history, overlap).map_err(|error| {
            HostError::state(format!("PTY worker output cannot be continued: {error}"))
        })?;
        replay_start_cursor = resume_cursor;
    }
    // Open and seal the process after authenticating; a recycled PID or
    // replaced executable cannot satisfy both this check and the stored time.
    if !worker_is_alive(&record) {
        return Err(HostError::state(
            "PTY worker changed identity during reconnect",
        ));
    }
    #[cfg(windows)]
    let handle = unsafe {
        OpenProcess(
            PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE,
            false,
            record.worker_pid,
        )
    }
    .map_err(|error| HostError::state(format!("PTY worker handle unavailable: {error}")))?;
    #[cfg(windows)]
    let handle = unsafe { OwnedHandle::from_raw_handle(handle.0) };
    stream
        .set_read_timeout(None)
        .map_err(|error| HostError::state(error.to_string()))?;
    Ok(Some(WorkerAttachment {
        worker_pid: record.worker_pid,
        #[cfg(unix)]
        worker_start_time: record.worker_start_time,
        stream,
        #[cfg(windows)]
        process: Arc::new(handle),
        shell_pid,
        #[cfg(windows)]
        shell_creation_filetime: record.shell_creation_filetime,
        replay_start_cursor,
        working_directory: record.working_directory,
        unread_output: alignment.unread,
        startup_query_settled: record.answers_startup_query || alignment.found,
    }))
}

struct OutputTail {
    end: u64,
    limit: usize,
    tail: VecDeque<u8>,
    socket: Option<TcpStream>,
    generation: u64,
}

impl OutputTail {
    fn push(&mut self, bytes: &[u8]) {
        self.end = self.end.saturating_add(bytes.len() as u64);
        if bytes.len() >= self.limit {
            self.tail.clear();
            self.tail
                .extend(bytes[bytes.len() - self.limit..].iter().copied());
        } else {
            self.tail.extend(bytes.iter().copied());
            while self.tail.len() > self.limit {
                self.tail.pop_front();
            }
        }
        if let Some(socket) = self.socket.as_mut() {
            if socket.write_all(bytes).is_err() {
                self.socket.take();
            }
        }
    }

    fn replay_from(&self, cursor: u64) -> (u64, Vec<u8>) {
        let begin = self.end.saturating_sub(self.tail.len() as u64);
        let start = cursor.max(begin);
        let count = (start - begin) as usize;
        (start, self.tail.iter().skip(count).copied().collect())
    }
}

#[derive(Clone)]
pub(super) struct RecoveryOutput(Arc<Mutex<OutputTail>>);

impl RecoveryOutput {
    pub(super) fn forward(&self, bytes: &[u8]) {
        if let Ok(mut tail) = self.0.lock() {
            tail.push(bytes);
        }
    }
}

pub(super) struct WorkerRecoveryServer {
    tail: Arc<Mutex<OutputTail>>,
    accept_loop: RecoveryAcceptLoop,
    initial_host_attached: Arc<AtomicBool>,
    registry: PathBuf,
    worker_pid: u32,
}

impl WorkerRecoveryServer {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn start(
        runtime_dir: &Path,
        session_id: &str,
        workspace_id: &str,
        tab_id: &str,
        working_directory: &str,
        shell_pid: u32,
        shell_creation_filetime: Option<u64>,
        initial_cursor: u64,
        max_backlog_bytes: usize,
        writer: Arc<Mutex<Option<Box<dyn Write + Send>>>>,
        master: Arc<Mutex<Option<Box<dyn MasterPty + Send>>>>,
        codex_wrapper: String,
    ) -> anyhow::Result<Self> {
        if session_id.is_empty() || tab_id.is_empty() || shell_pid == 0 {
            anyhow::bail!("PTY worker recovery identity is incomplete");
        }
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let worker_pid = std::process::id();
        let worker_start_time = seal_shell_process(worker_pid)
            .ok_or_else(|| anyhow::anyhow!("cannot seal PTY worker process identity"))?
            .start_time;
        let registry = manifest_path(runtime_dir, session_id);
        let parent = registry
            .parent()
            .expect("registry path includes workers directory");
        prepare_private_runtime_directory(parent)?;
        #[cfg(windows)]
        acl::protect_path(parent, true)?;
        #[cfg(unix)]
        verify_unix_registry_path(parent, true)?;
        let record = WorkerRecord {
            schema_version: SCHEMA_VERSION,
            session_id: session_id.to_string(),
            workspace_id: workspace_id.to_string(),
            tab_id: tab_id.to_string(),
            working_directory: working_directory.to_string(),
            worker_pid,
            worker_start_time,
            shell_pid,
            shell_creation_filetime,
            answers_startup_query: true,
            codex_wrapper: Some(codex_wrapper),
            port: listener.local_addr()?.port(),
            token: uuid::Uuid::new_v4().to_string(),
        };
        // No shell environment or API credentials ever enter the manifest.
        let body = serde_json::to_vec(&record)?;
        let tmp = temporary_manifest_path(&registry);
        let write_result = (|| -> io::Result<()> {
            let mut file = create_private_runtime_file(&tmp)?;
            file.write_all(&body)?;
            file.sync_all()?;
            #[cfg(windows)]
            acl::protect_path(&tmp, false)?;
            #[cfg(unix)]
            verify_unix_registry_path(&tmp, false)?;
            std::fs::rename(&tmp, &registry)
        })();
        if write_result.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        write_result
            .map_err(|error| anyhow::anyhow!("PTY worker registry atomic publish: {error}"))?;

        let tail = Arc::new(Mutex::new(OutputTail {
            end: initial_cursor,
            limit: max_backlog_bytes.clamp(64 * 1024, RECOVERY_BACKLOG_MAX),
            tail: VecDeque::new(),
            socket: None,
            generation: 0,
        }));
        let initial_host_attached = Arc::new(AtomicBool::new(false));
        let thread_tail = Arc::clone(&tail);
        let thread_attached = Arc::clone(&initial_host_attached);
        let thread_record = record.clone();
        let client_slots = Arc::new(ClientSlots::default());
        let accept_loop = match RecoveryAcceptLoop::start(listener, move |stream, _| {
            let Some(permit) = client_slots.try_acquire() else {
                // Drop the socket without spawning another OS thread.
                // The active Host is unaffected.
                return;
            };
            let stream_tail = Arc::clone(&thread_tail);
            let stream_writer = Arc::clone(&writer);
            let stream_master = Arc::clone(&master);
            let current_record = thread_record.clone();
            let attached = Arc::clone(&thread_attached);
            let _ = thread::Builder::new()
                .name("alera-pty-worker-client".to_string())
                .spawn(move || {
                    // Dropped on any path out of serve_client,
                    // including failed auth or disconnected Host.
                    let _permit = permit;
                    serve_client(
                        stream,
                        current_record,
                        stream_tail,
                        stream_writer,
                        stream_master,
                        attached,
                    );
                });
        }) {
            Ok(accept_loop) => accept_loop,
            Err(error) => {
                let _ = std::fs::remove_file(&registry);
                return Err(error.into());
            }
        };
        Ok(Self {
            tail,
            accept_loop,
            initial_host_attached,
            registry,
            worker_pid,
        })
    }

    pub(super) fn output(&self) -> RecoveryOutput {
        RecoveryOutput(Arc::clone(&self.tail))
    }

    /// A one-shot shell may exit before the parent Host authenticates and
    /// constructs its PTY streams. Delay worker cleanup for a bounded period
    /// until the first token-authorized Host has confirmed the attachment.
    pub(super) fn wait_for_initial_host_attachment(&self) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !self.initial_host_attached.load(Ordering::Acquire) && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
    }

    /// Delivers the last output and ends the Host's connection in order.
    /// Exiting with the socket still open resets it on Windows, which drops
    /// output the Host has not read yet and looks like a failure there.
    pub(super) fn finish(&self, output_done: impl Fn() -> bool) {
        // The PTY can stay open after the shell, held by ConPTY or by a
        // background process, so wait only while output keeps arriving.
        let deadline = Instant::now() + FINAL_OUTPUT_TIMEOUT;
        let mut last = (self.output_end(), Instant::now());
        while !output_done() && last.1.elapsed() < FINAL_OUTPUT_IDLE && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
            let end = self.output_end();
            if end != last.0 {
                last = (end, Instant::now());
            }
        }
        let socket = self.tail.lock().ok().and_then(|mut tail| tail.socket.take());
        if let Some(socket) = socket {
            let _ = socket.shutdown(Shutdown::Both);
        }
    }

    fn output_end(&self) -> u64 {
        self.tail.lock().map_or(0, |tail| tail.end)
    }
}

impl Drop for WorkerRecoveryServer {
    fn drop(&mut self) {
        self.accept_loop.stop();
        // Prevent an older worker from removing a newer generation's record.
        if let Ok(Some(record)) = read_record(&self.registry) {
            if record.worker_pid == self.worker_pid {
                let _ = std::fs::remove_file(&self.registry);
            }
        }
    }
}

fn serve_client(
    mut stream: TcpStream,
    record: WorkerRecord,
    tail: Arc<Mutex<OutputTail>>,
    writer: Arc<Mutex<Option<Box<dyn Write + Send>>>>,
    master: Arc<Mutex<Option<Box<dyn MasterPty + Send>>>>,
    initial_host_attached: Arc<AtomicBool>,
) {
    // A connection accepted from a nonblocking listener may inherit that
    // socket mode on Windows. After auth, the input reader must block for
    // subsequent terminal keystrokes rather than treating WouldBlock as EOF.
    if stream.set_nonblocking(false).is_err() {
        return;
    }
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(CONNECTION_TIMEOUT));
    let _ = stream.set_write_timeout(Some(CONNECTION_TIMEOUT));
    let Ok(Some((b'A', payload))) = read_frame_bounded(&mut stream, MAX_AUTH_FRAME_BYTES) else {
        return;
    };
    let Ok(auth) = serde_json::from_slice::<AuthRequest>(&payload) else {
        return;
    };
    if auth.session_id != record.session_id || auth.token != record.token {
        return;
    }
    let Ok(mut state) = tail.lock() else { return };
    if auth.resume_cursor > state.end {
        return;
    }
    let (start, replay) = state.replay_from(auth.resume_cursor);
    let mut header = Vec::with_capacity(13);
    header.push(b'R');
    header.extend_from_slice(&record.shell_pid.to_le_bytes());
    header.extend_from_slice(&start.to_le_bytes());
    if stream
        .write_all(&header)
        .and_then(|_| stream.write_all(&replay))
        .is_err()
    {
        return;
    }
    // Only the most recent authenticated owner may supply input.
    if let Some(old) = state.socket.take() {
        let _ = old.shutdown(Shutdown::Both);
    }
    if let Ok(outgoing) = stream.try_clone() {
        state.socket = Some(outgoing);
    } else {
        return;
    }
    state.generation = state.generation.wrapping_add(1);
    let generation = state.generation;
    drop(state);
    let _ = stream.set_read_timeout(None);
    while let Ok(Some((kind, payload))) = read_frame_bounded(&mut stream, MAX_WRITE_BYTES) {
        if tail
            .lock()
            .map_or(true, |state| state.generation != generation)
        {
            break;
        }
        match kind {
            // Acknowledgment only after token authentication, not merely a
            // TCP connection or a Host reading the greeting header.
            b'H' if payload.is_empty() => {
                initial_host_attached.store(true, Ordering::Release);
            }
            b'W' if payload.len() <= MAX_WRITE_BYTES => {
                let Ok(mut locked) = writer.lock() else { break };
                let Some(pty) = locked.as_mut() else { break };
                if pty.write_all(&payload).and_then(|_| pty.flush()).is_err() {
                    break;
                }
            }
            b'R' if payload.len() == 4 => {
                let cols = u16::from_le_bytes([payload[0], payload[1]]);
                let rows = u16::from_le_bytes([payload[2], payload[3]]);
                let Ok(locked) = master.lock() else { break };
                let Some(pty) = locked.as_ref() else { break };
                let _ = pty.resize(PtySize {
                    cols,
                    rows,
                    pixel_width: 0,
                    pixel_height: 0,
                });
            }
            _ => break,
        }
    }
    // A superseded Host connection must never close the new owner's socket.
    if let Ok(mut state) = tail.lock() {
        if state.generation == generation {
            state.socket.take();
        }
    }
}

#[cfg(test)]
#[path = "pty_worker_recovery_tests.rs"]
mod tests;
