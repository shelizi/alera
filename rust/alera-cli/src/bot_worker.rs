//! Keeps the program of a Bot conversation running while the Host is replaced.
//!
//! The program is a child of a small process of its own, the Worker, which
//! owns its pipes. The Worker does not understand what it carries: it holds the
//! lines the Host has not finished with, and a snapshot only the Host can read.
//! Both change together (`Commit`), so a Host that ends at any moment leaves a
//! state from which the next one goes on without losing or repeating anything.
//!
//! The snapshot can hold the capability of the management MCP. It stays in the
//! memory of the Worker and is never written to disk.
use serde::{Deserialize, Serialize};
use std::{
    io::{self, Write},
    path::{Path, PathBuf},
    process::Stdio,
    time::{Duration, Instant},
};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

mod link;
mod process;
#[cfg(test)]
pub(crate) mod tests;

pub(crate) use link::{attach, close, launch, Attached, FromProgram, WorkerLink, WorkerSender};

pub(crate) const WORKER_ARGUMENT: &str = "__alera-bot-worker";
pub(crate) const STOP_ARGUMENT: &str = "__alera-stop-bot-workers";
const FOLDER: &str = "bot-workers";
const SCHEMA: u32 = 1;
const MAX_AUTH: usize = 4096;
/// One line of a program can be 64 MiB, and a snapshot holds lines too.
const MAX_FRAME: usize = 256 * 1024 * 1024;
const MAX_LINE: usize = 64 * 1024 * 1024;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
const START_TIMEOUT: Duration = Duration::from_secs(15);

/// From the Host.
const AUTHENTICATE: u8 = b'A';
const COMMIT: u8 = b'C';
const WRITE: u8 = b'W';
const CLOSE_INPUT: u8 = b'E';
const KILL: u8 = b'K';
const DONE: u8 = b'D';
/// From the Worker.
const SNAPSHOT: u8 = b'S';
const LINE: u8 = b'L';
const EXITED: u8 = b'X';

/// How a program is started, without anything that belongs to its messages.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ProgramLaunch {
    pub(crate) executable: PathBuf,
    pub(crate) arguments: Vec<String>,
    pub(crate) cwd: PathBuf,
    /// The program of the vendor itself, with what identifies Alera to it.
    pub(crate) app: Option<String>,
}

