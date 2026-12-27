//! Carries lines between the Host and one program. Reading never waits for
//! writing, so a long message in one direction cannot block the other.
use super::{ledger::Ledger, plain::Plain, translator, Outbox, Translator};
use crate::bot_worker::{FromProgram, ProgramLaunch, WorkerLink};
use crate::management_acp_transport::{AcpError, ShutdownOutcome};
use alera_core::management_acp::{
    ManagementConnection, ManagementProvider, MAX_FRAME_BYTES, MAX_SENT_FRAME_BYTES,
};
use serde_json::{json, Value};
use std::{
    future::Future,
    io,
    path::PathBuf,
    pin::Pin,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader, DuplexStream},
    process::Child,
    sync::{mpsc, Notify},
    task::{JoinHandle, JoinSet},
};

/// Vendor programs put whole tool results on one line.
const MAX_AGENT_LINE: usize = 64 * 1024 * 1024;
const QUEUE: usize = 256;

/// Dropping it ends the program, like dropping an adapter does.
pub(crate) struct Bridge(JoinHandle<io::Result<ShutdownOutcome>>);

impl Bridge {
    /// Resolves once the program ended after its input was closed.
    pub(crate) async fn finished(&mut self) -> Result<ShutdownOutcome, AcpError> {
        (&mut self.0)
            .await
            .map_err(|_| AcpError::Failed)?
            .map_err(AcpError::Io)
    }

}

impl Drop for Bridge {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Where the Worker of a conversation is found again.
#[derive(Debug, Clone)]
pub(crate) struct Kept {
    pub(crate) runtime: PathBuf,
    pub(crate) session: String,
}

pub(crate) struct Connected {
    pub(crate) stream: DuplexStream,
    pub(crate) bridge: Bridge,
    pub(crate) ledger: Arc<Ledger>,
}

pub(crate) struct Connect<'a> {
    pub(crate) provider: ManagementProvider,
    pub(crate) connection: ManagementConnection,
    pub(crate) executable: PathBuf,
    pub(crate) cwd: PathBuf,
    pub(crate) version: &'a str,
    pub(crate) probe: bool,
    /// Without it the program ends with this Host.
    pub(crate) kept: Option<Kept>,
}

type Starting = Pin<Box<dyn Future<Output = io::Result<Program>> + Send>>;

pub(crate) fn connect(launch: Connect<'_>) -> Result<Connected, AcpError> {
    let provider = launch.provider;
    let native = launch.connection == ManagementConnection::Native;
    let mut translator: Box<dyn Translator> = if native {
        translator(provider, launch.version).ok_or(AcpError::InvalidLaunch)?
    } else {
        Box::new(Plain::new(provider))
    };
    if launch.probe {
        translator.probe();
    }
    let ledger = Arc::new(Ledger::new(translator, provider, launch.connection));
    let app = native.then(|| format!("alera/{}", launch.version));
    let start = move |arguments: Vec<String>| -> Starting {
        let program = ProgramLaunch {
            executable: launch.executable.clone(),
            arguments,
            cwd: launch.cwd.clone(),
            app: app.clone(),
        };
        let kept = launch.kept.clone();
        Box::pin(async move {
            match kept {
                Some(kept) => crate::bot_worker::launch(&kept.runtime, &kept.session, program)
                    .await
                    .map(Program::Worker),
                None => Program::own(program.command().await.spawn()?),
            }
        })
    };
    Ok(carry(ledger, None, start))
}

/// Goes on with a program that ran while the Host was replaced.
pub(crate) fn reconnect(ledger: Ledger, link: WorkerLink) -> Connected {
    let start = |_| -> Starting {
        Box::pin(async { Err(io::Error::other("the program already runs")) })
    };
    carry(Arc::new(ledger), Some(Program::Worker(link)), start)
}

fn carry(
    ledger: Arc<Ledger>,
    program: Option<Program>,
    start: impl Fn(Vec<String>) -> Starting + Send + 'static,
) -> Connected {
    let (stream, client) = tokio::io::duplex(256 * 1024);
    let bridge = Bridge(tokio::spawn(run(
        Arc::clone(&ledger),
        client,
        program,
        start,
    )));
    Connected {
        stream,
        bridge,
        ledger,
    }
}

/// Its child, or one of a Worker that outlives this Host.
enum Program {
    Own {
        child: Box<Child>,
        lines: mpsc::Receiver<Value>,
        input: mpsc::UnboundedSender<Value>,
        /// Dropping it ends the tasks that read and write.
        _tasks: JoinSet<()>,
    },
    Worker(WorkerLink),
}

impl Program {
    fn own(mut child: Child) -> io::Result<Self> {
        let mut stdin = child.stdin.take().ok_or(io::ErrorKind::BrokenPipe)?;
        let stdout = child.stdout.take().ok_or(io::ErrorKind::BrokenPipe)?;
        let mut tasks = JoinSet::new();
        let (input, mut queued) = mpsc::unbounded_channel::<Value>();
        tasks.spawn(async move {
            while let Some(value) = queued.recv().await {
                if write_line(&mut stdin, &value).await.is_err() {
                    return;
                }
            }
        });
        let (from_program, lines) = mpsc::channel(QUEUE);
        tasks.spawn(read_lines(
            stdout,
            MAX_AGENT_LINE,
            Lines::Program(from_program),
        ));
        Ok(Self::Own {
            child: Box::new(child),
            lines,
            input,
            _tasks: tasks,
        })
    }

