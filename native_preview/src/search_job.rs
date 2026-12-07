//! Shared search subprocess supervisor for Classic and GPUI.
use crate::document_search::{SearchError, SearchQuery, SearchResponse, SEARCH_FLAG};
use std::{
    io::{Read, Write},
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{atomic::{AtomicBool, Ordering}, mpsc, Arc},
    thread,
    time::{Duration, Instant},
};

pub const MAX_SEARCH_REPLY: usize = 2 * 1024 * 1024;
const SEARCH_TIMEOUT: Duration = Duration::from_secs(50);

pub struct SearchJob {
    canceled: Arc<AtomicBool>,
    reply: mpsc::Receiver<SearchResponse>,
}
impl SearchJob {
    pub fn start(executable: PathBuf, root: PathBuf, path: PathBuf, query: SearchQuery)
        -> Result<Self, SearchError>
    {
        if !executable.is_absolute() || !root.is_absolute() {
            return Err(SearchError::InvalidSource);
        }
        if query.query.trim().is_empty()
            || query.query.chars().count() > crate::document_search::MAX_QUERY_CHARS
            || query.query.contains('\0') {
            return Err(SearchError::InvalidQuery);
        }
        let request = serde_json::to_vec(&query).map_err(|_| SearchError::InvalidQuery)?;
        if request.len() > 4096 { return Err(SearchError::InvalidQuery); }
        let canceled = Arc::new(AtomicBool::new(false));
        let flag = canceled.clone();
        let (tx, reply) = mpsc::sync_channel(1);
        thread::Builder::new().name("document-search-supervisor".into()).spawn(move || {
            let response = supervise(executable, root, path, &request, &flag)
                .unwrap_or_else(|error| SearchResponse::from(Err(error)));
            let _ = tx.send(response);
        }).map_err(|_| SearchError::WorkerUnavailable)?;
        Ok(Self { canceled, reply })
    }

    pub fn poll(&self) -> Option<SearchResponse> {
        match self.reply.try_recv() {
            Ok(reply) => Some(reply),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(SearchResponse::from(Err(SearchError::WorkerUnavailable))),
        }
    }

    pub fn cancel(&self) { self.canceled.store(true, Ordering::Relaxed); }
}
impl Drop for SearchJob {
    fn drop(&mut self) { self.cancel(); }
}

// Reap only the child this supervisor owns, even on errors.
struct Reap(Child);
impl Drop for Reap {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}
fn supervise(executable: PathBuf, root: PathBuf, path: PathBuf, request: &[u8], canceled: &AtomicBool)
    -> Result<SearchResponse, SearchError>
{
    if canceled.load(Ordering::Relaxed) { return Err(SearchError::Canceled); }
    let deadline = Instant::now() + SEARCH_TIMEOUT;
    let mut child = Reap(Command::new(executable)
        .arg(SEARCH_FLAG).arg(root).arg(path)
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null())
        .creation_flags(0x08000000) // CREATE_NO_WINDOW
        .spawn().map_err(|_| SearchError::WorkerUnavailable)?);
    let mut stdin = child.0.stdin.take().ok_or(SearchError::WorkerUnavailable)?;
    let stdout = child.0.stdout.take().ok_or(SearchError::WorkerUnavailable)?;
    let (tx, rx) = mpsc::sync_channel(1);
    // The reader drains the pipe while the supervisor can still cancel or
    // kill the child. Do not wait for exit with a full stdout pipe.
    thread::Builder::new().name("document-search-reply".into()).spawn(move || {
        let mut bytes = Vec::new();
        let result = stdout.take((MAX_SEARCH_REPLY + 1) as u64).read_to_end(&mut bytes)
            .map_err(|_| SearchError::WorkerUnavailable)
            .and_then(|_| {
                if bytes.len() > MAX_SEARCH_REPLY { Err(SearchError::ResourceLimit) }
                else { serde_json::from_slice::<SearchResponse>(&bytes).map_err(|_| SearchError::WorkerUnavailable) }
            });
        let _ = tx.send(result);
    }).map_err(|_| SearchError::WorkerUnavailable)?;
    // Small bounded request, below Windows' default anonymous pipe buffer.
    stdin.write_all(request).map_err(|_| SearchError::WorkerUnavailable)?;
    drop(stdin);
    let mut response = None;
    let mut exited = false;
    loop {
        if canceled.load(Ordering::Relaxed) { return Err(SearchError::Canceled); }
        if Instant::now() >= deadline { return Err(SearchError::TimedOut); }
        if response.is_none() {
            match rx.try_recv() {
                Ok(result) => response = Some(result?),
                Err(mpsc::TryRecvError::Disconnected) => return Err(SearchError::WorkerUnavailable),
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if !exited {
            if let Some(status) = child.0.try_wait().map_err(|_| SearchError::WorkerUnavailable)? {
                if !status.success() { return Err(SearchError::WorkerUnavailable); }
                exited = true;
            }
        }
        if exited {
            if let Some(reply) = response.take() {
                if reply.result.is_some() == reply.error.is_some() {
                    return Err(SearchError::WorkerUnavailable);
                }
                return Ok(reply);
            }
        }
        thread::sleep(Duration::from_millis(15));
    }
}
