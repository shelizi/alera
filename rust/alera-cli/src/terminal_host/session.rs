use std::collections::{HashMap, HashSet};
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{sync_channel, SyncSender};
use std::sync::Arc;

use chrono::{DateTime, Utc};
use portable_pty::{ChildKiller, MasterPty, PtySize};
use serde_json::{json, Value};

use crate::terminal_host::buffer::ScrollbackBuffer;
use crate::terminal_host::history_repository::{
    TerminalHostCheckpoint, TerminalHostHistoryRepository,
};
use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::protocol::{
    encode_byte_slices, encode_three_byte_slices, TerminalHostLaunch,
};
use crate::terminal_host::resources::ShellProcess;

#[cfg(test)]
use crate::terminal_host::resources::seal_shell_process;

mod checkpoint_restore;
#[cfg(any(windows, test))]
mod conpty_cursor_query;
#[cfg(test)]
mod driver_test_stub;
mod history_page;
mod input_queue;
mod instance_state;
mod io_threads;

/// Part of the error of a management input that never reached the Terminal.
pub(crate) const NOT_TYPED: &str = "revoked before paste";
/// The same, when the text was pasted and only Enter is missing.
pub(crate) const NOT_SUBMITTED: &str = "revoked before submit";
mod line_checkpoint;
mod mode_tracker;
mod output_age;
mod output_backpressure;
mod output_batching;
pub(super) mod portable_checkpoint;
mod pty_spawn;
#[cfg(any(windows, unix))]
pub(crate) mod pty_worker;
mod shell_family;
#[cfg(unix)]
mod shell_tree_termination;
mod termination;
#[cfg(test)]
mod tests;
mod title_tracker;
#[cfg(windows)]
pub(crate) mod windows_process_job;
pub(crate) mod workspace_shutdown;

#[cfg(windows)]
use conpty_cursor_query::StartupCursorQuery;
#[cfg(test)]
use input_queue::PtyDeferredWrite;
use input_queue::PtyWrite;
use instance_state::next_session_instance_id;
use io_threads::{spawn_reader, spawn_writer};
use mode_tracker::TerminalModeTracker;
use pty_spawn::{spawn_pty, SpawnedPty};
use title_tracker::TerminalTitleTracker;
#[cfg(windows)]
use windows_process_job::WindowsProcessJob;

const INPUT_QUEUE_CAPACITY: usize = 64;

fn resumed_output_stream_bytes(previous: u64, scrollback_len: usize) -> u64 {
    previous.max(scrollback_len as u64)
}

/// A message produced by a session's PTY reader thread.
#[derive(Debug)]
pub enum PtyEvent {
    Output(Vec<u8>),
    #[cfg(windows)]
    ChildExited,
    Exit(i32),
    Error(String),
    InputWritten {
        completion: PtyWriteCompletion,
        error: Option<String>,
    },
}

#[derive(Debug)]
pub enum PtyWriteCompletion {
    ManagementAgentMessage {
        generation: String,
        action_id: String,
        session_instance_id: u64,
        permit: crate::terminal_host::orchestration::agent_presence::ManagementInputPermit,
    },
    ClientRequest {
        client_id: u64,
        request_id: i64,
    },
    OrchestrationPaste {
        session_instance_id: u64,
        message_ids: Vec<String>,
        force_submit: bool,
    },
    OrchestrationEnter {
        session_instance_id: u64,
        message_ids: Vec<String>,
    },
    PeerPrompt {
        session_instance_id: u64,
        session_id: String,
        inbox: tokio::sync::mpsc::WeakUnboundedSender<crate::terminal_host::server::ServerCommand>,
        shell: ShellProcess,
        agent: &'static str,
        permit: crate::terminal_host::orchestration::agent_presence::ManagementInputPermit,
    },
    StartupPlain {
        session_instance_id: u64,
    },
    StartupPaste {
        session_instance_id: u64,
    },
    StartupSubmit {
        session_instance_id: u64,
    },
    TerminalPulse {
        session_instance_id: u64,
        active: Arc<AtomicBool>,
    },
    LeadKeyInput {
        session_instance_id: u64,
    },
    #[cfg(windows)]
    ConPtyStartupCursorResponse {
        session_instance_id: u64,
    },
}

/// Raw PTY bytes, not an encoded payload.
///
/// Whether these travel as a binary frame or as base64 inside JSON depends on
/// what each client negotiated, so the encoding decision belongs to the writer
/// and a binary client never pays for base64 at all.
pub struct OutputBatch {
    pub data: Vec<u8>,
}

mod driver;

pub use driver::SessionDriver;

pub struct DurableOutputBatch {
    pub data: Vec<u8>,
    pub sequence: i64,
    pub end_cursor: u64,
}

