#[cfg(not(windows))]
use portable_pty::CommandBuilder;
use portable_pty::{native_pty_system, Child, ChildKiller, MasterPty, PtySize};

use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::protocol::TerminalHostLaunch;
use crate::terminal_host::resources::{seal_shell_process, ShellProcess};

#[cfg(windows)]
use super::windows_process_job::WindowsProcessJob;
#[cfg(windows)]
use std::os::windows::io::OwnedHandle;
#[cfg(windows)]
use std::sync::Arc;

pub(super) struct SpawnedPty {
    pub(super) child: Box<dyn Child + Send + Sync>,
    pub(super) master: Box<dyn MasterPty + Send>,
    pub(super) reader: Box<dyn std::io::Read + Send>,
    pub(super) writer: Box<dyn std::io::Write + Send>,
    pub(super) killer: Box<dyn ChildKiller + Send + Sync>,
    pub(super) shell: Option<ShellProcess>,
    #[cfg(windows)]
    pub(super) process_job: Option<WindowsProcessJob>,
    #[cfg(windows)]
    pub(super) worker_process: Option<Arc<OwnedHandle>>,
    /// ConPTY's startup cursor query was answered elsewhere or long ago.
    #[cfg(windows)]
    pub(super) startup_query_settled: bool,
    pub(super) replay_start_cursor: Option<u64>,
    pub(super) recovered_working_directory: Option<String>,
}

pub(super) fn spawn_pty(
    launch: TerminalHostLaunch,
    terminal_handle: String,
    working_directory: &str,
    cols: u16,
    rows: u16,
) -> HostResult<SpawnedPty> {
    #[cfg(windows)]
    let process_job = WindowsProcessJob::create()?;
    let pty_system = native_pty_system();
    let pair = pty_system
        .openpty(PtySize {
            rows,
            cols,
            pixel_width: 0,
            pixel_height: 0,
        })
        .map_err(|error| HostError::state(format!("PTY openpty failed: {error}")))?;
    #[cfg(windows)]
    let mut command = process_job.bootstrap_command(
        &launch.shell,
        &launch.arguments,
        working_directory,
        &launch.environment,
    )?;
    #[cfg(not(windows))]
    let mut command = {
        let mut command = CommandBuilder::new(&launch.shell);
        command.args(&launch.arguments);
        // The Unix PTY shell must start in the owning workspace, including
        // after its Worker is reattached by a replacement Host.
        command.cwd(working_directory);
        command
    };
    // Session launch environments are explicit so terminals do not inherit
    // stale variables from the long-running host process.
    #[cfg(not(windows))]
    command.env_clear();
    #[cfg(not(windows))]
    for (key, value) in &launch.environment {
        command.env(key, value);
    }
    // Agents inside this PTY use the session id as their orchestration identity.
    command.env("ALERA_TERMINAL_HANDLE", terminal_handle);
    let child = pair
        .slave
        .spawn_command(command)
        .map_err(|error| HostError::state(format!("PTY bootstrap spawn failed: {error}")))?;
    // The master must be the only remaining PTY endpoint owned by the host.
    drop(pair.slave);
    let killer = child.clone_killer();
    // The Windows bootstrap is still waiting on its Job release gate.
    // Read the original owned handle rather than re-opening a numeric PID.
    #[cfg(windows)]
    let shell = child.process_id().and_then(|pid| {
        child
            .as_raw_handle()
            .and_then(|handle| crate::terminal_host::resources::seal_shell_from_handle(pid, handle))
            .or_else(|| seal_shell_process(pid))
    });
    #[cfg(windows)]
    process_job.assign_and_release(child.as_ref())?;
    // On Unix retain the existing process-table seal.
    #[cfg(not(windows))]
    let shell = child.process_id().and_then(seal_shell_process);
    let reader = pair
        .master
        .try_clone_reader()
        .map_err(|error| HostError::state(error.to_string()))?;
    let writer = pair
        .master
        .take_writer()
        .map_err(|error| HostError::state(error.to_string()))?;
    Ok(SpawnedPty {
        child,
        master: pair.master,
        reader,
        writer,
        killer,
        shell,
        #[cfg(windows)]
        process_job: Some(process_job),
        #[cfg(windows)]
        worker_process: None,
        #[cfg(windows)]
        startup_query_settled: false,
        replay_start_cursor: None,
        recovered_working_directory: None,
    })
}
