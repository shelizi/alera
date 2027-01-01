//! Mermaid diagrams of the chat.
//!
//! Drawing never happens in the process that asks. The Host holds every
//! terminal of the user, and the engine can overflow its stack or eat the
//! memory, so a short-lived child of `alera` draws one diagram and ends.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{Read as _, Write as _};
use std::path::Path;
use std::process::{Child, Stdio};
use std::sync::{Arc, Condvar, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

mod retry;
pub use retry::{Retries, RETRY_AFTER};
#[cfg(feature = "chat-diagram")]
mod render;
#[cfg(feature = "chat-diagram")]
pub use render::{flatten, render, run_worker};

/// The argument that makes `alera` draw one diagram from stdin.
pub const WORKER_ARGUMENT: &str = "__alera-chat-diagram";
pub const MAX_SOURCE_BYTES: usize = 16 * 1024;
/// One answer of the relay holds 1 MiB, and this leaves room for its frame.
pub const MAX_SVG_BYTES: usize = 512 * 1024;
const MAX_ANSWER_BYTES: usize = MAX_SVG_BYTES + 16 * 1024;
const DEADLINE: Duration = Duration::from_secs(3);
const AT_ONCE: usize = 2;
const MAX_CACHED: usize = 64;
const MAX_CACHED_BYTES: usize = 8 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Drawing {
    pub svg: String,
    pub width: f32,
    pub height: f32,
}

/// Why there is no picture. The apps have their own words for each.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Failure {
    TooLarge,
    Invalid,
    Timeout,
    /// The child could not start or ended without an answer.
    Failed,
}

impl Failure {
    /// Whether the same source may still be drawn later: a busy computer or a
    /// missing program says nothing about the diagram.
    pub fn may_pass(self) -> bool {
        matches!(self, Self::Timeout | Self::Failed)
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct Order {
    source: String,
    theme: String,
}

pub type Outcome = Result<Arc<Drawing>, Failure>;

#[derive(Default)]
struct Cache {
    drawn: HashMap<(String, String), Outcome>,
    bytes: usize,
    put_off: HashMap<(String, String), (Failure, Retries)>,
}

static CACHE: LazyLock<Mutex<Cache>> = LazyLock::new(Default::default);
static SLOTS: (Mutex<usize>, Condvar) = (Mutex::new(0), Condvar::new());

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Slot;

impl Slot {
    fn take() -> Self {
        let mut used = lock(&SLOTS.0);
        while *used >= AT_ONCE {
            used = SLOTS.1.wait(used).unwrap_or_else(PoisonError::into_inner);
        }
        *used += 1;
        Self
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        *lock(&SLOTS.0) -= 1;
        SLOTS.1.notify_one();
    }
}

/// Draws with the `alera` program at `program`. Blocks, so callers keep it off
/// their main thread. A source the engine refuses is remembered; after a
/// timeout or a child that did not answer it is tried again, but not at once.
pub fn draw(program: &Path, source: &str, theme: &str) -> Outcome {
    if source.len() > MAX_SOURCE_BYTES {
        return Err(Failure::TooLarge);
    }
    let key = (source.to_owned(), theme.to_owned());
    if let Some(known) = recalled(&key, Instant::now()) {
        return known;
    }
    let _slot = Slot::take();
    if let Some(known) = recalled(&key, Instant::now()) {
        return known;
    }
    let outcome = ask_child(program, source, theme);
    remember(key, outcome.clone(), Instant::now());
    outcome
}

/// The answer to give without asking a child.
fn recalled(key: &(String, String), now: Instant) -> Option<Outcome> {
    let cache = lock(&CACHE);
    if let Some(known) = cache.drawn.get(key) {
        return Some(known.clone());
    }
    let (failure, retries) = cache.put_off.get(key)?;
    (!retries.due(now)).then_some(Err(*failure))
}

fn remember(key: (String, String), outcome: Outcome, now: Instant) {
    let mut cache = lock(&CACHE);
    if let Some(failure) = outcome.as_ref().err().copied().filter(|one| one.may_pass()) {
        if cache.put_off.len() >= MAX_CACHED {
            cache.put_off.clear();
        }
        let before = cache.put_off.get(&key).map(|(_, retries)| *retries);
        cache
            .put_off
            .insert(key, (failure, Retries::after(before, now)));
        return;
    }
    cache.put_off.remove(&key);
    let size = outcome.as_ref().map_or(0, |drawing| drawing.svg.len()) + key.0.len();
    if cache.drawn.len() >= MAX_CACHED || cache.bytes + size > MAX_CACHED_BYTES {
        cache.drawn.clear();
        cache.bytes = 0;
    }
    cache.bytes += size;
    cache.drawn.insert(key, outcome);
}

fn ask_child(program: &Path, source: &str, theme: &str) -> Outcome {
    let order = serde_json::to_vec(&Order {
        source: source.to_owned(),
        theme: theme.to_owned(),
    })
    .map_err(|_| Failure::Failed)?;
    let mut command = crate::child_process::windowless_command(program);
    command
        .arg(WORKER_ARGUMENT)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        // No token or account of the user reaches the child.
        .env_clear();
    // Windows finds its own fonts through this.
    if let Some(root) = std::env::var_os("SystemRoot") {
        command.env("SystemRoot", root);
    }
    limit_memory_before_start(&mut command);
    let mut child = command.spawn().map_err(|_| Failure::Failed)?;
    // The child waits for its order, so it is limited before it does any work.
    let _job = limit_memory(&child);
    let answer = exchange(&mut child, order);
    let _ = child.kill();
    let _ = child.wait();
    answer
}

fn exchange(child: &mut Child, order: Vec<u8>) -> Outcome {
    let mut input = child.stdin.take().ok_or(Failure::Failed)?;
    let output = child.stdout.take().ok_or(Failure::Failed)?;
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        // A child that ended early closes the pipe.
        let _ = input.write_all(&order);
        drop(input);
        let mut answer = Vec::new();
        let read = output
            .take(MAX_ANSWER_BYTES as u64 + 1)
            .read_to_end(&mut answer);
        let _ = send.send(read.map(|_| answer));
    });
    let answer = match receive.recv_timeout(DEADLINE) {
        Ok(answer) => answer.map_err(|_| Failure::Failed)?,
        Err(_) => return Err(Failure::Timeout),
    };
    read_answer(&answer)
}

