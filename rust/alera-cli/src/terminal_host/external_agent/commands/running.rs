//! The commands that run now and what they printed. All of it lives with the
//! Host: the record of a command stays, its output does not.

use std::path::PathBuf;
use std::process::Stdio;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use alera_core::runtime::{ExternalCommandRecord, RuntimeStore};
use chrono::Utc;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::sync::watch;

use super::super::{ErrorCode, ExternalError};
use super::containment::{self, Contained};
use super::environment;
use super::masking::Masker;

const PER_AGENT: usize = 2;
const IN_ALL: usize = 4;
/// Finished commands whose output can still be read.
const KEPT_FINISHED: usize = 20;
/// The newest output of one command that is kept.
const MAX_KEPT: usize = 1024 * 1024;
const MAX_PIECE: usize = 48 * 1024;
/// A line without an end is shown in parts of this size.
const MAX_LINE: usize = 16 * 1024;
const LOOK_EVERY: Duration = Duration::from_secs(1);
/// A busy database is not a lost permission, a lasting failure is.
const MAX_FAILED_LOOKS: u32 = 5;
const ENDING: Duration = Duration::from_secs(5);

pub(super) struct Launch {
    pub(super) store: RuntimeStore,
    pub(super) grant_id: String,
    pub(super) command: String,
    pub(super) folder: PathBuf,
    pub(super) timeout: Duration,
    pub(super) cargo: bool,
    pub(super) entry: ExternalCommandRecord,
}

#[derive(Default)]
struct Output {
    text: String,
    /// Bytes that were dropped from the start.
    dropped: u64,
}

impl Output {
    fn push(&mut self, line: &str) {
        self.text.push_str(line);
        self.text.push('\n');
        if self.text.len() > MAX_KEPT {
            let mut cut = self.text.len() - MAX_KEPT / 2;
            while !self.text.is_char_boundary(cut) {
                cut += 1;
            }
            self.text.drain(..cut);
            self.dropped += cut as u64;
        }
    }

    fn piece(&self, offset: u64) -> Piece {
        let end = self.dropped + self.text.len() as u64;
        let from = offset.clamp(self.dropped, end);
        let mut start = (from - self.dropped) as usize;
        while !self.text.is_char_boundary(start) {
            start -= 1;
        }
        let mut stop = (start + MAX_PIECE).min(self.text.len());
        while !self.text.is_char_boundary(stop) {
            stop -= 1;
        }
        Piece {
            text: self.text[start..stop].to_owned(),
            next: self.dropped + stop as u64,
            more: stop < self.text.len(),
            skipped: offset < self.dropped,
        }
    }
}

pub(super) struct Piece {
    pub(super) text: String,
    pub(super) next: u64,
    pub(super) more: bool,
    pub(super) skipped: bool,
}

struct Job {
    id: String,
    agent_id: String,
    cargo: bool,
    output: Mutex<Output>,
    /// None once it ended.
    live: Mutex<Option<Live>>,
    done: watch::Sender<bool>,
}

struct Live {
    stop: watch::Sender<bool>,
    contained: Option<Arc<Contained>>,
}

static JOBS: LazyLock<Mutex<Vec<Arc<Job>>>> = LazyLock::new(Default::default);

fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(|error| error.into_inner())
}

fn find(id: &str) -> Option<Arc<Job>> {
    lock(&JOBS).iter().find(|job| job.id == id).cloned()
}

/// What holds each running command.
pub(super) fn running_containments() -> Vec<Arc<Contained>> {
    lock(&JOBS)
        .iter()
        .filter_map(|job| lock(&job.live).as_ref()?.contained.clone())
        .collect()
}