/// Which Agent a Tab should be drawn as, known before any Hook reports.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct SessionAgentIdentity {
    /// Keep the launch visible until the first hook, even after admission.
    pub(crate) first_message_start: Option<u64>,
    pub(crate) first_message_sent: bool,
    /// The Agent this Tab was created to run.
    pub(crate) declared: Option<String>,
    /// The Agent process last observed below this session's shell.
    pub(crate) detected: Option<&'static str>,
    /// How often a detected Agent process ended or gave way to another.
    pub(crate) departures: u64,
    /// This Host took over a running Terminal. Without a report from its Agent,
    /// only the shell may be left there.
    pub(crate) unheard: bool,
    /// Whether it was already looked for what that Agent does.
    pub(crate) examined: bool,
    /// Set while the only sign of that Agent is a screen that showed it at
    /// work. It is the time of that status, which every report replaces.
    pub(crate) seen_working: Option<chrono::DateTime<chrono::Utc>>,
    /// The Agent the Host relaunched into its saved conversation here.
    pub(crate) resumed: Option<&'static str>,
    /// The Host looks, or looked, for the folder trust question of this launch.
    pub(crate) folder_trust_watched: bool,
}

/// A hosted terminal session. The PTY is read on a dedicated OS thread; other
/// state transitions run in its owning server actor. On Unix, a reaper lease
/// preserves the shell's OS identity while workspace shutdown tracks its jobs.
pub struct Session {
    /// Alera or a program sent something off since the last keys of a window
    /// that shows the Terminal.
    pub(super) other_input: bool,
    #[cfg(unix)]
    child_reaper: Arc<tokio::sync::Mutex<()>>,
    instance_id: u64,
    /// Guards against re-delivery after this PTY accepts its after-ready prompt.
    pub(super) initial_agent_prompt_delivered: bool,
    pub id: String,
    pub workspace_id: String,
    pub tab_id: String,
    /// Provider verified against an exact, registered native history source
    /// before THIS PTY was launched. This is a Tab identity, NOT a Hook state.
    pub(crate) verified_history_provider: Option<String>,
    /// Launch metadata alone never authorizes input or lifecycle control.
    pub(crate) agent_identity: SessionAgentIdentity,
    /// Quoting of the launched shell. Unknown for a process of an earlier Host.
    pub(crate) shell_family: Option<&'static str>,
    /// The process of an earlier Host, still running, and not a new one.
    pub(crate) recovered: bool,
    pub working_directory: String,
    pub clients: HashSet<u64>,
    /// Multiple UI windows can share one Host client connection. Keep their
    /// lease identities separately from the connection-level output cursor.
    pub(super) view_leases: HashMap<u64, HashSet<String>>,
    /// Legacy unscoped views must remain visible even when a token-bearing
    /// window subsequently attaches through the same Host connection.
    pub(super) unscoped_clients: HashSet<u64>,
    /// Workspace identities touched by this live PTY's committed moves.
    /// An absent/corrupt SQLite row must never make the current Host forget
    /// that this process needs explicit transfer recovery before cleanup.
    /// This is local conservative evidence, NOT cross-Host crash attestation.
    pub(super) moved_workspace_fence: HashSet<String>,
    pub driver: SessionDriver,
    /// Last dims a desktop client applied or requested; restored on reclaim
    /// and when the mobile driver releases the session.
    pub desktop_dims: Option<(u16, u16)>,
    /// Dims currently applied to the PTY.
    pub current_dims: (u16, u16),
    output_paused_clients: HashSet<u64>,
    output_resync_pending_clients: HashSet<u64>,
    /// How far into the output stream each client has actually been served.
    ///
    /// It only advances when a frame is accepted by that client's queue, so a
    /// pause or a full queue leaves it where the client really is. That is what
    /// lets a resume send the gap instead of the whole scrollback.
    delivered_output_cursors: HashMap<u64, u64>,
    output_age: output_age::OutputAge,
    stale_output_clients: HashSet<u64>,
    pub(super) buffer: ScrollbackBuffer,
    running: bool,
    exit_code: Option<i32>,
    ended_at: Option<DateTime<Utc>>,
    /// The shell this session spawned, while it is still alive. Cleared on exit
    /// and on terminate: the OS recycles pids, so a stale value would attribute
    /// an unrelated process to this session.
    ///
    /// Carries the start time observed at spawn, because clearing alone is not
    /// enough. The OS reaps the shell before the reader thread reports the
    /// exit, and a pid recycled inside that window would still read as live.
    shell: Option<ShellProcess>,
    master: Option<Box<dyn MasterPty + Send>>,
    input_tx: Option<SyncSender<PtyWrite>>,
    killer: Option<Box<dyn ChildKiller + Send + Sync>>,
    #[cfg(windows)]
    process_job: Option<WindowsProcessJob>,
    #[cfg(windows)]
    worker_process: Option<Arc<std::os::windows::io::OwnedHandle>>,
    #[cfg(windows)]
    conpty_startup_cursor_query: StartupCursorQuery,
    terminated: bool,
    checkpoint_gen: u64,
    checkpoint_armed: bool,
    // Only small metadata is retained, never a second copy of scrollback.
    last_queued_checkpoint: Option<Box<LiveCheckpointStamp>>,
    pub(super) portable_history: Option<portable_checkpoint::PortableHistoryWindow>,
    pub(super) portable_prepare: Option<(u64, uuid::Uuid)>,
    pub(super) portable_geometry_revision: u64,
    output_batch: Vec<u8>,
    output_batch_gen: u64,
    output_batch_armed: bool,
    durable_output_batch: Vec<u8>,
    durable_output_batch_gen: u64,
    durable_output_batch_armed: bool,
    durable_output_batch_sequence: i64,
    output_stream_bytes: u64,
    title_tracker: TerminalTitleTracker,
    mode_tracker: TerminalModeTracker,
}