fn read_answer(answer: &[u8]) -> Outcome {
    if answer.len() > MAX_ANSWER_BYTES {
        return Err(Failure::TooLarge);
    }
    match serde_json::from_slice::<Result<Drawing, Failure>>(answer) {
        Ok(drawn) => drawn.map(Arc::new),
        // Nothing or half an answer: the child crashed or ran out of memory,
        // which may not happen again.
        Err(_) => Err(Failure::Failed),
    }
}

#[cfg(windows)]
const MEMORY_BYTES: usize = 512 * 1024 * 1024;

#[cfg(windows)]
fn limit_memory_before_start(_: &mut std::process::Command) {}

/// The limit lasts as long as the returned handle.
#[cfg(windows)]
fn limit_memory(child: &Child) -> Option<std::os::windows::io::OwnedHandle> {
    use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _, OwnedHandle};
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_LIMIT_PROCESS_MEMORY,
    };

    // SAFETY: the new handle is owned exactly once, and the calls read only the
    // limits and handles that live through them.
    unsafe {
        let job = CreateJobObjectW(None, PCWSTR::null()).ok()?;
        let owned = OwnedHandle::from_raw_handle(job.0);
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags =
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_PROCESS_MEMORY;
        limits.ProcessMemoryLimit = MEMORY_BYTES;
        SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            std::ptr::from_ref(&limits).cast(),
            size_of_val(&limits) as u32,
        )
        .ok()?;
        AssignProcessToJobObject(job, HANDLE(child.as_raw_handle())).ok()?;
        Some(owned)
    }
}

/// Address space, which also counts mapped font files. macOS does not enforce
/// it, so only the deadline holds there.
#[cfg(unix)]
fn limit_memory_before_start(command: &mut std::process::Command) {
    use std::os::unix::process::CommandExt as _;

    const ADDRESS_BYTES: u64 = 2 * 1024 * 1024 * 1024;
    // SAFETY: `setrlimit` is safe to call between fork and exec.
    unsafe {
        command.pre_exec(|| {
            let limit = libc::rlimit {
                rlim_cur: ADDRESS_BYTES as libc::rlim_t,
                rlim_max: ADDRESS_BYTES as libc::rlim_t,
            };
            libc::setrlimit(libc::RLIMIT_AS, &limit);
            Ok(())
        });
    }
}

/// The limit is set before the start here, so there is nothing to keep.
#[cfg(unix)]
fn limit_memory(_: &Child) -> Option<()> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_of_the_child_are_checked() {
        let drawing = br#"{"Ok":{"svg":"<svg/>","width":2.0,"height":1.0}}"#;
        assert_eq!(read_answer(drawing).unwrap().svg, "<svg/>");
        assert_eq!(
            read_answer(br#"{"Err":"tooLarge"}"#),
            Err(Failure::TooLarge)
        );
        assert_eq!(read_answer(b""), Err(Failure::Failed));
        assert_eq!(
            read_answer(&vec![b' '; MAX_ANSWER_BYTES + 1]),
            Err(Failure::TooLarge)
        );
    }

    #[test]
    fn only_what_the_source_causes_is_kept_for_good() {
        let start = Instant::now();
        let later = start + RETRY_AFTER;
        let key = |name: &str| (name.to_owned(), "test".to_owned());
        remember(key("refused"), Err(Failure::Invalid), start);
        assert_eq!(
            recalled(&key("refused"), later),
            Some(Err(Failure::Invalid))
        );
        for failure in [Failure::Timeout, Failure::Failed] {
            let name = format!("{failure:?}");
            remember(key(&name), Err(failure), start);
            assert_eq!(recalled(&key(&name), start), Some(Err(failure)));
            assert_eq!(recalled(&key(&name), later), None);
        }
    }

    #[test]
    fn long_sources_and_missing_programs_draw_nothing() {
        let long = "a".repeat(MAX_SOURCE_BYTES + 1);
        assert_eq!(
            draw(Path::new("absent"), &long, "dark"),
            Err(Failure::TooLarge)
        );
        assert_eq!(
            draw(Path::new("absent"), "flowchart TD", "dark"),
            Err(Failure::Failed)
        );
    }
}