pub(super) async fn start(launch: Launch) -> Result<ExternalCommandRecord, ExternalError> {
    let (stop, stopped) = watch::channel(false);
    let job = Arc::new(Job {
        id: launch.entry.command_id.clone(),
        agent_id: launch.entry.agent_id.clone(),
        cargo: launch.cargo,
        output: Default::default(),
        live: Mutex::new(Some(Live {
            stop,
            contained: None,
        })),
        done: watch::channel(false).0,
    });
    admit(&job)?;
    let environment = environment::of_a_command().await;
    let begun = match spawn(&launch, environment) {
        Ok(begun) => begun,
        Err(error) => {
            tracing::warn!("a command of an external agent did not start: {error}");
            lock(&JOBS).retain(|other| other.id != job.id);
            return Err(ErrorCode::Internal.into());
        }
    };
    if let Some(live) = lock(&job.live).as_mut() {
        live.contained = Some(begun.contained.clone());
    }
    if let Err(error) = launch.store.add_external_command(&launch.entry).await {
        tracing::warn!("a command of an external agent was not recorded: {error}");
        begun.contained.kill();
        lock(&JOBS).retain(|other| other.id != job.id);
        return Err(ErrorCode::Internal.into());
    }
    let entry = launch.entry.clone();
    tokio::spawn(watch_over(job, begun, stopped, launch));
    Ok(entry)
}

/// The limits are checked and the place taken at once.
fn admit(job: &Arc<Job>) -> Result<(), ExternalError> {
    let mut jobs = lock(&JOBS);
    let running: Vec<_> = jobs
        .iter()
        .filter(|job| lock(&job.live).is_some())
        .collect();
    let mine = running
        .iter()
        .filter(|other| other.agent_id == job.agent_id)
        .count();
    if mine >= PER_AGENT
        || running.len() >= IN_ALL
        || job.cargo && running.iter().any(|other| other.cargo)
    {
        return Err(ErrorCode::CommandBusy.into());
    }
    let mut finished = jobs.len() - running.len();
    jobs.retain(|job| {
        if finished < KEPT_FINISHED || lock(&job.live).is_some() {
            return true;
        }
        finished -= 1;
        false
    });
    jobs.push(job.clone());
    Ok(())
}

struct Begun {
    child: tokio::process::Child,
    contained: Arc<Contained>,
}

/// Nothing of the command runs before it is contained: on Windows the shell
/// first waits for a line, which is written only afterwards.
fn spawn(
    launch: &Launch,
    environment: std::collections::BTreeMap<String, String>,
) -> std::io::Result<Begun> {
    #[cfg(windows)]
    let mut command = {
        let mut command = alera_core::child_process::windowless_async_command(
            alera_core::executable_search::system_command_shell(),
        );
        command.raw_arg(format!(
            "/d /s /c \"set /p ALERA_GO=>nul & chcp 65001>nul & {}\"",
            launch.command
        ));
        command.stdin(Stdio::piped());
        command
    };
    #[cfg(not(windows))]
    let mut command = {
        let mut command = alera_core::child_process::windowless_async_command("/bin/sh");
        command.args(["-c", &launch.command]);
        command.stdin(Stdio::null());
        command.process_group(0);
        command
    };
    command
        .current_dir(&launch.folder)
        .env_clear()
        .envs(environment)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let child = command.spawn()?;
    let contained = Arc::new(containment::contain(&child)?);
    Ok(Begun { child, contained })
}

