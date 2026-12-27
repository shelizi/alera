//! The side of the Host.
use super::*;
use serde_json::Value;
use std::net::Ipv4Addr;
use tokio::{
    net::{tcp::OwnedReadHalf, TcpStream},
    sync::mpsc,
    time::timeout,
};

pub(crate) enum FromProgram {
    Line(u64, Value),
    /// A line that is no JSON still has to be counted.
    Skipped(u64),
    /// Nothing follows. No code means that the Worker itself is gone.
    Ended(Option<i32>),
}

type Frame = (u8, Vec<u8>, Vec<u8>, Vec<u8>);

#[derive(Clone)]
pub(crate) struct WorkerSender {
    frames: mpsc::UnboundedSender<Frame>,
    #[cfg(test)]
    abandoned: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

/// Dropping it ends the program, as dropping a child would. Only the end of
/// the Host itself leaves the program running.
pub(crate) struct WorkerLink {
    pub(crate) lines: mpsc::Receiver<FromProgram>,
    pub(crate) sender: WorkerSender,
}

pub(crate) struct Attached {
    // Only the tests look at it.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) through: u64,
    /// Empty when the last Host ended before the conversation was open.
    pub(crate) snapshot: Vec<u8>,
    pub(crate) link: WorkerLink,
}

impl WorkerSender {
    fn send(&self, kind: u8, parts: [Vec<u8>; 3]) {
        #[cfg(test)]
        if self.abandoned.load(std::sync::atomic::Ordering::Acquire) {
            return;
        }
        let [a, b, c] = parts;
        let _ = self.frames.send((kind, a, b, c));
    }

    pub(crate) fn commit(&self, commit: Commit) {
        let head = commit.head().to_vec();
        self.send(COMMIT, [head, commit.snapshot, commit.input]);
    }

    /// Without a snapshot, while a conversation is still being set up.
    pub(crate) fn write(&self, input: Vec<u8>) {
        self.send(WRITE, [input, Vec::new(), Vec::new()]);
    }

    pub(crate) fn close_input(&self) {
        self.send(CLOSE_INPUT, Default::default());
    }
}

impl Drop for WorkerLink {
    fn drop(&mut self) {
        self.sender.send(DONE, Default::default());
    }
}

async fn read_lines(mut reader: OwnedReadHalf, lines: mpsc::Sender<FromProgram>) {
    let mut code = None;
    while let Ok((kind, payload)) = read_frame(&mut reader, MAX_FRAME).await {
        let line = match kind {
            LINE if payload.len() >= 8 => {
                let (number, line) = payload.split_at(8);
                let number = u64::from_le_bytes(number.try_into().unwrap_or_default());
                match serde_json::from_slice(line) {
                    Ok(value) => FromProgram::Line(number, value),
                    Err(_) => FromProgram::Skipped(number),
                }
            }
            EXITED => {
                code = payload.try_into().ok().map(i32::from_le_bytes);
                break;
            }
            _ => break,
        };
        if lines.send(line).await.is_err() {
            return;
        }
    }
    let _ = lines.send(FromProgram::Ended(code)).await;
}

async fn connect(record: &WorkerRecord) -> io::Result<Attached> {
    let handshake = async {
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, record.port)).await?;
        stream.set_nodelay(true)?;
        let who = serde_json::to_vec(&Authentication {
            session_id: record.session_id.clone(),
            token: record.token.clone(),
        })?;
        write_frame(&mut stream, AUTHENTICATE, &[&who]).await?;
        let (kind, mut payload) = read_frame(&mut stream, MAX_FRAME).await?;
        if kind != SNAPSHOT || payload.len() < 8 {
            return Err(invalid("a Bot worker answered something else"));
        }
        let snapshot = payload.split_off(8);
        let through = u64::from_le_bytes(payload.try_into().unwrap_or_default());
        Ok((stream, through, snapshot))
    };
    let (stream, through, snapshot) = timeout(CONNECT_TIMEOUT, handshake)
        .await
        .map_err(|_| io::ErrorKind::TimedOut)??;
    let (reader, mut writer) = stream.into_split();
    let (lines, received) = mpsc::channel(256);
    tokio::spawn(read_lines(reader, lines));
    let (frames, mut queued) = mpsc::unbounded_channel::<Frame>();
    // Outlives the link, so the last word of a dropped one still leaves.
    tokio::spawn(async move {
        while let Some((kind, a, b, c)) = queued.recv().await {
            if write_frame(&mut writer, kind, &[&a, &b, &c]).await.is_err() {
                return;
            }
        }
        let _ = writer.shutdown().await;
    });
    Ok(Attached {
        through,
        snapshot,
        link: WorkerLink {
            lines: received,
            sender: WorkerSender {
                frames,
                #[cfg(test)]
                abandoned: tests::abandonable(&record.session_id),
            },
        },
    })
}

