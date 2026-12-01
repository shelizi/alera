//! Detached Host supervisor: captures failures even before the Host's main
//! function or tracing subscriber runs. No raw output files and no Tokio
//! runtime are needed in this process. It outlives the initiating desktop/CLI.
use std::ffi::OsStr;
use std::io::{self, Read};
use std::path::Path;
use std::process::{Command, ExitStatus, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use alera_core::child_process::windowless_command;

use crate::cli::TerminalHostArgs;
use crate::terminal_host::diagnostics::{redaction, startup_event};

pub(crate) const LAUNCH_COMMAND: &str = "runtime-host-launch";
pub(crate) const SUPERVISE_COMMAND: &str = "runtime-host-supervise";
const STREAM_LIMIT: usize = 64 * 1024;
const LINE_LIMIT: usize = 8 * 1024;
const RECORD_LIMIT: usize = 64;

// Keep the supervisor independent of its caller. The actual Host inherits
// this detached session; its stdout and stderr belong only to our pipes.
fn detached_command(program: impl AsRef<OsStr>) -> Command {
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut command = windowless_command(program);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        unsafe {
            command.pre_exec(|| {
                if libc::setsid() == -1 {
                    Err(io::Error::last_os_error())
                } else {
                    Ok(())
                }
            });
        }
    }
    command
}

fn valid_args(args: &TerminalHostArgs) -> bool {
    !args.runtime_dir.trim().is_empty()
        && !args.control_file.trim().is_empty()
        && !args.token.trim().is_empty()
}

// Preserve every supported Host argument, including restart handoff and
// future flags. These are the already parsed argv of our internal command;
// never format or log them (the control token is an argument).
fn forward_host_args(command: &mut Command, subcommand: &str) {
    command.arg(subcommand).args(std::env::args_os().skip(2));
}

pub(crate) fn launch(args: &TerminalHostArgs) -> i32 {
    if !valid_args(args) {
        eprintln!("Runtime Host launcher requires runtime directory, control file and token.");
        return 64;
    }
    redaction::register_secret(&args.token);
    let runtime_dir = Path::new(args.runtime_dir.trim());
    let result = (|| -> io::Result<u32> {
        let mut command = detached_command(std::env::current_exe()?);
        forward_host_args(&mut command, SUPERVISE_COMMAND);
        let child = command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        Ok(child.id())
    })();
    match result {
        Ok(pid) => {
            startup_event(
                runtime_dir,
                "INFO",
                "supervisor-spawned",
                &format!("supervisor pid={pid}"),
            );
            0
        }
        Err(error) => {
            startup_event(
                runtime_dir,
                "ERROR",
                "supervisor-spawn-failed",
                &error.to_string(),
            );
            eprintln!(
                "Runtime Host supervisor could not be started: {}",
                redaction::redact(&error.to_string())
            );
            1
        }
    }
}

pub(crate) fn supervise(args: &TerminalHostArgs) -> i32 {
    if !valid_args(args) {
        return 64;
    }
    redaction::register_secret(&args.token);
    let runtime_dir = Path::new(args.runtime_dir.trim());
    let result = (|| -> io::Result<i32> {
        let mut command = windowless_command(std::env::current_exe()?);
        forward_host_args(&mut command, "runtime-host");
        supervise_child(command, runtime_dir)
    })();
    match result {
        Ok(code) => code,
        Err(error) => {
            startup_event(
                runtime_dir,
                "ERROR",
                "supervisor-failed",
                &error.to_string(),
            );
            1
        }
    }
}

fn supervise_child(mut command: Command, runtime_dir: &Path) -> io::Result<i32> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let pid = child.id();
    startup_event(
        runtime_dir,
        "INFO",
        "host-child-spawned",
        &format!("host pid={pid}"),
    );

    let (done, finished) = mpsc::channel();
    let stdout = child.stdout.take().expect("piped stdout");
    let stderr = child.stderr.take().expect("piped stderr");
    let reader = |stream: &'static str, input: Box<dyn Read + Send>| {
        let path = runtime_dir.to_owned();
        let done = done.clone();
        std::thread::spawn(move || {
            let result = capture_stream(input, |line| {
                startup_event(&path, "INFO", stream, &format!("host pid={pid}: {line}"));
            });
            if let Err(error) = result {
                startup_event(
                    &path,
                    "WARN",
                    "host-output-read-failed",
                    &format!("host pid={pid}, {stream}: {error}"),
                );
            }
            let _ = done.send(());
        });
    };
    reader("host-stdout", Box::new(stdout));
    reader("host-stderr", Box::new(stderr));
    drop(done);
    let status = child.wait()?;
    // A descendant may accidentally retain a pipe. Never wait indefinitely
    // for EOF after the actual Host has exited.
    let deadline = Instant::now() + Duration::from_millis(750);
    for _ in 0..2 {
        if finished
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .is_err()
        {
            startup_event(
                runtime_dir,
                "WARN",
                "host-output-drain-timeout",
                &format!("host pid={pid}: output drain did not finish"),
            );
            break;
        }
    }
    startup_event(
        runtime_dir,
        if status.success() { "INFO" } else { "ERROR" },
        "host-child-exit",
        &format!("host pid={pid}: {}", describe_exit(status)),
    );
    Ok(status.code().unwrap_or(1))
}

