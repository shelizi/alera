//! The Worker itself: one program, at most one Host at a time.
use super::*;
use std::{
    collections::VecDeque,
    net::Ipv4Addr,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    net::{TcpListener, TcpStream},
    process::Child,
    sync::{mpsc, Notify, Semaphore},
    time::{sleep_until, timeout, Instant},
};

/// Nothing is ever dropped. The program waits while this much is unread.
const MAX_UNREAD: usize = 64 * 1024 * 1024;
const MAX_CONNECTIONS: usize = 8;
/// A child of the program may keep its output open after it ended.
const LAST_OUTPUT: Duration = Duration::from_secs(2);

/// How long a program goes on without a Host and without saying anything.
#[derive(Debug, Clone, Copy)]
pub(super) struct Patience {
    pub(super) idle: Duration,
    pub(super) busy: Duration,
    /// Between the end of its input and being ended.
    pub(super) closing: Duration,
}

impl Default for Patience {
    fn default() -> Self {
        Self {
            idle: Duration::from_secs(30 * 60),
            busy: Duration::from_secs(2 * 60 * 60),
            closing: Duration::from_secs(30),
        }
    }
}

enum Event {
    Line(Vec<u8>),
    OutputEnded,
    Host(TcpStream),
    Frame(u64, u8, Vec<u8>),
    HostLeft(u64),
}

type Frames = mpsc::UnboundedSender<(u8, Vec<u8>, Arc<Vec<u8>>)>;

pub(super) fn run() -> i32 {
    match start() {
        Ok(()) => 0,
        Err(error) => {
            let _ = writeln!(io::stdout(), "{error}");
            1
        }
    }
}

fn start() -> anyhow::Result<()> {
    let start: Start = serde_json::from_reader(io::stdin().lock())?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let served = runtime.block_on(serve(start, Patience::default(), || {
        let mut out = io::stdout().lock();
        let _ = out.write_all(b"ready\n").and_then(|()| out.flush());
    }));
    // A read of the output may never return: a tool that the program started
    // can keep the pipe open.
    runtime.shutdown_background();
    served
}

struct Unread {
    bytes: AtomicUsize,
    room: Notify,
}

/// Ends the output at a line that is too long, because nothing after it can be
/// trusted to be complete.
async fn read_output(
    output: impl AsyncRead + Unpin,
    events: mpsc::UnboundedSender<Event>,
    unread: Arc<Unread>,
) {
    let mut output = BufReader::with_capacity(64 * 1024, output);
    loop {
        while unread.bytes.load(Ordering::Acquire) >= MAX_UNREAD {
            unread.room.notified().await;
        }
        let mut line = Vec::new();
        let mut limited = (&mut output).take(MAX_LINE as u64 + 1);
        match limited.read_until(b'\n', &mut line).await {
            Ok(1..) if line.last() == Some(&b'\n') => {}
            _ => break,
        }
        line.pop();
        unread.bytes.fetch_add(line.len(), Ordering::AcqRel);
        if events.send(Event::Line(line)).is_err() {
            return;
        }
    }
    let _ = events.send(Event::OutputEnded);
}

/// One authenticated Host after the other. A new one replaces the last.
struct Hosts {
    events: mpsc::UnboundedSender<Event>,
    current: Option<(u64, Frames)>,
    count: u64,
}

impl Hosts {
    fn send(&self, kind: u8, head: Vec<u8>, body: &Arc<Vec<u8>>) {
        if let Some((_, frames)) = &self.current {
            let _ = frames.send((kind, head, Arc::clone(body)));
        }
    }

    fn is(&self, host: u64) -> bool {
        self.current.as_ref().is_some_and(|(id, _)| *id == host)
    }

    fn admit(&mut self, stream: TcpStream) {
        self.count += 1;
        let id = self.count;
        let (mut reader, mut writer) = stream.into_split();
        let (frames, mut queued) = mpsc::unbounded_channel::<(u8, Vec<u8>, Arc<Vec<u8>>)>();
        self.current = Some((id, frames));
        // Ends when a newer Host replaces the queue, which closes the socket.
        tokio::spawn(async move {
            while let Some((kind, head, body)) = queued.recv().await {
                if write_frame(&mut writer, kind, &[&head, &body])
                    .await
                    .is_err()
                {
                    return;
                }
            }
            let _ = writer.shutdown().await;
        });
        let events = self.events.clone();
        tokio::spawn(async move {
            while let Ok((kind, payload)) = read_frame(&mut reader, MAX_FRAME).await {
                if events.send(Event::Frame(id, kind, payload)).is_err() {
                    return;
                }
            }
            let _ = events.send(Event::HostLeft(id));
        });
    }
}