/// Identity of the last checkpoint handed to this session's write-behind
/// repository. That repository owns retries even after the caller returns.
/// The timestamp is deliberately excluded: a no-op detach is not a change
/// to terminal history. Cursor plus tail length proves an unchanged ring
/// because the live session only appends or trims its scrollback.
#[derive(Default)]
struct LiveCheckpointStamp {
    session_id: String,
    workspace_id: String,
    tab_id: String,
    working_directory: String,
    running: bool,
    exit_code: Option<i32>,
    ended_at: Option<DateTime<Utc>>,
    cursor: u64,
    tail_len: usize,
    max_bytes: usize,
}

impl LiveCheckpointStamp {
    fn matches(&self, session: &Session, max_bytes: usize) -> bool {
        // A saturated cursor no longer proves that the bytes are unchanged.
        session.output_stream_bytes != u64::MAX
            && self.cursor == session.output_stream_bytes
            && self.tail_len == session.buffer.len()
            && self.max_bytes == max_bytes
            && self.session_id == session.id
            && self.workspace_id == session.workspace_id
            && self.tab_id == session.tab_id
            && self.working_directory == session.working_directory
            && self.running == session.running
            && self.exit_code == session.exit_code
            && self.ended_at == session.ended_at
    }
}

impl Session {
    /// Spawn a fresh shell PTY, persist an initial checkpoint, and start the
    /// reader thread.
    #[allow(clippy::too_many_arguments)]
    pub async fn start(
        id: String,
        workspace_id: String,
        tab_id: String,
        working_directory: String,
        runtime_dir: &std::path::Path,
        allow_reconnect: bool,
        recover_only: bool,
        launch: &TerminalHostLaunch,
        cols: u16,
        rows: u16,
        max_bytes: usize,
        initial_scrollback: &[u8],
        initial_output_stream_bytes: u64,
        history: &TerminalHostHistoryRepository,
        on_event: impl Fn(u64, PtyEvent) + Send + Sync + 'static,
    ) -> HostResult<Session> {
        let durable_output_batch_sequence = history
            .next_output_sequence(&id)
            .await
            .map_err(|error| HostError::state(error.to_string()))?;
        #[cfg(any(windows, unix))]
        let (spawned, recovered) = {
            let launch = launch.clone();
            let terminal_handle = id.clone();
            let launch_working_directory = working_directory.clone();
            let worker_runtime_dir = runtime_dir.to_path_buf();
            let worker_workspace_id = workspace_id.clone();
            let worker_tab_id = tab_id.clone();
            let recent_history = initial_scrollback[initial_scrollback
                .len()
                .saturating_sub(pty_worker::MAX_HISTORY_BYTES)..]
                .to_vec();
            tokio::task::spawn_blocking(move || {
                if recover_only {
                    // Critical no-mint boundary: observing a Worker after a
                    // Host crash must *never* call spawn_pty or spawn_worker_pty,
                    // even when its registry disappeared during the attach.
                    if !pty_worker::enabled() || cfg!(test) {
                        return Err(HostError::state(
                            "Existing PTY Worker recovery is unavailable; no Shell was started",
                        ));
                    }
                    return pty_worker::try_recover_worker(
                        &worker_runtime_dir,
                        &terminal_handle,
                        &worker_tab_id,
                        cols,
                        rows,
                        initial_output_stream_bytes,
                        &recent_history,
                    )?
                    .map(|existing| (existing, true))
                    .ok_or_else(|| {
                        HostError::state(
                            "Existing PTY Worker is gone; refusing to create a replacement Shell",
                        )
                    });
                }
                if pty_worker::enabled() && !cfg!(test) {
                    if allow_reconnect {
                        if let Some(existing) = pty_worker::try_recover_worker(
                            &worker_runtime_dir,
                            &terminal_handle,
                            &worker_tab_id,
                            cols,
                            rows,
                            initial_output_stream_bytes,
                            &recent_history,
                        )? {
                            return Ok((existing, true));
                        }
                    }
                    pty_worker::spawn_worker_pty(
                        launch,
                        terminal_handle,
                        worker_workspace_id,
                        worker_tab_id,
                        &launch_working_directory,
                        &worker_runtime_dir,
                        cols,
                        rows,
                        initial_output_stream_bytes,
                        max_bytes,
                    )
                    .map(|spawned| (spawned, false))
                } else {
                    spawn_pty(
                        launch,
                        terminal_handle,
                        &launch_working_directory,
                        cols,
                        rows,
                    )
                    .map(|spawned| (spawned, false))
                }
            })
            .await
            .map_err(|error| HostError::state(format!("PTY setup worker failed: {error}")))??
        };
        let SpawnedPty {
            child,
            master,
            reader,
            writer,
            killer,
            #[cfg(windows)]
            process_job,
            #[cfg(windows)]
            worker_process,
            #[cfg(windows)]
            startup_query_settled,
            replay_start_cursor,
            recovered_working_directory,
            shell,
        } = spawned;
        // If the Host was gone longer than the worker's bounded output tail,
        // replay begins after the last durable checkpoint. Keep cursor offsets
        // truthful: old scrollback is not contiguous with recovered live output.
        let initial_scrollback =
            if replay_start_cursor.is_some_and(|start| start > initial_output_stream_bytes) {
                tracing::warn!(
                    session_id = %id,
                    checkpoint_cursor = initial_output_stream_bytes,
                    replay_start_cursor = replay_start_cursor.unwrap_or_default(),
                    "PTY output gap after Host crash; discarding noncontiguous cached scrollback"
                );
                &[][..]
            } else {
                initial_scrollback
            };
        let (input_tx, input_rx) = sync_channel(INPUT_QUEUE_CAPACITY);
        let instance_id = next_session_instance_id();
        let on_event: Arc<dyn Fn(PtyEvent) + Send + Sync> =
            Arc::new(move |event| on_event(instance_id, event));

        let mut title_tracker = TerminalTitleTracker::default();
        title_tracker.seed(initial_scrollback);
        let output_stream_bytes = resumed_output_stream_bytes(
            initial_output_stream_bytes.max(replay_start_cursor.unwrap_or(0)),
            initial_scrollback.len(),
        );
        let mut mode_tracker = TerminalModeTracker::default();
        let mode_seed_start = output_stream_bytes.saturating_sub(initial_scrollback.len() as u64);
        mode_tracker.feed(mode_seed_start, initial_scrollback);
        let mut session = Session {
            other_input: false,
            #[cfg(unix)]
            child_reaper: Arc::default(),
            instance_id,
            initial_agent_prompt_delivered: false,
            id,
            workspace_id,
            tab_id,
            verified_history_provider: None,
            recovered,
            agent_identity: Default::default(),
            shell_family: (!recovered)
                .then(|| shell_family::launch_shell_family(launch))
                .flatten(),
            working_directory: recovered_working_directory.unwrap_or(working_directory),
            clients: HashSet::new(),
            view_leases: HashMap::new(),
            unscoped_clients: HashSet::new(),
            moved_workspace_fence: HashSet::new(),
            driver: SessionDriver::Idle,
            desktop_dims: None,
            current_dims: (cols, rows),
            output_paused_clients: HashSet::new(),
            output_resync_pending_clients: HashSet::new(),
            delivered_output_cursors: HashMap::new(),
            output_age: Default::default(),
            stale_output_clients: HashSet::new(),
            buffer: ScrollbackBuffer::new(max_bytes, initial_scrollback),
            running: true,
            exit_code: None,
            ended_at: None,
            shell,
            master: Some(master),
            input_tx: Some(input_tx),
            killer: Some(killer),
            #[cfg(windows)]
            process_job,
            #[cfg(windows)]
            worker_process,
            #[cfg(windows)]
            conpty_startup_cursor_query: if startup_query_settled {
                StartupCursorQuery::answered()
            } else {
                StartupCursorQuery::default()
            },
            terminated: false,
            checkpoint_gen: 0,
            checkpoint_armed: false,
            last_queued_checkpoint: None,
            portable_history: None,
            portable_prepare: None,
            portable_geometry_revision: 0,
            output_batch: Vec::new(),
            output_batch_gen: 0,
            output_batch_armed: false,
            durable_output_batch: Vec::new(),
            durable_output_batch_gen: 0,
            durable_output_batch_armed: false,
            durable_output_batch_sequence,
            output_stream_bytes,
            title_tracker,
            mode_tracker,
        };
        history.queue_checkpoint(session.checkpoint(None), max_bytes);
        session.remember_queued_checkpoint(max_bytes);
        // A failure to allocate a PTY worker thread must fail just this
        // session, not panic the shared Host and disconnect every terminal.
        if let Err(error) = spawn_reader(
            reader,
            child,
            Arc::clone(&on_event),
            #[cfg(unix)]
            Arc::clone(&session.child_reaper),
        ) {
            session.terminate(true, history, max_bytes).await;
            return Err(HostError::state(format!(
                "failed to start PTY reader: {error}"
            )));
        }
        if let Err(error) = spawn_writer(writer, input_rx, on_event) {
            session.terminate(true, history, max_bytes).await;
            return Err(HostError::state(format!(
                "failed to start PTY writer: {error}"
            )));
        }
        Ok(session)
    }