fn describe_exit(status: ExitStatus) -> String {
    match status.code() {
        Some(code) => format!("exit code {code} (0x{:08X})", code as u32),
        None => status.to_string(),
    }
}

// Preserve complete lines so redaction cannot be defeated by read chunk
// boundaries. Oversize or budget-crossing lines are dropped entirely.
// Continue draining after the budget is exhausted so Host writes never block.
fn capture_stream(mut input: impl Read, mut record: impl FnMut(&str)) -> io::Result<()> {
    let mut buffer = [0u8; 4096];
    let mut line = Vec::with_capacity(256);
    let mut total = 0usize;
    let mut oversize = false;
    let mut suppressed = false;
    let mut records = 0usize;
    let mut emit = |line: &str| {
        if records < RECORD_LIMIT {
            record(line);
        } else if records == RECORD_LIMIT {
            record("[output record limit reached; remaining lines omitted]");
        }
        records = records.saturating_add(1);
    };
    loop {
        let count = match input.read(&mut buffer) {
            Ok(count) => count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        if count == 0 {
            break;
        }
        for &byte in &buffer[..count] {
            total = total.saturating_add(1);
            if total > STREAM_LIMIT {
                line.clear();
                if !suppressed {
                    emit("[output limit reached; remaining output drained without logging]");
                    suppressed = true;
                }
                continue;
            }
            if byte == b'\n' {
                if oversize {
                    emit("[oversize output line omitted]");
                } else if !line.is_empty() {
                    let text = String::from_utf8_lossy(&line);
                    emit(&redaction::redact(text.trim_end_matches('\r')));
                }
                line.clear();
                oversize = false;
            } else if !oversize {
                if line.len() == LINE_LIMIT {
                    line.clear();
                    oversize = true;
                } else {
                    line.push(byte);
                }
            }
        }
    }
    if !suppressed {
        if oversize {
            emit("[oversize output line omitted]");
        } else if !line.is_empty() {
            emit(&redaction::redact(&String::from_utf8_lossy(&line)));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_capture_redacts_and_keeps_complete_lines() {
        redaction::register_secret("supervisor-test-control-token");
        let mut input = vec![b'x'; 4090];
        input.extend_from_slice(b" supervisor-test-control-token\r\nlast line");
        let mut records = Vec::new();
        capture_stream(input.as_slice(), |line| records.push(line.to_owned())).unwrap();
        assert_eq!(records.len(), 2);
        assert!(!records[0].contains("supervisor-test-control-token"));
        assert!(records[0].contains("[redacted]"));
        assert_eq!(records[1], "last line");
    }

    #[test]
    fn output_capture_discards_oversize_lines_and_bounds_total_bytes() {
        let mut input = vec![b'a'; LINE_LIMIT + 1];
        input.extend_from_slice(b"\nsmall\n");
        input.extend(std::iter::repeat_n(b'b', STREAM_LIMIT * 2));
        let mut records = Vec::new();
        capture_stream(input.as_slice(), |line| records.push(line.to_owned())).unwrap();
        assert_eq!(records.len(), 3);
        assert_eq!(records[0], "[oversize output line omitted]");
        assert_eq!(records[1], "small");
        assert!(records[2].contains("output limit reached"));
    }

    #[test]
    fn output_capture_bounds_record_count() {
        let input = b"x\n".repeat(RECORD_LIMIT * 4);
        let mut records = Vec::new();
        capture_stream(input.as_slice(), |line| records.push(line.to_owned())).unwrap();
        assert_eq!(records.len(), RECORD_LIMIT + 1);
        assert!(records.last().unwrap().contains("record limit reached"));
    }

    #[test]
    fn supervisor_records_real_child_output_and_exit() {
        let dir = tempfile::tempdir().unwrap();
        redaction::register_secret("fixture-control-token");
        #[cfg(windows)]
        let mut command = {
            let mut cmd = windowless_command("cmd.exe");
            cmd.args([
                "/d",
                "/c",
                "echo fixture-stdout & echo fixture-control-token 1>&2 & exit /b 7",
            ]);
            cmd
        };
        #[cfg(not(windows))]
        let mut command = {
            let mut cmd = windowless_command("/bin/sh");
            cmd.args([
                "-c",
                "echo fixture-stdout; echo fixture-control-token >&2; exit 7",
            ]);
            cmd
        };
        command.env_remove("ALERA_TERMINAL_HOST");
        assert_eq!(supervise_child(command, dir.path()).unwrap(), 7);
        let log = std::fs::read_to_string(dir.path().join("logs/startup.log")).unwrap();
        assert!(log.contains("host-stdout"));
        assert!(log.contains("fixture-stdout"));
        assert!(log.contains("host-stderr"));
        assert!(log.contains("[redacted]"));
        assert!(!log.contains("fixture-control-token"));
        assert!(log.contains("host-child-exit"));
        assert!(log.contains("exit code 7 (0x00000007)"));
    }

    #[cfg(windows)]
    #[test]
    fn windows_exit_code_keeps_ntstatus_hex() {
        use std::os::windows::process::ExitStatusExt;
        let status = ExitStatus::from_raw(0xc0000135);
        assert!(describe_exit(status).contains("0xC0000135"));
    }
}