/// Lets a program end by itself, so it can save its conversation.
pub(crate) async fn close(mut link: WorkerLink) {
    link.sender.close_input();
    let ended = async {
        while let Some(line) = link.lines.recv().await {
            if matches!(line, FromProgram::Ended(_)) {
                return;
            }
        }
    };
    let _ = timeout(Duration::from_secs(10), ended).await;
}

/// None when no Worker runs. An error means that one runs but does not answer.
pub(crate) async fn attach(runtime: &Path, session: &str) -> io::Result<Option<Attached>> {
    let path = record_path(runtime, session);
    let record = tokio::task::spawn_blocking(move || {
        WorkerRecord::read(&path).map(|record| record.filter(WorkerRecord::is_alive))
    })
    .await
    .map_err(io::Error::other)??;
    match record {
        Some(record) => connect(&record).await.map(Some),
        None => Ok(None),
    }
}

pub(crate) async fn launch(
    runtime: &Path,
    session: &str,
    program: ProgramLaunch,
) -> io::Result<WorkerLink> {
    let start = Start {
        runtime_dir: runtime.to_owned(),
        session_id: session.to_owned(),
        program,
    };
    let (folder, id) = (runtime.to_owned(), session.to_owned());
    let free = tokio::task::spawn_blocking(move || end_worker(&folder, &id))
        .await
        .map_err(io::Error::other)?;
    if !free {
        return Err(io::Error::other(
            "the earlier Agent of this conversation is still running",
        ));
    }
    start_worker(start).await?;
    attach(runtime, session)
        .await?
        .map(|attached| attached.link)
        .ok_or_else(|| io::Error::other("the Bot worker ended right after its start"))
}

#[cfg(not(test))]
async fn start_worker(start: Start) -> io::Result<()> {
    use tokio::io::{AsyncBufReadExt, BufReader};
    let mut command = alera_core::child_process::windowless_async_command(std::env::current_exe()?);
    command
        .arg(WORKER_ARGUMENT)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    // It must outlive this process, so it is never ended with its handle.
    let mut child = command.spawn()?;
    let started = async {
        let mut stdin = child.stdin.take().ok_or(io::ErrorKind::BrokenPipe)?;
        stdin.write_all(&serde_json::to_vec(&start)?).await?;
        stdin.shutdown().await?;
        drop(stdin);
        let stdout = child.stdout.take().ok_or(io::ErrorKind::BrokenPipe)?;
        let mut answer = String::new();
        BufReader::new(stdout.take(4096))
            .read_line(&mut answer)
            .await?;
        match answer.trim() {
            "ready" => Ok(()),
            "" => Err(io::Error::other("the Bot worker ended before it was ready")),
            error => Err(io::Error::other(error.to_owned())),
        }
    };
    let result = timeout(START_TIMEOUT, started)
        .await
        .unwrap_or_else(|_| Err(io::ErrorKind::TimedOut.into()));
    if result.is_err() {
        let _ = child.kill().await;
    }
    result
}

/// The test binary is no Worker, so it runs one on a thread of its own.
#[cfg(test)]
async fn start_worker(start: Start) -> io::Result<()> {
    super::tests::serve_on_a_thread(start, super::process::Patience::default()).await
}

/// For a build that does not know Workers: it would start a second program for
/// the same conversation. Lets every program end normally first.
pub(super) fn stop_all(runtime: &Path) -> i32 {
    let Ok(executor) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        return 1;
    };
    let workers = surviving(runtime);
    let mut left = 0;
    executor.block_on(async {
        let mut open = Vec::new();
        for record in &workers {
            if let Ok(attached) = connect(record).await {
                attached.link.sender.close_input();
                open.push(attached.link);
            }
        }
        let ended = async {
            for link in &mut open {
                while let Some(line) = link.lines.recv().await {
                    if matches!(line, FromProgram::Ended(_)) {
                        break;
                    }
                }
            }
        };
        let _ = timeout(Duration::from_secs(12), ended).await;
        drop(open);
        // The last word of each link leaves on a task of its own.
        tokio::time::sleep(Duration::from_millis(300)).await;
    });
    for record in &workers {
        if !end_worker(runtime, &record.session_id) {
            left += 1;
        }
    }
    println!("{} ended, {left} still running", workers.len() - left);
    i32::from(left > 0)
}