    pub fn running(&self) -> bool {
        self.running
    }

    /// Only an exit event processed by this original Host actor records a
    /// code. A missing Session, restored checkpoint, or reminted PTY is not
    /// equivalent to observing its original shell exit.
    pub fn observed_exit_code(&self) -> Option<i32> {
        if self.running {
            None
        } else {
            self.exit_code
        }
    }

    pub fn workspace_id(&self) -> &str {
        &self.workspace_id
    }

    /// The live shell, or `None` once it has exited or was never spawned
    /// (restored checkpoints and test stubs have no process behind them).
    pub fn shell(&self) -> Option<ShellProcess> {
        self.shell
    }

    pub fn instance_id(&self) -> u64 {
        self.instance_id
    }

    pub fn set_max_bytes(&mut self, max_bytes: usize) {
        if max_bytes < self.buffer.len() {
            self.portable_history = None;
        }
        self.buffer.set_max_bytes(max_bytes);
        let (base_cursor, _) = self.output_stream_range();
        self.mode_tracker.prune_before(base_cursor);
    }

    pub fn attach(&mut self, client_id: u64) {
        self.cancel_portable_prepare(client_id);
        self.clients.insert(client_id);
        self.output_paused_clients.remove(&client_id);
        self.output_resync_pending_clients.remove(&client_id);
        self.stale_output_clients.remove(&client_id);
        // The attach reply carries the whole buffer, so the client starts
        // caught up with the stream as it stands right now.
        self.delivered_output_cursors
            .insert(client_id, self.output_stream_bytes);
    }

