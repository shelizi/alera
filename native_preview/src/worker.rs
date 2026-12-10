//! Bounded subprocess transport. No Office COM calls or waits on the UI thread.
use crate::Unavailable;
use std::{
    io::{BufRead, BufReader, Write},
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{mpsc, Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

pub const WORKER_FLAG: &str = "--native-document-preview-worker";
// The initial deadline also bounds validation and association resolution.
pub const DEFAULT_OPEN_TIMEOUT: Duration = Duration::from_secs(45);
const MAX_OPEN_TIMEOUT: Duration = Duration::from_secs(120);

/// Compressed Office size is only a scheduling hint, never a rejection limit.
/// A small but structurally complex document still gets a generous baseline.
pub fn document_open_timeout(bytes: u64) -> Duration {
    const MIB: u64 = 1024 * 1024;
    match bytes {
        0..=1_048_576 => DEFAULT_OPEN_TIMEOUT,
        n if n <= 8 * MIB => Duration::from_secs(60),
        n if n <= 32 * MIB => Duration::from_secs(90),
        _ => MAX_OPEN_TIMEOUT,
    }
}
const POLL: Duration = Duration::from_millis(15);
const RESIZE_TIMEOUT: Duration = Duration::from_secs(3);
const CLOSE_TIMEOUT: Duration = Duration::from_millis(750);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PreviewSize {
    pub width: i32,
    pub height: i32,
}
impl PreviewSize {
    pub fn valid(self) -> bool {
        (1..=32768).contains(&self.width) && (1..=32768).contains(&self.height)
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WorkerStatus {
    Loading,
    Ready,
    Closing,
    Closed,
    Unavailable(Unavailable),
}
pub struct PreviewRequest {
    pub executable: PathBuf,
    pub root: PathBuf,
    pub path: PathBuf,
    /// Dedicated host-owned clipping anchor; never pass the main editor HWND.
    pub anchor: usize,
    pub size: PreviewSize,
}
struct Shared {
    status: WorkerStatus,
    desired: PreviewSize,
    applied: Option<PreviewSize>,
    closing: bool,
}
pub struct PreviewWorker {
    shared: Arc<Mutex<Shared>>,
}

impl PreviewWorker {
    /// Process spawn, pipe operations and COM all happen off the UI thread.
    pub fn start(request: PreviewRequest) -> Result<Self, Unavailable> {
        Self::start_inner(request, DEFAULT_OPEN_TIMEOUT, true)
    }
    pub fn start_with_timeout(request: PreviewRequest, timeout: Duration) -> Result<Self, Unavailable> {
        // Explicit test/caller deadlines remain fixed, even if a size hint arrives.
        Self::start_inner(request, timeout, false)
    }
    fn start_inner(request: PreviewRequest, timeout: Duration, adaptive: bool) -> Result<Self, Unavailable> {
        if request.anchor == 0 || !request.size.valid() {
            return Err(Unavailable::InvalidViewport);
        }
        if !request.executable.is_absolute() || !request.root.is_absolute() {
            return Err(Unavailable::InvalidSource);
        }
        let shared = Arc::new(Mutex::new(Shared {
            status: WorkerStatus::Loading,
            desired: request.size,
            applied: None,
            closing: false,
        }));
        let state = shared.clone();
        thread::Builder::new().name("preview-supervisor".into())
            .spawn(move || supervise(request, state, timeout, adaptive))
            .map_err(|_| Unavailable::ActivationFailed)?;
        Ok(Self { shared })
    }
    pub fn status(&self) -> WorkerStatus {
        self.shared.lock().unwrap().status
    }
    pub fn applied_size(&self) -> Option<PreviewSize> {
        self.shared.lock().unwrap().applied
    }
    /// Coalesce rapid splitter/resize updates, retaining at most one in-flight command.
    pub fn resize(&self, size: PreviewSize) -> Result<(), Unavailable> {
        if !size.valid() { return Err(Unavailable::InvalidViewport); }
        let mut s = self.shared.lock().unwrap();
        if matches!(s.status, WorkerStatus::Ready | WorkerStatus::Loading) {
            s.desired = size;
        }
        Ok(())
    }
    /// Hide the UI-owned anchor before calling this; destroy it after terminal status.
    pub fn close(&self) {
        let mut s = self.shared.lock().unwrap();
        if matches!(s.status, WorkerStatus::Loading | WorkerStatus::Ready) {
            s.closing = true;
            s.status = WorkerStatus::Closing;
        }
    }
}
impl Drop for PreviewWorker {
    fn drop(&mut self) { self.close(); }
}

fn finish(shared: &Mutex<Shared>, status: WorkerStatus) {
    let mut s = shared.lock().unwrap();
    s.status = if s.closing { WorkerStatus::Closed } else { status };
    s.applied = None;
}
fn reap(child: &mut Child) {
    if !matches!(child.try_wait(), Ok(Some(_))) { let _ = child.kill(); }
    let _ = child.wait();
}
fn failure(token: &str) -> Unavailable {
    match token {
        "InvalidSource" => Unavailable::InvalidSource,
        "UntrustedSource" => Unavailable::UntrustedSource,
        "MissingHandler" => Unavailable::MissingHandler,
        "InvalidViewport" => Unavailable::InvalidViewport,
        _ => Unavailable::ActivationFailed,
    }
}

fn supervise(request: PreviewRequest, shared: Arc<Mutex<Shared>>, mut timeout: Duration, adaptive: bool) {
    if shared.lock().unwrap().closing {
        finish(&shared, WorkerStatus::Closed);
        return;
    }
    let started = Instant::now();
    let mut child = match Command::new(&request.executable)
        .arg(WORKER_FLAG).arg(request.anchor.to_string()).arg(std::process::id().to_string())
        .arg(request.size.width.to_string()).arg(request.size.height.to_string())
        .arg(&request.root).arg(&request.path)
        .current_dir(request.executable.parent().unwrap())
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null())
        .creation_flags(0x08000000).spawn()
    {
        Ok(child) => child,
        Err(_) => { finish(&shared, WorkerStatus::Unavailable(Unavailable::ActivationFailed)); return; }
    };
    let mut input = child.stdin.take().unwrap();
    let output = child.stdout.take().unwrap();
    let (tx, rx) = mpsc::sync_channel::<String>(8);
    if thread::Builder::new().name("preview-replies".into()).spawn(move || {
        for line in BufReader::new(output).lines() {
            let Ok(line) = line else { break };
            if line.len() > 256 || tx.send(line).is_err() { break; }
        }
    }).is_err() {
        reap(&mut child);
        finish(&shared, WorkerStatus::Unavailable(Unavailable::ActivationFailed));
        return;
    }

    let mut ready = false;
    let mut size_reported = false;
    let mut applied = request.size;
    let mut pending: Option<(u64, PreviewSize, Instant)> = None;
    let mut seq = 0u64;
    let mut close_started: Option<Instant> = None;
    let outcome = loop {
        let (closing, desired) = { let s = shared.lock().unwrap(); (s.closing, s.desired) };
        if closing && close_started.is_none() {
            close_started = Some(Instant::now());
            let _ = writeln!(input, "CLOSE").and_then(|_| input.flush());
        }
        if close_started.is_some_and(|at| at.elapsed() >= CLOSE_TIMEOUT) {
            break WorkerStatus::Closed;
        }
        if !closing && ((!ready && started.elapsed() >= timeout)
            || pending.is_some_and(|(_, _, at)| at.elapsed() >= RESIZE_TIMEOUT))
        {
            break WorkerStatus::Unavailable(Unavailable::WorkerTimeout);
        }
        match rx.recv_timeout(POLL) {
            // Only the isolated worker can report the validated source size.
            // Accept one hint before READY; measure from original spawn, not
            // from this reply. A handler cannot renew the deadline repeatedly.
            Ok(line) if line.starts_with("SOURCE_SIZE ") && !ready && !size_reported => {
                let Ok(bytes) = line[12..].parse::<u64>() else {
                    break WorkerStatus::Unavailable(Unavailable::ActivationFailed);
                };
                size_reported = true;
                if adaptive { timeout = document_open_timeout(bytes); }
            }
            Ok(line) if line == "READY" && !ready => {
                ready = true;
                let mut s = shared.lock().unwrap();
                if !s.closing { s.status = WorkerStatus::Ready; s.applied = Some(applied); }
            }
            Ok(line) if line.starts_with("OK ") => {
                if let Some((id, size, _)) = pending {
                    if line[3..].parse::<u64>().ok() != Some(id) {
                        break WorkerStatus::Unavailable(Unavailable::ActivationFailed);
                    }
                    pending = None;
                    applied = size;
                    shared.lock().unwrap().applied = Some(size);
                } else { break WorkerStatus::Unavailable(Unavailable::ActivationFailed); }
            }
            Ok(line) if line.starts_with("ERROR ") =>
                break WorkerStatus::Unavailable(failure(&line[6..])),
            Ok(line) if line == "CLOSED" && closing => break WorkerStatus::Closed,
            Ok(_) => break WorkerStatus::Unavailable(Unavailable::ActivationFailed),
            Err(mpsc::RecvTimeoutError::Disconnected) =>
                break WorkerStatus::Unavailable(Unavailable::WorkerExited),
            Err(mpsc::RecvTimeoutError::Timeout) => (),
        }
        if ready && !closing && pending.is_none() && desired != applied {
            seq = seq.wrapping_add(1);
            if writeln!(input, "SIZE {seq} {} {}", desired.width, desired.height)
                .and_then(|_| input.flush()).is_err() {
                break WorkerStatus::Unavailable(Unavailable::WorkerExited);
            }
            pending = Some((seq, desired, Instant::now()));
        }
    };
    // Only this dedicated child is killed. Never terminate shared Word/Excel.
    drop(input);
    if outcome == WorkerStatus::Closed {
        let deadline = Instant::now() + Duration::from_millis(100);
        while Instant::now() < deadline && !matches!(child.try_wait(), Ok(Some(_))) {
            thread::sleep(POLL);
        }
    }
    reap(&mut child);
    finish(&shared, outcome);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn document_deadlines_are_bounded_not_size_rejections() {
        const MIB: u64 = 1024 * 1024;
        for (bytes, seconds) in [(0, 45), (MIB, 45), (MIB + 1, 60),
            (8 * MIB, 60), (8 * MIB + 1, 90), (32 * MIB, 90),
            (32 * MIB + 1, 120), (u64::MAX, 120)] {
            assert_eq!(document_open_timeout(bytes), Duration::from_secs(seconds));
        }
    }
    #[test]
    fn bounded_sizes() {
        assert!(!PreviewSize { width: 0, height: 1 }.valid());
        assert!(!PreviewSize { width: 32769, height: 1 }.valid());
        assert!(PreviewSize { width: 640, height: 480 }.valid());
    }
    #[test]
    fn wire_errors_preserve_fallback() {
        assert_eq!(failure("MissingHandler"), Unavailable::MissingHandler);
        assert_eq!(failure("UntrustedSource"), Unavailable::UntrustedSource);
        assert_eq!(failure("bad"), Unavailable::ActivationFailed);
    }
}