impl ProgramLaunch {
    pub(crate) async fn command(&self) -> tokio::process::Command {
        let mut command =
            alera_core::child_process::windowless_async_command(&self.executable);
        // An Agent runs the builds of the project, as in a terminal.
        alera_core::executable_search::for_user_command(command.as_std_mut());
        command
            .args(&self.arguments)
            .current_dir(&self.cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        if let Some(app) = &self.app {
            command.env("CLAUDE_AGENT_SDK_CLIENT_APP", app);
            crate::login_shell_environment::apply_login_shell_environment(
                &mut command,
                &Default::default(),
            )
            .await;
            // A Host started from inside Claude Code is not part of that chat.
            for key in [
                "CLAUDECODE",
                "CLAUDE_PID",
                "CLAUDE_CODE_ENTRYPOINT",
                "CLAUDE_CODE_SESSION_ID",
                "CLAUDE_CODE_CHILD_SESSION",
                "CLAUDE_CODE_CHILD_NOTES_DIR",
                "CLAUDE_CODE_SESSION_ATTENDED",
                "CLAUDE_CODE_MESSAGING_SOCKET",
                "CLAUDE_CODE_MESSAGING_TOKEN",
            ] {
                command.env_remove(key);
            }
        }
        crate::login_shell_environment::apply_program_path(&mut command, &self.executable).await;
        crate::management_acp_transport::forget_terminal(&mut command);
        command
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Start {
    runtime_dir: PathBuf,
    session_id: String,
    program: ProgramLaunch,
}

/// Lets the next Host find a Worker. The token only admits to a loopback port.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct WorkerRecord {
    schema: u32,
    pub(crate) session_id: String,
    pub(crate) worker_pid: u32,
    worker_start_time: u64,
    pub(crate) program_pid: u32,
    port: u16,
    token: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Authentication {
    session_id: String,
    token: String,
}

fn record_path(runtime: &Path, session: &str) -> PathBuf {
    runtime.join(FOLDER).join(format!("{session}.json"))
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

impl WorkerRecord {
    fn read(path: &Path) -> io::Result<Option<Self>> {
        if !path.exists() {
            return Ok(None);
        }
        let protect = crate::terminal_host::session::pty_worker::protect_worker_registry;
        if let Some(folder) = path.parent() {
            protect(folder, true)?;
        }
        protect(path, false)?;
        let raw = match std::fs::read(path) {
            Ok(raw) => raw,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        if raw.len() > 8192 {
            return Err(invalid("the record of a Bot worker is too large"));
        }
        let record: Self = serde_json::from_slice(&raw)?;
        let named = path.file_stem().and_then(|name| name.to_str());
        if record.schema != SCHEMA || named != Some(&record.session_id) || record.port == 0 {
            return Err(invalid("the record of a Bot worker is not usable"));
        }
        Ok(Some(record))
    }

    fn publish(&self, runtime: &Path) -> io::Result<PathBuf> {
        let path = record_path(runtime, &self.session_id);
        let folder = runtime.join(FOLDER);
        alera_core::runtime::prepare_private_runtime_directory(&folder)?;
        let protect = crate::terminal_host::session::pty_worker::protect_worker_registry;
        protect(&folder, true)?;
        let draft = folder.join(format!(".{}.tmp", uuid::Uuid::new_v4().simple()));
        let written = (|| {
            let mut file = alera_core::runtime::create_private_runtime_file(&draft)?;
            file.write_all(&serde_json::to_vec(self)?)?;
            file.sync_all()?;
            drop(file);
            protect(&draft, false)?;
            std::fs::rename(&draft, &path)
        })();
        if written.is_err() {
            let _ = std::fs::remove_file(&draft);
        }
        written.map(|()| path)
    }

    /// The start time tells a Worker from a stranger that got its old id.
    pub(crate) fn is_alive(&self) -> bool {
        crate::terminal_host::resources::seal_shell_process(self.worker_pid)
            .is_some_and(|process| process.start_time == self.worker_start_time)
    }

    fn ended_within(&self, wait: Duration) -> bool {
        let deadline = Instant::now() + wait;
        while self.is_alive() {
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        true
    }

    /// Two programs must never write one conversation, so a Worker that cannot
    /// be used is ended. Its program then sees the end of its input.
    fn end(&self) -> bool {
        use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};
        // A Worker of a test runs inside the test itself.
        if self.worker_pid == std::process::id() {
            return false;
        }
        let pid = Pid::from_u32(self.worker_pid);
        let mut system = System::new();
        let kind = ProcessRefreshKind::nothing().without_tasks();
        system.refresh_processes_specifics(ProcessesToUpdate::Some(&[pid]), true, kind);
        if let Some(process) = system.process(pid) {
            if process.start_time() == self.worker_start_time {
                process.kill();
            }
        }
        self.ended_within(Duration::from_secs(3))
    }
}

/// Every Worker a Host may take over. Records of ended ones are removed.
pub(crate) fn surviving(runtime: &Path) -> Vec<WorkerRecord> {
    let Ok(files) = std::fs::read_dir(runtime.join(FOLDER)) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for path in files.flatten().map(|file| file.path()) {
        if path.extension().is_none_or(|kind| kind != "json") {
            continue;
        }
        match WorkerRecord::read(&path) {
            Ok(Some(record)) if record.is_alive() => found.push(record),
            Ok(Some(_)) => {
                let _ = std::fs::remove_file(&path);
            }
            Ok(None) => {}
            Err(error) => tracing::warn!("a Bot worker could not be looked at: {error}"),
        }
    }
    found
}

/// False when a Worker still runs. Blocks for a few seconds at most.
pub(crate) fn end_worker(runtime: &Path, session: &str) -> bool {
    let path = record_path(runtime, session);
    // One that was just told to end first ends its program, then its record.
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline
        && matches!(WorkerRecord::read(&path), Ok(Some(record)) if record.is_alive())
    {
        std::thread::sleep(Duration::from_millis(50));
    }
    match WorkerRecord::read(&path) {
        Ok(Some(record)) if record.is_alive() && !record.end() => return false,
        Ok(None) => return true,
        Err(error) => {
            tracing::warn!("a Bot worker could not be ended: {error}");
            return false;
        }
        Ok(Some(_)) => {}
    }
    let _ = std::fs::remove_file(path);
    true
}

pub(crate) fn is_invocation() -> bool {
    std::env::args_os()
        .nth(1)
        .is_some_and(|first| first == WORKER_ARGUMENT || first == STOP_ARGUMENT)
}

pub(crate) fn run() -> i32 {
    let mut arguments = std::env::args_os().skip(1);
    if arguments.next().is_some_and(|first| first == STOP_ARGUMENT) {
        let Some(runtime) = arguments.next().map(PathBuf::from) else {
            return 64;
        };
        return link::stop_all(&runtime);
    }
    #[cfg(windows)]
    crate::terminal_host::process_group::join_own();
    process::run()
}

async fn read_frame<R: AsyncRead + Unpin>(
    reader: &mut R,
    limit: usize,
) -> io::Result<(u8, Vec<u8>)> {
    let kind = reader.read_u8().await?;
    let length = reader.read_u32_le().await? as usize;
    if length > limit {
        return Err(invalid("a frame of a Bot worker is too large"));
    }
    let mut payload = vec![0; length];
    reader.read_exact(&mut payload).await?;
    Ok((kind, payload))
}

async fn write_frame<W: AsyncWrite + Unpin>(
    writer: &mut W,
    kind: u8,
    parts: &[&[u8]],
) -> io::Result<()> {
    let length: usize = parts.iter().map(|part| part.len()).sum();
    if length > MAX_FRAME {
        return Err(invalid("a frame of a Bot worker is too large"));
    }
    let mut head = [0; 5];
    head[0] = kind;
    head[1..].copy_from_slice(&(length as u32).to_le_bytes());
    writer.write_all(&head).await?;
    for part in parts {
        writer.write_all(part).await?;
    }
    writer.flush().await
}

/// What one step of the Host changes, all at once.
#[derive(Default)]
pub(crate) struct Commit {
    /// The last line of the program that is part of the snapshot.
    pub(crate) through: u64,
    /// Whether the Agent works on something, so it gets longer without a Host.
    pub(crate) busy: bool,
    pub(crate) snapshot: Vec<u8>,
    /// Whole lines for the input of the program.
    pub(crate) input: Vec<u8>,
}

impl Commit {
    const HEAD: usize = 8 + 1 + 4;

    fn head(&self) -> [u8; Self::HEAD] {
        let mut head = [0; Self::HEAD];
        head[..8].copy_from_slice(&self.through.to_le_bytes());
        head[8] = u8::from(self.busy);
        head[9..].copy_from_slice(&(self.snapshot.len() as u32).to_le_bytes());
        head
    }

    fn parse(mut raw: Vec<u8>) -> Option<Self> {
        let through = u64::from_le_bytes(raw.get(..8)?.try_into().ok()?);
        let busy = *raw.get(8)? != 0;
        let length = u32::from_le_bytes(raw.get(9..Self::HEAD)?.try_into().ok()?) as usize;
        let split = Self::HEAD.checked_add(length)?;
        if raw.len() < split {
            return None;
        }
        let input = raw.split_off(split);
        let snapshot = raw.split_off(Self::HEAD);
        Some(Self {
            through,
            busy,
            snapshot,
            input,
        })
    }
}