    async fn next(&mut self) -> FromProgram {
        match self {
            Self::Own { lines, .. } => lines
                .recv()
                .await
                .map_or(FromProgram::Ended(None), |line| FromProgram::Line(0, line)),
            Self::Worker(link) => link.lines.recv().await.unwrap_or(FromProgram::Ended(None)),
        }
    }

    /// The program saves its conversation once its input ends. Keep reading,
    /// so a full pipe cannot stop it from doing so.
    async fn finish(self) -> io::Result<ShutdownOutcome> {
        match self {
            Self::Own {
                mut child,
                mut lines,
                input,
                _tasks,
            } => {
                drop(input);
                while lines.recv().await.is_some() {}
                child.wait().await.map(|status| outcome(status.success()))
            }
            Self::Worker(mut link) => {
                link.sender.close_input();
                loop {
                    match link.lines.recv().await {
                        Some(FromProgram::Ended(Some(code))) => return Ok(outcome(code == 0)),
                        None | Some(FromProgram::Ended(None)) => {
                            return Err(io::ErrorKind::BrokenPipe.into())
                        }
                        Some(_) => {}
                    }
                }
            }
        }
    }
}

/// Messages of the Host are few and must never wait. Those of a program come
/// in bulk, so a full queue makes it wait.
enum Lines {
    Host(mpsc::UnboundedSender<Value>),
    Program(mpsc::Sender<Value>),
}

impl Lines {
    async fn pass(&self, line: Value) -> bool {
        match self {
            Self::Host(queue) => queue.send(line).is_ok(),
            Self::Program(queue) => queue.send(line).await.is_ok(),
        }
    }
}

/// A line that is too long ends the stream, because nothing after it can be
/// trusted to be complete.
async fn read_lines<R: AsyncRead + Unpin>(reader: R, limit: usize, lines: Lines) {
    let mut reader = BufReader::new(reader);
    let mut line = Vec::new();
    loop {
        let (used, ended) = match reader.fill_buf().await {
            Ok([]) | Err(_) => return,
            Ok(buffer) => {
                let end = buffer.iter().position(|b| *b == b'\n');
                let used = end.unwrap_or(buffer.len());
                line.extend_from_slice(&buffer[..used]);
                (used + usize::from(end.is_some()), end.is_some())
            }
        };
        reader.consume(used);
        if line.len() > limit {
            tracing::warn!("a native Agent message was too long");
            return;
        }
        if ended {
            if let Ok(value) = serde_json::from_slice(&line) {
                if !lines.pass(value).await {
                    return;
                }
            }
            line.clear();
        }
    }
}

async fn write_line<W: AsyncWrite + Unpin>(writer: &mut W, value: &Value) -> io::Result<()> {
    let mut bytes = serde_json::to_vec(value)?;
    bytes.push(b'\n');
    writer.write_all(&bytes).await?;
    writer.flush().await
}

/// The Host refuses larger frames. An update without its payload still tells
/// what happened, and an approval without one cannot be granted.
pub(super) fn fit(mut value: Value) -> Value {
    let long =
        |value: &Value| serde_json::to_vec(value).map_or(true, |v| v.len() > MAX_FRAME_BYTES);
    if !long(&value) {
        return value;
    }
    for at in ["/params/update", "/params/toolCall"] {
        if let Some(fields) = value.pointer_mut(at).and_then(Value::as_object_mut) {
            for key in ["content", "rawInput", "rawOutput"] {
                fields.remove(key);
            }
        }
    }
    if long(&value) {
        tracing::warn!("a native Agent message was left out");
        return json!({"jsonrpc":"2.0","method":"alera/omitted"});
    }
    value
}