async fn watch_over(job: Arc<Job>, begun: Begun, mut stop: watch::Receiver<bool>, launch: Launch) {
    let Begun {
        mut child,
        contained,
    } = begun;
    if let Some(mut stdin) = child.stdin.take() {
        if let Err(error) = stdin.write_all(b"\r\n").await {
            tracing::warn!("a command of an external agent was not released: {error}");
        }
    }
    let readers = [
        child
            .stdout
            .take()
            .map(|out| tokio::spawn(collect(job.clone(), out))),
        child
            .stderr
            .take()
            .map(|out| tokio::spawn(collect(job.clone(), out))),
    ];
    let until = Instant::now() + launch.timeout;
    let mut look = tokio::time::interval(LOOK_EVERY);
    let mut failed_looks = 0;
    let (state, code) = loop {
        tokio::select! {
            status = child.wait() => {
                break ("exited", status.ok().and_then(|status| status.code()));
            }
            _ = stop.changed() => break ("stopped", None),
            _ = look.tick() => {
                if Instant::now() >= until {
                    break ("timedOut", None);
                }
                let allowed = launch.store.external_command_allowed(
                    &launch.entry.assignment_id,
                    &launch.entry.agent_id,
                    &launch.grant_id,
                    Utc::now(),
                );
                match allowed.await {
                    Ok(true) => failed_looks = 0,
                    Ok(false) => break ("accessEnded", None),
                    Err(error) => {
                        failed_looks += 1;
                        tracing::warn!("the permission of a command was not read: {error}");
                        if failed_looks >= MAX_FAILED_LOOKS {
                            break ("accessEnded", None);
                        }
                    }
                }
            }
        }
    };
    // Also what the command left behind it.
    contained.kill();
    let _ = tokio::time::timeout(ENDING, child.wait()).await;
    for reader in readers.into_iter().flatten() {
        let _ = tokio::time::timeout(ENDING, reader).await;
    }
    let recorded = launch
        .store
        .finish_external_command(&job.id, state, code.map(i64::from), Utc::now())
        .await;
    if let Err(error) = recorded {
        tracing::warn!("the end of a command was not recorded: {error}");
    }
    *lock(&job.live) = None;
    let _ = job.done.send(true);
}

/// Whole lines only, each masked before it can be read.
async fn collect(job: Arc<Job>, mut from: impl AsyncRead + Unpin) {
    let mut masker = Masker::default();
    let mut line = Vec::new();
    let mut buffer = [0u8; 8192];
    loop {
        let length = match from.read(&mut buffer).await {
            Ok(0) | Err(_) => break,
            Ok(length) => length,
        };
        for &byte in &buffer[..length] {
            if byte == b'\n' || line.len() >= MAX_LINE {
                let masked = masker.line(&String::from_utf8_lossy(&line));
                lock(&job.output).push(&masked);
                line.clear();
            }
            if byte != b'\n' {
                line.push(byte);
            }
        }
    }
    if !line.is_empty() {
        let masked = masker.line(&String::from_utf8_lossy(&line));
        lock(&job.output).push(&masked);
    }
}

/// None when the output is no longer kept.
pub(super) async fn read(id: &str, offset: u64, wait: Duration) -> Option<Piece> {
    let job = find(id)?;
    let until = Instant::now() + wait;
    loop {
        let ended = lock(&job.live).is_none();
        let piece = lock(&job.output).piece(offset);
        if ended {
            return Some(piece);
        }
        if !piece.text.is_empty() || Instant::now() >= until {
            return Some(Piece {
                more: true,
                ..piece
            });
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

/// Ends the whole group of a running command and waits for its record. False
/// when it does not run.
pub(in crate::terminal_host) async fn stop(id: &str) -> bool {
    let Some(job) = find(id) else {
        return false;
    };
    let mut done = job.done.subscribe();
    let asked = lock(&job.live)
        .as_ref()
        .is_some_and(|live| live.stop.send(true).is_ok());
    if asked {
        let _ = tokio::time::timeout(ENDING * 3, done.wait_for(|done| *done)).await;
    }
    asked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn too_much_output_keeps_the_end_and_is_read_in_pieces() {
        let mut output = Output::default();
        let line = "x".repeat(1000);
        for _ in 0..3000 {
            output.push(&line);
        }
        assert!(output.text.len() <= MAX_KEPT);
        let first = output.piece(0);
        assert!(first.skipped && first.more && first.text.len() <= MAX_PIECE);
        let second = output.piece(first.next);
        assert!(!second.skipped && second.next > first.next);
        // The same place gives the same text again.
        assert_eq!(output.piece(first.next).text, second.text);
    }
}