    /// One lease cannot silently move between Host connections. Reattaching
    /// the same view after transport recovery is idempotent for its client.
    pub fn can_register_view_lease(&self, client_id: u64, view_id: &str) -> bool {
        !view_id.trim().is_empty()
            && self
                .view_leases
                .iter()
                .all(|(owner, ids)| *owner == client_id || !ids.contains(view_id))
    }

    pub fn register_view_lease(&mut self, client_id: u64, view_id: &str) -> bool {
        if !self.can_register_view_lease(client_id, view_id) {
            return false;
        }
        self.view_leases
            .entry(client_id)
            .or_default()
            .insert(view_id.to_owned());
        true
    }

    pub fn mark_unscoped_attachment(&mut self, client_id: u64) {
        self.unscoped_clients.insert(client_id);
    }

    pub fn has_view_lease(&self, client_id: u64, view_id: &str) -> bool {
        self.clients.contains(&client_id)
            && self
                .view_leases
                .get(&client_id)
                .is_some_and(|views| views.contains(view_id))
    }

    pub fn every_attached_client_has_view_lease(&self) -> bool {
        self.unscoped_clients.is_empty()
            && self.clients.iter().all(|client_id| {
                self.view_leases
                    .get(client_id)
                    .is_some_and(|views| !views.is_empty())
            })
    }

    pub fn is_only_attached_view(&self, client_id: u64, view_id: &str) -> bool {
        self.unscoped_clients.is_empty()
            && self.clients.len() == 1
            && self.has_view_lease(client_id, view_id)
            && self
                .view_leases
                .get(&client_id)
                .is_some_and(|views| views.len() == 1)
    }

    /// Runtime-store mutations may use a different authenticated Host
    /// connection than terminal I/O. The unpredictable view lease is the
    /// capability proof, not the mutation socket's transient client_id.
    pub fn is_only_live_view_token(&self, view_id: &str) -> bool {
        self.every_attached_client_has_view_lease()
            && self
                .view_leases
                .values()
                .flat_map(|views| views.iter())
                .fold((0usize, false), |(count, found), id| {
                    (count + 1, found || id.as_str() == view_id)
                })
                == (1, true)
    }

    /// Detaching one window must not drop another window sharing the Host
    /// connection. Only the final view releases connection-level output.
    pub fn release_view_lease(&mut self, client_id: u64, view_id: &str) -> bool {
        self.cancel_portable_prepare(client_id);
        let Some(views) = self.view_leases.get_mut(&client_id) else {
            return false;
        };
        if !views.remove(view_id) {
            return false;
        }
        // Release access to the old immutable window, retaining only a
        // bounded local cache for an exact later reattach.
        if let Some(window) = &mut self.portable_history {
            window.release(client_id, Some(view_id), false);
        }
        if views.is_empty() && !self.unscoped_clients.contains(&client_id) {
            self.detach(client_id);
        }
        true
    }

