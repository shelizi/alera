//! Carries lines between the Host and one vendor program. Reading never waits
//! for writing, so a long message in one direction cannot block the other.
use super::{translator, Outbox};
use crate::management_acp_transport::{AcpError, ShutdownOutcome};
use alera_core::management_acp::{ManagementProvider, MAX_FRAME_BYTES, MAX_SENT_FRAME_BYTES};
use serde_json::{json, Value};
use std::{io, path::PathBuf, process::Stdio};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader, DuplexStream},
    process::Child,
    sync::mpsc,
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

pub(crate) fn connect(
    provider: ManagementProvider,
    executable: PathBuf,
    cwd: PathBuf,
    version: &str,
    probe: bool,
) -> Result<(DuplexStream, Bridge), AcpError> {
    let mut translator = translator(provider, version).ok_or(AcpError::InvalidLaunch)?;
    if probe {
        translator.probe();
    }
    let (host, client) = tokio::io::duplex(256 * 1024);
    let app = format!("alera/{version}");
    let start = move |arguments: Vec<String>| {
        let (executable, cwd, app) = (executable.clone(), cwd.clone(), app.clone());
        async move {
            let mut command = alera_core::child_process::windowless_async_command(executable);
            command
                .args(arguments)
                .current_dir(cwd)
                .env("CLAUDE_AGENT_SDK_CLIENT_APP", app)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .kill_on_drop(true);
            crate::login_shell_environment::apply_login_shell_environment(
                &mut command,
                &Default::default(),
            )
            .await;
            crate::management_acp_transport::forget_terminal(&mut command);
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
            command.spawn()
        }
    };
    Ok((host, Bridge(tokio::spawn(run(translator, client, start)))))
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
fn fit(mut value: Value) -> Value {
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

async fn run<S, F>(
    mut translator: Box<dyn super::Translator>,
    client: DuplexStream,
    start: S,
) -> io::Result<ShutdownOutcome>
where
    S: Fn(Vec<String>) -> F,
    F: std::future::Future<Output = io::Result<Child>>,
{
    // Dropping this future drops the set, which ends every task in it.
    let mut tasks = JoinSet::new();
    let (reader, mut writer) = tokio::io::split(client);
    let (from_client, mut client_lines) = mpsc::unbounded_channel();
    tasks.spawn(read_lines(
        reader,
        MAX_SENT_FRAME_BYTES,
        Lines::Host(from_client),
    ));
    let (to_client, mut client_queue) = mpsc::channel::<Value>(QUEUE);
    let writing = tokio::spawn(async move {
        while let Some(value) = client_queue.recv().await {
            if write_line(&mut writer, &fit(value)).await.is_err() {
                return;
            }
        }
        let _ = writer.shutdown().await;
    });
    let (from_agent, mut agent_lines) = mpsc::channel(QUEUE);
    let mut from_agent = Some(from_agent);
    let mut program: Option<(Child, mpsc::UnboundedSender<Value>)> = None;
    loop {
        let mut out = Outbox::default();
        tokio::select! {
            line = client_lines.recv() => match line {
                Some(line) => translator.client(line, &mut out),
                None => break,
            },
            line = agent_lines.recv(), if program.is_some() => match line {
                Some(line) => translator.agent(line, &mut out),
                None => {
                    translator.ended(&mut out);
                    for value in out.to_client {
                        let _ = to_client.send(value).await;
                    }
                    drop(to_client);
                    let _ = writing.await;
                    let (mut child, _) = program.take().expect("a running program");
                    return child.wait().await.map(outcome);
                }
            },
        }
        let launched = out
            .launch
            .and_then(|arguments| Some((arguments, from_agent.take()?)));
        if let Some((arguments, lines)) = launched {
            let mut child = start(arguments).await?;
            let mut stdin = child.stdin.take().ok_or(io::ErrorKind::BrokenPipe)?;
            let stdout = child.stdout.take().ok_or(io::ErrorKind::BrokenPipe)?;
            let (queue, mut queued) = mpsc::unbounded_channel::<Value>();
            tasks.spawn(async move {
                while let Some(value) = queued.recv().await {
                    if write_line(&mut stdin, &value).await.is_err() {
                        return;
                    }
                }
            });
            tasks.spawn(read_lines(stdout, MAX_AGENT_LINE, Lines::Program(lines)));
            program = Some((child, queue));
        }
        if let Some((_, queue)) = &program {
            for value in out.to_agent {
                let _ = queue.send(value);
            }
        }
        for value in out.to_client {
            if to_client.send(value).await.is_err() {
                break;
            }
        }
    }
    writing.abort();
    let Some((mut child, queue)) = program else {
        return Ok(ShutdownOutcome::Graceful);
    };
    // The program saves its conversation once its input ends. Keep reading, so
    // a full pipe cannot stop it from doing so.
    drop(queue);
    while agent_lines.recv().await.is_some() {}
    child.wait().await.map(outcome)
}

fn outcome(status: std::process::ExitStatus) -> ShutdownOutcome {
    if status.success() {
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
        let (host, client) = tokio::io::duplex(4096);
        let translator = translator(ManagementProvider::Claude, "1").unwrap();
        let mut bridge = Bridge(tokio::spawn(run(translator, client, |_| async {
            #[cfg(windows)]
            let (shell, argument) = ("cmd.exe", "/c");
            #[cfg(not(windows))]
            let (shell, argument) = ("/bin/sh", "-c");
            alera_core::child_process::windowless_async_command(shell)
                .args([argument, "exit 1"])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .kill_on_drop(true)
                .spawn()
        })));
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