async fn run(
    ledger: Arc<Ledger>,
    client: DuplexStream,
    mut program: Option<Program>,
    start: impl Fn(Vec<String>) -> Starting + Send,
) -> io::Result<ShutdownOutcome> {
    // Dropping this future drops the set, which ends every task in it.
    let mut tasks = JoinSet::new();
    let (reader, mut writer) = tokio::io::split(client);
    let (from_client, mut client_lines) = mpsc::unbounded_channel();
    tasks.spawn(read_lines(
        reader,
        MAX_SENT_FRAME_BYTES,
        Lines::Host(from_client),
    ));
    // The program waits while the Host is behind, but the Host is always
    // heard: it may be waiting for its own message to be taken.
    let (to_client, mut client_queue) = mpsc::unbounded_channel::<Value>();
    let behind = Arc::new((AtomicUsize::new(0), Notify::new()));
    let queued = Arc::clone(&behind);
    let writing = tokio::spawn(async move {
        while let Some(value) = client_queue.recv().await {
            if write_line(&mut writer, &value).await.is_err() {
                return;
            }
            queued.0.fetch_sub(1, Ordering::AcqRel);
            queued.1.notify_one();
        }
        let _ = writer.shutdown().await;
    });
    let tell = |lines: Vec<Value>| {
        behind.0.fetch_add(lines.len(), Ordering::AcqRel);
        for line in lines {
            let _ = to_client.send(line);
        }
    };
    tell(ledger.unread());
    loop {
        let full = behind.0.load(Ordering::Acquire) >= QUEUE;
        let next = async {
            match program.as_mut() {
                Some(program) => program.next().await,
                None => std::future::pending().await,
            }
        };
        let out: Outbox = tokio::select! {
            line = client_lines.recv() => match line {
                Some(line) => ledger.client(line),
                None => break,
            },
            line = next, if !full => match line {
                FromProgram::Line(number, line) => ledger.agent(number, Some(line)),
                FromProgram::Skipped(number) => ledger.agent(number, None),
                FromProgram::Ended(code) => {
                    tell(ledger.ended().to_client);
                    drop(to_client);
                    let _ = writing.await;
                    return match program.take() {
                        Some(Program::Own { mut child, .. }) => {
                            child.wait().await.map(|status| outcome(status.success()))
                        }
                        _ => Ok(outcome(code == Some(0))),
                    };
                }
            },
            () = behind.1.notified(), if full => continue,
        };
        if let Some(arguments) = out.launch.filter(|_| program.is_none()) {
            let started = start(arguments).await?;
            if let Program::Worker(link) = &started {
                ledger.use_worker(link.sender.clone());
            }
            program = Some(started);
        }
        if ledger.has_worker() {
            ledger.accept(out.to_agent);
        } else if let Some(Program::Own { input, .. }) = &program {
            for value in out.to_agent {
                let _ = input.send(value);
            }
        }
        tell(out.to_client);
    }
    writing.abort();
    ledger.set_direct(true);
    match program {
        Some(program) => program.finish().await,
        None => Ok(ShutdownOutcome::Graceful),
    }
}

fn outcome(success: bool) -> ShutdownOutcome {
    if success {
        ShutdownOutcome::Graceful
    } else {
        ShutdownOutcome::ExitedWithError
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_that_are_too_long_lose_their_payload_only() {
        let long = "x".repeat(MAX_FRAME_BYTES);
        let update = fit(json!({"method":"session/update","params":{"sessionId":"s",
            "update":{"toolCallId":"a","status":"completed","content":long}}}));
        assert_eq!(update["params"]["update"]["status"], "completed");
        assert!(update["params"]["update"]["content"].is_null());
        assert_eq!(fit(json!({"id":1,"x":long}))["method"], "alera/omitted");
        assert_eq!(fit(json!({"id":1})), json!({"id":1}));
    }

    #[tokio::test]
    async fn lines_end_at_a_limit_and_skip_what_is_not_json() {
        let (lines, mut seen) = mpsc::channel(8);
        let input =
            b"noise\n{\"a\":1}\n\n{\"b\":2}\n{\"c\":\"0123456789012345678901234567890\"}\n{}\n";
        read_lines(&input[..], 20, Lines::Program(lines)).await;
        assert_eq!(seen.recv().await, Some(json!({"a":1})));
        assert_eq!(seen.recv().await, Some(json!({"b":2})));
        assert_eq!(seen.recv().await, None);
    }

    #[tokio::test]
    async fn a_program_that_ends_early_refuses_the_conversation() {
        let translator = translator(ManagementProvider::Claude, "1").unwrap();
        let ledger = Ledger::new(
            translator,
            ManagementProvider::Claude,
            ManagementConnection::Native,
        );
        let connected = carry(Arc::new(ledger), None, |_| {
            #[cfg(windows)]
            let (shell, argument) = ("cmd.exe", "/c");
            #[cfg(not(windows))]
            let (shell, argument) = ("/bin/sh", "-c");
            let child = alera_core::child_process::windowless_async_command(shell)
                .args([argument, "exit 1"])
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .kill_on_drop(true)
                .spawn();
            Box::pin(async { Program::own(child?) })
        });
        let (host, mut bridge) = (connected.stream, connected.bridge);
        let (reader, mut writer) = tokio::io::split(host);
        // The program starts with the conversation, not with the connection.
        write_line(&mut writer, &json!({"id":1,"method":"initialize"}))
            .await
            .unwrap();
        let open = json!({"id":2,"method":"session/new","params":{"cwd":"x","mcpServers":[]}});
        write_line(&mut writer, &open).await.unwrap();
        let mut lines = BufReader::new(reader).lines();
        lines.next_line().await.unwrap().unwrap();
        let answer: Value =
            serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
        assert_eq!(
            (&answer["id"], &answer["error"]["code"]),
            (&json!(2), &json!(-32002))
        );
        assert!(lines.next_line().await.unwrap().is_none());
        assert_eq!(
            bridge.finished().await.unwrap(),
            ShutdownOutcome::ExitedWithError
        );
    }
}