    /// Reattaches a client at an absolute output cursor retained by the app.
    ///
    /// The cursor is accepted only while the entire gap is still present in
    /// the scrollback ring. A stale or future cursor must fall back to a full
    /// snapshot rather than splice unrelated bytes into retained emulator
    /// state.
    pub fn attach_at_output_cursor(&mut self, client_id: u64, cursor: u64) -> bool {
        self.cancel_portable_prepare(client_id);
        let (base_cursor, end_cursor) = self.output_stream_range();
        if !(base_cursor..=end_cursor).contains(&cursor) {
            return false;
        }
        self.clients.insert(client_id);
        self.output_paused_clients.remove(&client_id);
        self.output_resync_pending_clients.remove(&client_id);
        self.stale_output_clients.remove(&client_id);
        self.delivered_output_cursors.insert(client_id, cursor);
        true
    }

    pub fn attach_for_resync(&mut self, client_id: u64) {
        self.cancel_portable_prepare(client_id);
        self.clients.insert(client_id);
        self.unscoped_clients.insert(client_id);
        self.delivered_output_cursors.remove(&client_id);
        self.output_paused_clients.insert(client_id);
        self.output_resync_pending_clients.insert(client_id);
    }

    pub fn detach(&mut self, client_id: u64) {
        self.cancel_portable_prepare(client_id);
        self.release_portable_history(client_id, None, true);
        self.clients.remove(&client_id);
        self.view_leases.remove(&client_id);
        self.unscoped_clients.remove(&client_id);
        self.output_paused_clients.remove(&client_id);
        self.output_resync_pending_clients.remove(&client_id);
        self.stale_output_clients.remove(&client_id);
        self.delivered_output_cursors.remove(&client_id);
    }