async fn accept(
    listener: TcpListener,
    known: Authentication,
    events: mpsc::UnboundedSender<Event>,
) {
    let known = Arc::new(known);
    let slots = Arc::new(Semaphore::new(MAX_CONNECTIONS));
    loop {
        let Ok((mut stream, _)) = listener.accept().await else {
            tokio::time::sleep(Duration::from_millis(100)).await;
            continue;
        };
        let Ok(slot) = Arc::clone(&slots).try_acquire_owned() else {
            continue;
        };
        let (known, events) = (Arc::clone(&known), events.clone());
        tokio::spawn(async move {
            let _slot = slot;
            let first = timeout(CONNECT_TIMEOUT, read_frame(&mut stream, MAX_AUTH)).await;
            let Ok(Ok((AUTHENTICATE, payload))) = first else {
                return;
            };
            let admitted = serde_json::from_slice::<Authentication>(&payload)
                .is_ok_and(|a| a.session_id == known.session_id && a.token == known.token);
            if admitted {
                let _ = stream.set_nodelay(true);
                let _ = events.send(Event::Host(stream));
            }
        });
    }
}

/// Removes the record when the Worker ends in any way it can notice.
struct Published {
    path: PathBuf,
    token: String,
}

impl Drop for Published {
    fn drop(&mut self) {
        let own = WorkerRecord::read(&self.path)
            .ok()
            .flatten()
            .is_some_and(|record| record.token == self.token);
        if own {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

pub(super) async fn serve(
    start: Start,
    patience: Patience,
    ready: impl FnOnce(),
) -> anyhow::Result<()> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    let broken = || io::Error::from(io::ErrorKind::BrokenPipe);
    let mut child = start.program.command().await.spawn()?;
    let stdin = child.stdin.take().ok_or_else(broken)?;
    let stdout = child.stdout.take().ok_or_else(broken)?;
    let pid = std::process::id();
    let record = WorkerRecord {
        schema: SCHEMA,
        session_id: start.session_id.clone(),
        worker_pid: pid,
        worker_start_time: crate::terminal_host::resources::seal_shell_process(pid)
            .ok_or_else(|| anyhow::anyhow!("the Bot worker could not identify itself"))?
            .start_time,
        program_pid: child.id().unwrap_or_default(),
        port: listener.local_addr()?.port(),
        token: uuid::Uuid::new_v4().to_string(),
    };
    let _published = Published {
        path: record.publish(&start.runtime_dir)?,
        token: record.token.clone(),
    };
    let (events, incoming) = mpsc::unbounded_channel();
    let known = Authentication {
        session_id: record.session_id.clone(),
        token: record.token.clone(),
    };
    let unread = Arc::new(Unread {
        bytes: AtomicUsize::new(0),
        room: Notify::new(),
    });
    let accepting = tokio::spawn(accept(listener, known, events.clone()));
    let reading = tokio::spawn(read_output(stdout, events.clone(), Arc::clone(&unread)));
    let (input, mut queued) = mpsc::unbounded_channel::<Vec<u8>>();
    // Writing apart from reading: a program that does not read its input can
    // still be heard.
    let writing = tokio::spawn(async move {
        let mut stdin = stdin;
        while let Some(bytes) = queued.recv().await {
            if stdin.write_all(&bytes).await.is_err() || stdin.flush().await.is_err() {
                return;
            }
        }
    });
    ready();
    let hosts = Hosts {
        events,
        current: None,
        count: 0,
    };
    carry(&mut child, incoming, hosts, unread, input, patience).await;
    accepting.abort();
    reading.abort();
    writing.abort();
    let _ = child.kill().await;
    Ok(())
}

async fn carry(
    child: &mut Child,
    mut events: mpsc::UnboundedReceiver<Event>,
    mut hosts: Hosts,
    unread: Arc<Unread>,
    input: mpsc::UnboundedSender<Vec<u8>>,
    patience: Patience,
) {
    let nothing = Arc::new(Vec::new());
    let mut lines: VecDeque<(u64, Arc<Vec<u8>>)> = VecDeque::new();
    let mut last = 0u64;
    let mut commit = Commit::default();
    let mut input = Some(input);
    let mut code: Option<i32> = None;
    let mut open = true;
    let mut told = false;
    let mut last_output_until: Option<Instant> = None;
    let mut quiet_since = Instant::now();
    let mut closing_until: Option<Instant> = None;
    loop {
        if code.is_some() && !open && !told {
            told = true;
            let code = code.unwrap_or(-1).to_le_bytes().to_vec();
            hosts.send(EXITED, code, &nothing);
        }
        let alone_until = hosts.current.is_none().then(|| {
            let wait = if commit.busy && code.is_none() {
                patience.busy
            } else {
                patience.idle
            };
            quiet_since + wait
        });
        // After its end, `closing` is the time the Host has to read the rest.
        let until = [
            alone_until,
            closing_until,
            last_output_until.filter(|_| open),
        ]
        .into_iter()
        .flatten()
        .min();
        tokio::select! {
            event = events.recv() => match event {
                None => return,
                Some(Event::Line(line)) => {
                    last += 1;
                    quiet_since = Instant::now();
                    let line = Arc::new(line);
                    hosts.send(LINE, last.to_le_bytes().to_vec(), &line);
                    lines.push_back((last, line));
                }
                Some(Event::OutputEnded) => open = false,
                Some(Event::Host(stream)) => {
                    hosts.admit(stream);
                    let snapshot = Arc::new(commit.snapshot.clone());
                    hosts.send(SNAPSHOT, commit.through.to_le_bytes().to_vec(), &snapshot);
                    for (number, line) in &lines {
                        hosts.send(LINE, number.to_le_bytes().to_vec(), line);
                    }
                    told = false;
                }
                Some(Event::HostLeft(host)) => {
                    if hosts.is(host) {
                        hosts.current = None;
                        quiet_since = Instant::now();
                        if closing_until.is_some() && code.is_some() {
                            return;
                        }
                    }
                }
                Some(Event::Frame(host, kind, payload)) if hosts.is(host) => match kind {
                    COMMIT => {
                        let Some(mut next) = Commit::parse(payload) else { return };
                        if next.through > last || next.through < commit.through {
                            return;
                        }
                        let bytes = std::mem::take(&mut next.input);
                        commit = next;
                        while lines.front().is_some_and(|(n, _)| *n <= commit.through) {
                            if let Some((_, line)) = lines.pop_front() {
                                unread.bytes.fetch_sub(line.len(), Ordering::AcqRel);
                                unread.room.notify_one();
                            }
                        }
                        if let Some(input) = input.as_ref().filter(|_| !bytes.is_empty()) {
                            let _ = input.send(bytes);
                        }
                    }
                    WRITE => {
                        if let Some(input) = &input {
                            let _ = input.send(payload);
                        }
                    }
                    CLOSE_INPUT => {
                        // Queued input is written first, then the pipe closes.
                        input = None;
                        closing_until = Some(Instant::now() + patience.closing);
                    }
                    KILL | DONE => return,
                    _ => return,
                },
                Some(Event::Frame(..)) => {}
            },
            status = child.wait(), if code.is_none() => {
                code = Some(status.ok().and_then(|s| s.code()).unwrap_or(-1));
                last_output_until = Some(Instant::now() + LAST_OUTPUT);
                if closing_until.is_some() && hosts.current.is_none() {
                    return;
                }
                closing_until = closing_until.map(|_| Instant::now() + patience.closing);
            }
            _ = sleep_until(until.unwrap_or_else(Instant::now)), if until.is_some() => {
                let now = Instant::now();
                if last_output_until.is_some_and(|at| now >= at) && open {
                    open = false;
                    continue;
                }
                if closing_until.is_some_and(|at| now >= at)
                    || code.is_some()
                    || input.is_none()
                {
                    return;
                }
                // Like a normal end, so the program can save its conversation.
                input = None;
                closing_until = Some(now + patience.closing);
            }
        }
    }
}