    pub fn resize(&mut self, cols: u16, rows: u16) {
        if !self.running {
            return;
        }
        if self.current_dims != (cols, rows) {
            self.portable_geometry_revision = self.portable_geometry_revision.wrapping_add(1);
        }
        self.current_dims = (cols, rows);
        if let Some(master) = self.master.as_ref() {
            let _ = master.resize(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            });
        }
    }

    #[cfg(windows)]
    pub(super) fn filter_initial_conpty_cursor_query(
        &mut self,
        data: Vec<u8>,
    ) -> (Vec<u8>, Option<HostError>) {
        // The matcher and queue admission are synchronous. Keep the
        // settled state across both success and definitive rejection.
        let mut matcher = std::mem::take(&mut self.conpty_startup_cursor_query);
        let instance_id = self.instance_id();
        let result = matcher.filter(data, || {
            self.queue_write(
                PtyWriteCompletion::ConPtyStartupCursorResponse {
                    session_instance_id: instance_id,
                },
                b"\x1b[1;1R",
            )
        });
        self.conpty_startup_cursor_query = matcher;
        result
    }

    #[cfg(windows)]
    pub(super) fn finish_initial_conpty_cursor_query(&mut self) -> Vec<u8> {
        self.conpty_startup_cursor_query.finish()
    }

    #[cfg(test)]
    pub fn append_output(&mut self, data: &[u8]) -> (Option<u64>, Option<u64>, Option<String>) {
        self.append_owned_output(data.to_vec())
    }

    /// Append an owned PTY reader allocation to scrollback and durable output,
    /// plus a live delivery batch only when it has recipients. Return timer
    /// generations when nonempty batches need their flushes armed.
    pub(super) fn append_owned_output(
        &mut self,
        data: Vec<u8>,
    ) -> (Option<u64>, Option<u64>, Option<String>) {
        let start_offset = self.output_stream_bytes;
        self.output_age
            .record(std::time::Instant::now(), start_offset);
        self.output_stream_bytes = self.output_stream_bytes.saturating_add(data.len() as u64);
        self.buffer.append(&data);
        self.mode_tracker.feed(start_offset, &data);
        let (base_cursor, _) = self.output_stream_range();
        self.mode_tracker.prune_before(base_cursor);
        let title_change = self.title_tracker.feed(&data);
        self.append_output_batches(data);
        let output_generation = if self.output_batch.is_empty() || self.output_batch_armed {
            None
        } else {
            self.output_batch_armed = true;
            Some(self.output_batch_gen)
        };
        let durable_generation =
            if self.durable_output_batch.is_empty() || self.durable_output_batch_armed {
                None
            } else {
                self.durable_output_batch_armed = true;
                Some(self.durable_output_batch_gen)
            };
        (output_generation, durable_generation, title_change)
    }

    pub fn runtime_title(&self) -> Option<&str> {
        self.title_tracker.current_title()
    }

    /// Mark the session as exited. Returns the `exit` event payload to broadcast,
    /// or `None` if the session had already exited.
    pub fn handle_exit(&mut self, exit_code: i32) -> Option<Value> {
        if !self.running {
            return None;
        }
        self.running = false;
        self.exit_code = Some(exit_code);
        self.ended_at = Some(Utc::now());
        self.shell = None;
        #[cfg(windows)]
        {
            self.process_job = None;
            self.worker_process = None;
        }
        Some(json!({ "sessionId": self.id, "exitCode": exit_code }))
    }

    #[cfg(windows)]
    pub fn close_pty_after_child_exit(&mut self) {
        // Closing the job here catches descendants that outlived the shell;
        // waiting for the user to remove the exited tab would leak them.
        self.process_job = None;
        self.worker_process = None;
        self.input_tx = None;
        self.master = None;
        self.killer = None;
    }

    pub fn error_payload(&self, message: &str) -> Value {
        json!({ "sessionId": self.id, "error": message })
    }

    /// The sealed shell, to see afterwards that it is gone.
    pub(super) fn shell_process(&self) -> Option<ShellProcess> {
        self.shell
    }

    pub(super) fn exact_tail_bytes(&self, max_bytes: usize) -> Vec<u8> {
        self.buffer.exact_tail(max_bytes)
    }

    pub(super) fn snapshot_tail_segments(&self, restore_bytes: usize) -> (Vec<u8>, &[u8], &[u8]) {
        let (first, second) = self.buffer.tail_slices(restore_bytes);
        let tail_len = first.len() + second.len();
        let start_cursor = self.output_stream_bytes.saturating_sub(tail_len as u64);
        let prefix = self.mode_tracker.restore_prefix_at(start_cursor);
        (prefix, first, second)
    }

    fn encode_snapshot_tail(&self, restore_bytes: usize) -> String {
        let (prefix, first, second) = self.snapshot_tail_segments(restore_bytes);
        encode_three_byte_slices(&prefix, first, second)
    }

    pub fn attachment_payload(&self, created: bool, restore_bytes: usize) -> Value {
        let mut payload = self.attachment_metadata(created);
        payload["snapshotBase64"] = Value::String(self.encode_snapshot_tail(restore_bytes));
        payload
    }

    fn attachment_metadata(&self, created: bool) -> Value {
        let (cols, rows) = self.current_dims;
        json!({
            "sessionId": self.id,
            "created": created,
            "running": self.running,
            "exitCode": self.exit_code,
            "driver": self.driver.payload(),
            "delta": false,
            "outputCursor": self.output_stream_bytes,
            // The size the snapshot bytes were written at. A client whose own
            // viewport is narrower has to replay them here and then resize,
            // letting its emulator reflow wrapped lines, because re-parsing the
            // stream at another width lands every absolute cursor move and hard
            // wrap in the wrong column. Additive: a client that ignores these
            // behaves exactly as it does today.
            "snapshotCols": cols,
            "snapshotRows": rows,
        })
    }

    /// Mobile can retain an exact raw snapshot in a bounded, connection-local
    /// cache without retaining an emulator or subscribing hidden terminals.
    /// Compare against the *current restore tail*, not a delivery cursor:
    /// neither a ring trim nor a different snapshot size can splice history.
    pub fn attachment_payload_with_snapshot_prefix(
        &self,
        restore_bytes: usize,
        prefix: Option<&Value>,
    ) -> Value {
        use sha2::{Digest, Sha256};
        const MAX_PREFIX_BYTES: usize = 4 * 1024 * 1024;
        const MAX_LARGE_PREFIX_BYTES: usize = 10 * 1024 * 1024;
        let (mode_prefix, first, second) = self.snapshot_tail_segments(restore_bytes);
        let total = mode_prefix.len() + first.len() + second.len();
        let reused = prefix.and_then(|proof| {
            let count = usize::try_from(proof.get("bytes")?.as_u64()?).ok()?;
            let digest = proof.get("sha256")?.as_str()?;
            let limit = match proof.get("largeSnapshotV1") {
                None | Some(Value::Bool(false)) => MAX_PREFIX_BYTES,
                Some(Value::Bool(true)) => MAX_LARGE_PREFIX_BYTES,
                _ => return None,
            };
            let (cols, rows) = self.current_dims;
            if count == 0
                || count > total
                || total > limit
                || digest.len() != 64
                || proof.get("sessionId")?.as_str()? != self.id
                || proof.get("cols")?.as_u64()? != u64::from(cols)
                || proof.get("rows")?.as_u64()? != u64::from(rows)
            {
                return None;
            }
            let mut hash = Sha256::new();
            let mut remaining = count;
            for slice in [mode_prefix.as_slice(), first, second] {
                let take = remaining.min(slice.len());
                if take > 0 {
                    hash.update(&slice[..take]);
                    remaining -= take;
                }
            }
            (hex::encode(hash.finalize()) == digest).then_some(count)
        });
        let Some(count) = reused else {
            return self.attachment_payload(false, restore_bytes);
        };
        let (cols, rows) = self.current_dims;
        let mut skip = count;
        let mut suffix = [&[][..]; 3];
        for (slot, slice) in suffix
            .iter_mut()
            .zip([mode_prefix.as_slice(), first, second])
        {
            if skip >= slice.len() {
                skip -= slice.len();
            } else {
                *slot = &slice[skip..];
                skip = 0;
            }
        }
        json!({
            "sessionId": self.id,
            "created": false,
            "running": self.running,
            "exitCode": self.exit_code,
            "driver": self.driver.payload(),
            "delta": false,
            "outputCursor": self.output_stream_bytes,
            "snapshotCols": cols,
            "snapshotRows": rows,
            "snapshotReusedBytes": count,
            "snapshotBase64": encode_three_byte_slices(suffix[0], suffix[1], suffix[2]),
        })
    }

    /// Attachment reply for a client whose retained emulator state is still
    /// inside the host output ring. The actual gap is sent on the terminal lane
    /// before this control reply so normal stream ordering is preserved.
    pub fn delta_attachment_payload(&self, resumed: bool) -> Value {
        let (cols, rows) = self.current_dims;
        json!({
            "sessionId": self.id,
            "created": false,
            "running": self.running,
            "exitCode": self.exit_code,
            "driver": self.driver.payload(),
            "delta": true,
            "resumed": resumed,
            "outputCursor": self.output_stream_bytes,
            "snapshotCols": cols,
            "snapshotRows": rows,
        })
    }

    /// What a client that lost its place should replay, capped so a resync does
    /// not hand it more history than its emulator will keep.
    pub fn restore_payload(&self, restore_bytes: usize) -> Value {
        let (cols, rows) = self.current_dims;
        let mut payload = json!({
            "sessionId": self.id,
            "resetInteractionModes": true,
            "snapshotCols": cols,
            "snapshotRows": rows,
        });
        payload["snapshotBase64"] = Value::String(self.encode_snapshot_tail(restore_bytes));
        payload
    }

    /// Arm a debounced checkpoint timer if one is not already pending. Returns
    /// the generation to fire the timer with, or `None` if already armed.
    pub fn arm_checkpoint(&mut self) -> Option<u64> {
        if self.checkpoint_armed {
            return None;
        }
        self.checkpoint_armed = true;
        Some(self.checkpoint_gen)
    }

    /// Whether a fired debounce timer is still current (not superseded by an
    /// immediate checkpoint). Consumes the armed state when true.
    pub fn checkpoint_due(&mut self, generation: u64) -> bool {
        if self.checkpoint_armed && self.checkpoint_gen == generation {
            self.checkpoint_armed = false;
            true
        } else {
            false
        }
    }

    /// Invalidate any pending debounce timer (used before an immediate write).
    pub fn invalidate_checkpoint(&mut self) {
        self.checkpoint_gen = self.checkpoint_gen.wrapping_add(1);
        self.checkpoint_armed = false;
    }

    /// Capture the current session state without touching SQLite. Used for
    /// new or finalized sessions, when an exact full snapshot must reseed
    /// the repository regardless of any previous stream identity.
    pub fn checkpoint(
        &mut self,
        ended_at_override: Option<DateTime<Utc>>,
    ) -> TerminalHostCheckpoint {
        let mut checkpoint = self.checkpoint_metadata(ended_at_override);
        checkpoint.buffer = self.buffer.to_bytes();
        checkpoint
    }

    /// Called by the actor only after flushing the durable output batch.
    /// The repository can reuse its contiguous verified tail, or lazily
    /// capture this exact buffer when the cache is absent or incomplete.
    pub(super) fn queue_live_checkpoint(
        &mut self,
        history: &TerminalHostHistoryRepository,
        max_bytes: usize,
    ) {
        if self
            .last_queued_checkpoint
            .as_ref()
            .is_some_and(|stamp| stamp.matches(self, max_bytes))
        {
            return;
        }
        let checkpoint = self.checkpoint_metadata(None);
        history.queue_checkpoint_from_live(checkpoint, self.buffer.len(), max_bytes, || {
            self.buffer.to_bytes()
        });
        self.remember_queued_checkpoint(max_bytes);
    }

    fn remember_queued_checkpoint(&mut self, max_bytes: usize) {
        let stamp = self
            .last_queued_checkpoint
            .get_or_insert_with(Default::default);
        stamp.session_id.clone_from(&self.id);
        stamp.workspace_id.clone_from(&self.workspace_id);
        stamp.tab_id.clone_from(&self.tab_id);
        stamp.working_directory.clone_from(&self.working_directory);
        stamp.running = self.running;
        stamp.exit_code = self.exit_code;
        stamp.ended_at = self.ended_at;
        stamp.cursor = self.output_stream_bytes;
        stamp.tail_len = self.buffer.len();
        stamp.max_bytes = max_bytes;
    }

    fn checkpoint_metadata(
        &mut self,
        ended_at_override: Option<DateTime<Utc>>,
    ) -> TerminalHostCheckpoint {
        if let Some(ended_at) = ended_at_override {
            self.ended_at = Some(ended_at);
        }
        TerminalHostCheckpoint {
            session_id: self.id.clone(),
            workspace_id: self.workspace_id.clone(),
            tab_id: self.tab_id.clone(),
            working_directory: self.working_directory.clone(),
            running: self.running,
            exit_code: self.exit_code,
            ended_at: self.ended_at,
            output_stream_bytes: self.output_stream_bytes,
            updated_at: Utc::now(),
            buffer: Vec::new(),
        }
    }
}
