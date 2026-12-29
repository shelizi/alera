use std::collections::VecDeque;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use alera_core::child_process::detached_windowless_async_command;
use anyhow::{anyhow, Context, Result};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::TcpStream;
use tokio::time::{sleep, timeout, Instant};
use uuid::Uuid;

mod connection_health;
mod multiplexed;
mod persistence;
#[cfg(test)]
mod stale_control_tests;

pub(crate) use connection_health::{HostConnectFailure, CONNECT_TIMEOUT, REQUEST_TIMEOUT};
#[cfg(test)]
pub(crate) use multiplexed::HeartbeatConfig;
pub(crate) use multiplexed::{ConnectionEvent, MultiplexError, SharedHostSession};

use crate::terminal_host::control_file::{CONTROL_FILE_NAME, RUNTIME_CONTROL_FILE_NAME};
use crate::terminal_host::protocol::{
    DEFAULT_DETACHED_SESSION_SHUTDOWN_DELAY_SECONDS, DEFAULT_EMPTY_SHUTDOWN_DELAY_SECONDS,
    DEFAULT_SCROLLBACK_BYTES, PROTOCOL_VERSION, RUNTIME_HOST_BOOTSTRAP_CAPABILITY,
    RUNTIME_HOST_CAPABILITY, RUNTIME_HOST_MANAGED_WORKSPACE_CAPABILITY,
    RUNTIME_HOST_MOBILE_CAPABILITY,
};
use crate::terminal_host::runtime_owner;

/// How long to look for the Host of someone else after our own one ended.
const STARTUP_TIMEOUT: Duration = Duration::from_secs(10);
/// A Host that runs may take this long: with a large history it publishes its
/// control file more than ten seconds before it answers.
const LIVE_STARTUP_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_PENDING_UI_EVENTS: usize = 32;

fn published_hosts(runtime_dir: &Path) -> connection_health::PublishedHosts {
    [CONTROL_FILE_NAME, RUNTIME_CONTROL_FILE_NAME].map(|name| {
        let meta = std::fs::metadata(runtime_dir.join(name)).ok()?;
        Some((meta.modified().ok()?, meta.len()))
    })
}

pub(crate) struct RuntimeHostRpcClient {
    reader: Lines<BufReader<OwnedReadHalf>>,
    writer: OwnedWriteHalf,
    next_request_id: i64,
    pending_ui_events: VecDeque<Value>,
    removal_progress: Option<fn(&str)>,
}

#[derive(Debug, Deserialize)]
struct RuntimeHostControl {
    #[serde(rename = "protocolVersion")]
    protocol_version: i64,
    #[serde(default)]
    pid: Option<u32>,
    port: u16,
    token: String,
    #[serde(rename = "runtimeCapabilities", default)]
    runtime_capabilities: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RuntimeHostFrame {
    id: Option<i64>,
    ok: Option<bool>,
    payload: Option<Value>,
    error: Option<String>,
    error_code: Option<String>,
    #[serde(default)]
    error_details: Value,
    event: Option<String>,
}

impl RuntimeHostRpcClient {
    /// Transfer an already authenticated, no-start local connection to the
    /// Native stdin/stdout event pump. Neither GPUI nor the pump sees the
    /// Host control-file token or gains the ability to start another Host.
    pub(crate) fn into_terminal_stream_parts(
        self,
    ) -> (Lines<BufReader<OwnedReadHalf>>, OwnedWriteHalf, i64) {
        (self.reader, self.writer, self.next_request_id)
    }

    /// Connect as a local Alera App (not CLI) to accept Host-authorized UI
    /// commands. Never starts the Host; the CLI owns its control-file token.
    pub(crate) async fn connect_native_ui_app(runtime_dir: &Path) -> Result<Option<Self>> {
        Self::connect_if_running(runtime_dir, None, true).await
    }

    pub(crate) async fn connect(runtime_dir: &Path) -> Result<Option<Self>> {
        Self::connect_if_running(runtime_dir, None, false).await
    }

    pub(crate) async fn connect_mobile(runtime_dir: &Path) -> Result<Option<Self>> {
        Self::connect_with_required_capability(runtime_dir, RUNTIME_HOST_MOBILE_CAPABILITY).await
    }

    pub(crate) async fn connect_with_required_capability(
        runtime_dir: &Path,
        required_capability: &str,
    ) -> Result<Option<Self>> {
        Self::connect_if_running(runtime_dir, Some(required_capability), false).await
    }

    async fn connect_if_running(
        runtime_dir: &Path,
        required_capability: Option<&str>,
        native_ui_app: bool,
    ) -> Result<Option<Self>> {
        match Self::connect_classified(runtime_dir, required_capability, native_ui_app).await {
            Ok(client) => Ok(Some(client)),
            Err(HostConnectFailure::NotRunning) => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    /// Connect and preserve the distinction between "no Host running" and
    /// "Host is alive but busy/timed out". Never starts a Host.
    pub(crate) async fn connect_classified(
        runtime_dir: &Path,
        required_capability: Option<&str>,
        native_ui_app: bool,
    ) -> std::result::Result<Self, HostConnectFailure> {
        let mut last_failure = HostConnectFailure::NotRunning;
        for control_path in [
            runtime_dir.join(CONTROL_FILE_NAME),
            runtime_dir.join(RUNTIME_CONTROL_FILE_NAME),
        ] {
            match Self::connect_control_file_classified(
                runtime_dir,
                &control_path,
                required_capability,
                native_ui_app,
            )
            .await
            {
                Ok(client) => return Ok(client),
                Err(HostConnectFailure::NotRunning) => continue,
                Err(failure) => last_failure = failure,
            }
        }
        Err(last_failure)
    }

    pub(crate) async fn connect_or_start(runtime_dir: &Path) -> Result<Self> {
        match Self::connect_classified(runtime_dir, None, false).await {
            Ok(client) => return Ok(client),
            Err(HostConnectFailure::NotRunning) => {}
            Err(error) => return Err(error.into()),
        }
        Self::start(runtime_dir, None, false).await
    }

    pub(crate) async fn connect_or_start_persistent(runtime_dir: &Path) -> Result<Self> {
        persistence::connect_or_start_persistent(runtime_dir).await
    }

    pub(crate) async fn connect_or_start_mobile(runtime_dir: &Path) -> Result<Self> {
        Self::connect_or_start_with_required_capability(runtime_dir, RUNTIME_HOST_MOBILE_CAPABILITY)
            .await
    }

    pub(crate) async fn connect_or_start_with_required_capability(
        runtime_dir: &Path,
        required_capability: &str,
    ) -> Result<Self> {
        match Self::connect_classified(runtime_dir, Some(required_capability), false).await {
            Ok(client) => return Ok(client),
            Err(HostConnectFailure::NotRunning) => {}
            Err(error) => return Err(error.into()),
        }
        Self::start(runtime_dir, Some(required_capability), false).await
    }

    async fn start(
        runtime_dir: &Path,
        required_capability: Option<&str>,
        persistent: bool,
    ) -> Result<Self> {
        tokio::fs::create_dir_all(runtime_dir).await?;
        use crate::terminal_host::diagnostics::startup_event;
        if let Err(error) = runtime_owner::ensure_no_live_owner(runtime_dir) {
            startup_event(
                runtime_dir,
                "WARN",
                "client-preflight-rejected",
                &format!("{error:#}"),
            );
            return Self::join_live_owner(runtime_dir, required_capability, error).await;
        }
        let control_file = runtime_dir.join(RUNTIME_CONTROL_FILE_NAME);
        let token = Uuid::new_v4().to_string();
        let executable = std::env::current_exe().context("failed to resolve current alera CLI")?;
        let mut command = detached_windowless_async_command(executable);
        command
            .arg(crate::runtime_host_supervisor::SUPERVISE_COMMAND)
            .arg("--runtime-dir")
            .arg(runtime_dir)
            .arg("--control-file")
            .arg(&control_file)
            .arg("--token")
            .arg(&token)
            .arg("--empty-shutdown-delay-seconds")
            .arg(DEFAULT_EMPTY_SHUTDOWN_DELAY_SECONDS.to_string())
            .arg("--detached-session-shutdown-delay-seconds")
            .arg(DEFAULT_DETACHED_SESSION_SHUTDOWN_DELAY_SECONDS.to_string())
            .arg("--scrollback-bytes")
            .arg(DEFAULT_SCROLLBACK_BYTES.to_string())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if persistent {
            command.arg("--persistent");
        }
        let mut child = match command
            .spawn()
            .context("failed to start alera runtime-host")
        {
            Ok(child) => child,
            Err(error) => {
                startup_event(
                    runtime_dir,
                    "ERROR",
                    "client-spawn-failed",
                    &format!("{error:#}"),
                );
                return Err(error);
            }
        };
        let child_pid = child.id();
        startup_event(
            runtime_dir,
            "INFO",
            "client-spawned",
            &format!("spawned host supervisor PID {child_pid:?}"),
        );
        let mut child_exit = None;
        let mut last_failure = None;
        let started = Instant::now();
        loop {
            // Nobody is left to wait for once our Host ended without a winner.
            let limit = if child_exit.is_some()
                && !matches!(runtime_owner::live_owner_identity(runtime_dir), Ok(Some(_)))
            {
                STARTUP_TIMEOUT
            } else {
                LIVE_STARTUP_TIMEOUT
            };
            if started.elapsed() >= limit {
                break;
            }
            match Self::connect_classified(runtime_dir, required_capability, false).await {
                Ok(client) => return Ok(client),
                Err(error @ HostConnectFailure::Incompatible { .. }) => return Err(error.into()),
                Err(HostConnectFailure::NotRunning) => {}
                // It is there, but still opens its databases.
                Err(error) => last_failure = Some(error),
            }
            if child_exit.is_none() {
                if let Some(status) = child
                    .try_wait()
                    .context("failed to poll alera runtime-host startup")?
                {
                    startup_event(
                        runtime_dir,
                        "WARN",
                        "client-child-exited",
                        &format!("host supervisor PID {child_pid:?} exited: {status}"),
                    );
                    child_exit = Some(status);
                }
            }
            // A concurrent client may have won ownership. Give that host
            // time to publish its control file even if our child exited.
            sleep(Duration::from_millis(100)).await;
        }
        let detail = child_exit
            .map(|status| format!("; spawned host supervisor exited: {status}"))
            .or_else(|| last_failure.map(|error| format!("; {error}")))
            .unwrap_or_default();
        let message = format!(
            "timed out waiting for alera runtime-host to start{detail}; see {}",
            runtime_dir.join("logs/startup.log").display()
        );
        startup_event(runtime_dir, "ERROR", "client-start-timeout", &message);
        Err(anyhow!(message))
    }

    /// Another app owns the runtime and may still be starting its Host. Wait
    /// for that one, because a second must never run.
    async fn join_live_owner(
        runtime_dir: &Path,
        required_capability: Option<&str>,
        refusal: anyhow::Error,
    ) -> Result<Self> {
        let deadline = Instant::now() + LIVE_STARTUP_TIMEOUT;
        while Instant::now() < deadline {
            // Only an owner that is alive, and that we can talk to, will answer.
            let Ok(Some(owner)) = runtime_owner::live_owner_identity(runtime_dir) else {
                break;
            };
            if Self::published_incompatible_control(runtime_dir, owner.pid).await {
                break;
            }
            match Self::connect_classified(runtime_dir, required_capability, false).await {
                Ok(client) => return Ok(client),
                Err(error @ HostConnectFailure::Incompatible { .. }) => return Err(error.into()),
                Err(_) => sleep(Duration::from_millis(100)).await,
            }
        }
        Err(refusal)
    }

    async fn published_incompatible_control(runtime_dir: &Path, owner_pid: u32) -> bool {
        for name in [CONTROL_FILE_NAME, RUNTIME_CONTROL_FILE_NAME] {
            let Ok(contents) = tokio::fs::read_to_string(runtime_dir.join(name)).await else {
                continue;
            };
            let Ok(control) = serde_json::from_str::<RuntimeHostControl>(&contents) else {
                continue;
            };
            if control.pid == Some(owner_pid) && !control.is_usable(None) {
                return true;
            }
        }
        false
    }

    async fn connect_control_file_classified(
        runtime_dir: &Path,
        control_path: &Path,
        required_capability: Option<&str>,
        native_ui_app: bool,
    ) -> std::result::Result<Self, HostConnectFailure> {
        let started = Instant::now();
        let contents = match tokio::fs::read_to_string(control_path).await {
            Ok(contents) => contents,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err(HostConnectFailure::NotRunning);
            }
            Err(error) => {
                return Err(HostConnectFailure::Failed {
                    stage: "control_read",
                    elapsed_ms: started.elapsed().as_millis() as u64,
                    reason: format!("{:?}", error.kind()),
                });
            }
        };
        let control: RuntimeHostControl = match serde_json::from_str(&contents) {
            Ok(control) => control,
            Err(_) => return Err(HostConnectFailure::NotRunning),
        };
        if !control.is_protocol_compatible() {
            return Err(HostConnectFailure::NotRunning);
        }
        if required_capability.is_none() && !control.is_usable(None) {
            return Err(HostConnectFailure::NotRunning);
        }

        let client = Self::connect_control_classified(runtime_dir, &control, native_ui_app).await?;
        if !control.is_usable(required_capability) {
            let required = required_capability.unwrap_or("requested");
            return Err(HostConnectFailure::Incompatible {
                reason: format!(
                    "A live Alera runtime host does not support {required}. Restart Alera and retry."
                ),
            });
        }

        Ok(client)
    }

    async fn connect_control_classified(
        runtime_dir: &Path,
        control: &RuntimeHostControl,
        native_ui_app: bool,
    ) -> std::result::Result<Self, HostConnectFailure> {
        Self::connect_control_classified_with_timeouts(
            runtime_dir,
            control,
            native_ui_app,
            CONNECT_TIMEOUT,
            REQUEST_TIMEOUT,
        )
        .await
    }

    async fn connect_control_classified_with_timeouts(
        runtime_dir: &Path,
        control: &RuntimeHostControl,
        native_ui_app: bool,
        connect_timeout: Duration,
        hello_timeout: Duration,
    ) -> std::result::Result<Self, HostConnectFailure> {
        let address = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), control.port);
        let connect_started = Instant::now();
        // Windows takes two seconds to refuse a port nobody listens on, which
        // looks like a busy Host and is paid again by every request.
        if cfg!(windows)
            && control
                .pid
                .is_some_and(|pid| runtime_owner::publisher_is_gone(runtime_dir, pid))
        {
            return Err(HostConnectFailure::NotRunning);
        }
        // A program that got the port of a dead Host does not answer either.
        let unanswered = |stage, elapsed_ms| {
            let gone = control
                .pid
                .is_some_and(|pid| runtime_owner::publisher_is_gone(runtime_dir, pid))
                || runtime_owner::has_no_live_owner(runtime_dir);
            if gone {
                HostConnectFailure::NotRunning
            } else {
                HostConnectFailure::Busy { stage, elapsed_ms }
            }
        };
        let stream = match timeout(connect_timeout, TcpStream::connect(address)).await {
            Ok(Ok(stream)) => stream,
            Err(_) => {
                return Err(unanswered(
                    "connect",
                    connect_started.elapsed().as_millis() as u64,
                ));
            }
            Ok(Err(error)) if error.kind() == std::io::ErrorKind::ConnectionRefused => {
                return Err(HostConnectFailure::NotRunning);
            }
            Ok(Err(error)) => {
                let elapsed_ms = connect_started.elapsed().as_millis() as u64;
                if runtime_owner::ensure_no_live_owner(runtime_dir).is_err() {
                    return Err(HostConnectFailure::Busy {
                        stage: "connect",
                        elapsed_ms,
                    });
                }
                return Err(HostConnectFailure::Failed {
                    stage: "connect",
                    elapsed_ms,
                    reason: format!("{:?}", error.kind()),
                });
            }
        };
        let _ = stream.set_nodelay(true);
        let (read_half, write_half) = stream.into_split();
        let mut client = RuntimeHostRpcClient {
            reader: BufReader::new(read_half).lines(),
            writer: write_half,
            next_request_id: 1,
            pending_ui_events: VecDeque::new(),
            removal_progress: None,
        };
        let mut hello = control_hello_payload(control);
        if native_ui_app {
            hello["clientKind"] = json!("app");
        }
        let hello_started = Instant::now();
        match timeout(hello_timeout, client.request_value("hello", &hello)).await {
            Ok(Ok(_)) => Ok(client),
            Err(_) => Err(unanswered(
                "hello",
                hello_started.elapsed().as_millis() as u64,
            )),
            Ok(Err(error)) => {
                let elapsed_ms = hello_started.elapsed().as_millis() as u64;
                // Only treat a dropped/aborted hello socket as busy when a live
                // owner exists. Explicit Host rejections (e.g. wrong token) keep
                // their non-busy classification.
                let dropped = error
                    .to_string()
                    .contains("runtime host closed the connection")
                    || error.downcast_ref::<std::io::Error>().is_some();
                if dropped && runtime_owner::ensure_no_live_owner(runtime_dir).is_err() {
                    Err(HostConnectFailure::Busy {
                        stage: "hello",
                        elapsed_ms,
                    })
                } else {
                    Err(HostConnectFailure::NotRunning)
                }
            }
        }
    }

    pub(crate) async fn request<T, P>(&mut self, request_type: &str, payload: &P) -> Result<T>
    where
        T: DeserializeOwned,
        P: Serialize + ?Sized,
    {
        let value = self.request_value(request_type, payload).await?;
        serde_json::from_value(value)
            .with_context(|| format!("runtime host response for {request_type} was invalid"))
    }

    /// Like `request_value` but bounded by a client-side deadline. Used by
    /// wait-capable orchestration verbs so a vanished host cannot hang the
    /// CLI past the server-side wait timeout.
    /// Whether the Host ended. Call it only between requests: a line that
    /// arrived by itself meanwhile is dropped.
    pub(crate) async fn is_closed(&mut self) -> bool {
        match timeout(Duration::ZERO, self.reader.next_line()).await {
            Err(_) | Ok(Ok(Some(_))) => false,
            Ok(Ok(None) | Err(_)) => true,
        }
    }

    pub(crate) async fn request_value_with_deadline<P>(
        &mut self,
        request_type: &str,
        payload: &P,
        deadline_ms: u64,
    ) -> Result<Value>
    where
        P: Serialize + ?Sized,
    {
        match timeout(
            Duration::from_millis(deadline_ms),
            self.request_value(request_type, payload),
        )
        .await
        {
            Ok(result) => result,
            Err(_) => Err(anyhow!(
                "runtime host did not answer {request_type} within {deadline_ms}ms"
            )),
        }
    }

    /// Told each step the Host reports while it removes a workspace.
    pub(crate) fn on_removal_progress(&mut self, report: fn(&str)) {
        self.removal_progress = Some(report);
    }

    pub(crate) async fn request_value<P>(
        &mut self,
        request_type: &str,
        payload: &P,
    ) -> Result<Value>
    where
        P: Serialize + ?Sized,
    {
        let id = self.next_request_id;
        self.next_request_id += 1;
        let mut line = serde_json::to_vec(&json!({
            "id": id,
            "type": request_type,
            "payload": payload,
        }))?;
        line.push(b'\n');
        self.writer.write_all(&line).await?;
        self.writer.flush().await?;

        loop {
            let Some(line) = self.reader.next_line().await? else {
                return Err(anyhow!("runtime host closed the connection"));
            };
            let frame: RuntimeHostFrame = serde_json::from_str(&line)?;
            if frame.event.as_deref() == Some("mcpUiCommand") {
                if self.pending_ui_events.len() < MAX_PENDING_UI_EVENTS {
                    self.pending_ui_events
                        .push_back(frame.payload.unwrap_or(Value::Null));
                }
                continue;
            }
            if frame.event.as_deref() == Some("workspaceRemovalProgress") {
                let step = frame
                    .payload
                    .as_ref()
                    .and_then(|payload| payload["step"].as_str());
                if let (Some(report), Some(step)) = (self.removal_progress, step) {
                    report(step);
                }
                continue;
            }
            if frame.event.is_some() {
                continue;
            }
            if frame.id != Some(id) {
                continue;
            }
            if frame.ok == Some(true) {
                return Ok(frame.payload.unwrap_or(Value::Null));
            }
            let details = frame.error_details;
            return Err(HostRefusal {
                reason: frame
                    .error
                    .unwrap_or_else(|| "runtime host request failed".to_string()),
                conflict: frame
                    .error_code
                    .map(|code| json!({ "code": code, "details": details })),
            }
            .into());
        }
    }

    /// Receive one Host-pushed, request-specific MCP UI command on this
    /// authenticated local App connection. Ordinary responses aren't events.
    pub(crate) async fn next_native_ui_command(&mut self) -> Result<Option<Value>> {
        if let Some(event) = self.pending_ui_events.pop_front() {
            return Ok(Some(event));
        }
        loop {
            let Some(line) = self.reader.next_line().await? else {
                return Ok(None);
            };
            let frame: RuntimeHostFrame = serde_json::from_str(&line)?;
            if frame.event.as_deref() == Some("mcpUiCommand") {
                return Ok(Some(frame.payload.unwrap_or(Value::Null)));
            }
        }
    }
}

/// The Host answered, and said no. Every other error means that nobody knows
/// what became of the request.
#[derive(Debug)]
pub(crate) struct HostRefusal {
    pub(crate) reason: String,
    /// The code and details of a refusal that the client can act on.
    pub(crate) conflict: Option<Value>,
}

impl std::fmt::Display for HostRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.reason)
    }
}

impl std::error::Error for HostRefusal {}

impl RuntimeHostControl {
    fn is_protocol_compatible(&self) -> bool {
        self.protocol_version == PROTOCOL_VERSION && !self.token.is_empty()
    }

    fn is_usable(&self, required_capability: Option<&str>) -> bool {
        self.is_protocol_compatible()
            && self
                .runtime_capabilities
                .iter()
                .any(|capability| capability == RUNTIME_HOST_CAPABILITY)
            && self
                .runtime_capabilities
                .iter()
                .any(|capability| capability == RUNTIME_HOST_BOOTSTRAP_CAPABILITY)
            && self
                .runtime_capabilities
                .iter()
                .any(|capability| capability == RUNTIME_HOST_MANAGED_WORKSPACE_CAPABILITY)
            && match required_capability {
                None => true,
                Some(required) => self
                    .runtime_capabilities
                    .iter()
                    .any(|capability| capability == required),
            }
    }
}

fn control_hello_payload(control: &RuntimeHostControl) -> Value {
    json!({
        "protocolVersion": PROTOCOL_VERSION,
        "token": control.token,
        "clientKind": "cli",
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal_host::protocol::{
        RUNTIME_HOST_ORCHESTRATION_CAPABILITY,
        RUNTIME_HOST_ORCHESTRATION_TERMINAL_INSPECTION_CAPABILITY,
    };

    /// Explicitly invoked against an isolated freshly started Host. This
    /// exercises the real authenticated RPC path used by both desktops, not
    /// just the RuntimeStore unit tests. Never targets a user's live Host.
    #[tokio::test]
    #[ignore = "requires ALERA_ISOLATED_QUOTA_PIN_TEST_DIR and a separate test-only Host"]
    async fn isolated_host_quota_pin_roundtrip_via_two_authenticated_clients() {
        let dir = std::path::PathBuf::from(
            std::env::var_os("ALERA_ISOLATED_QUOTA_PIN_TEST_DIR")
                .expect("isolated test Host path is required"),
        );
        assert_eq!(
            dir.file_name().and_then(|name| name.to_str()),
            Some("isolated-host"),
            "refuse to run against any real Runtime Host directory"
        );
        assert!(
            dir.components()
                .any(|part| part.as_os_str() == ".quota-refresh-live-test"),
            "only the dedicated worktree-local test Runtime directory is allowed"
        );
        let mut classic = RuntimeHostRpcClient::connect(&dir)
            .await
            .unwrap()
            .expect("isolated Host must already be running");
        let empty = classic
            .request_value_with_deadline("desktopSettings.get", &json!({}), 15_000)
            .await
            .unwrap();
        let path = "agents.quotaUnpinnedKeys";
        assert_eq!(empty["values"][path], json!([]));
        assert_eq!(empty["present"][path], false);

        let original = json!(["claude:default", "agy", "codex:work"]);
        let seeded = classic
            .request_value_with_deadline(
                "desktopSettings.seedLocal",
                &json!({"values": {"agents.quotaUnpinnedKeys": original}}),
                15_000,
            )
            .await
            .unwrap();
        assert_eq!(seeded["values"][path], original);
        assert_eq!(seeded["present"][path], true);

        let mut gpui = RuntimeHostRpcClient::connect(&dir)
            .await
            .unwrap()
            .expect("second authenticated client must attach to existing test Host");
        let read = gpui
            .request_value_with_deadline("desktopSettings.get", &json!({}), 15_000)
            .await
            .unwrap();
        assert_eq!(read["values"][path], original);
        let attempted_late_seed = gpui
            .request_value_with_deadline(
                "desktopSettings.seedLocal",
                &json!({"values": {"agents.quotaUnpinnedKeys": ["grok"]}}),
                15_000,
            )
            .await
            .unwrap();
        assert_eq!(attempted_late_seed["values"][path], original);

        let updated = json!(["claude:default", "codex:work"]);
        let changed = gpui
            .request_value_with_deadline(
                "desktopSettings.compareAndSetBatch",
                &json!({"changes": [{
                    "path": path, "expectedValue": original, "value": updated
                }]}),
                15_000,
            )
            .await
            .unwrap();
        assert_eq!(changed["values"][path], updated);

        let read_back = classic
            .request_value_with_deadline("desktopSettings.get", &json!({}), 15_000)
            .await
            .unwrap();
        assert_eq!(read_back["values"][path], updated);
        assert!(
            classic
                .request_value_with_deadline(
                    "desktopSettings.compareAndSetBatch",
                    &json!({"changes": [{
                        "path": path, "expectedValue": original, "value": []
                    }]}),
                    15_000,
                )
                .await
                .is_err(),
            "a stale Classic view must not overwrite GPUI's newer pins"
        );
        assert!(
            gpui.request_value_with_deadline(
                "desktopSettings.compareAndSetBatch",
                &json!({"changes": [{
                    "path": path, "expectedValue": updated, "value": ["unsupported"]
                }]}),
                15_000,
            )
            .await
            .is_err(),
            "invalid pin keys must be rejected by the Host"
        );
        let final_state = gpui
            .request_value_with_deadline("desktopSettings.get", &json!({}), 15_000)
            .await
            .unwrap();
        assert_eq!(final_state["values"][path], updated);
        assert_eq!(final_state["values"]["editor.twoRowTabs"], false);
    }

    fn control(capabilities: &[&str]) -> RuntimeHostControl {
        RuntimeHostControl {
            protocol_version: PROTOCOL_VERSION,
            port: 1234,
            pid: None,
            token: "token".to_string(),
            runtime_capabilities: capabilities.iter().map(|value| value.to_string()).collect(),
        }
    }

    #[test]
    fn required_capability_must_be_advertised() {
        let base = [
            RUNTIME_HOST_CAPABILITY,
            RUNTIME_HOST_BOOTSTRAP_CAPABILITY,
            RUNTIME_HOST_MANAGED_WORKSPACE_CAPABILITY,
        ];
        assert!(control(&base).is_usable(None));
        assert!(!control(&base).is_usable(Some(RUNTIME_HOST_ORCHESTRATION_CAPABILITY)));
        assert!(!control(&base).is_usable(Some(RUNTIME_HOST_MOBILE_CAPABILITY)));

        let with_orchestration = [
            RUNTIME_HOST_CAPABILITY,
            RUNTIME_HOST_BOOTSTRAP_CAPABILITY,
            RUNTIME_HOST_MANAGED_WORKSPACE_CAPABILITY,
            RUNTIME_HOST_ORCHESTRATION_CAPABILITY,
        ];
        assert!(control(&with_orchestration).is_usable(Some(RUNTIME_HOST_ORCHESTRATION_CAPABILITY)));
        assert!(!control(&with_orchestration).is_usable(Some(
            RUNTIME_HOST_ORCHESTRATION_TERMINAL_INSPECTION_CAPABILITY
        )));

        let with_terminal_inspection = [
            RUNTIME_HOST_CAPABILITY,
            RUNTIME_HOST_BOOTSTRAP_CAPABILITY,
            RUNTIME_HOST_MANAGED_WORKSPACE_CAPABILITY,
            RUNTIME_HOST_ORCHESTRATION_TERMINAL_INSPECTION_CAPABILITY,
        ];
        assert!(control(&with_terminal_inspection).is_usable(Some(
            RUNTIME_HOST_ORCHESTRATION_TERMINAL_INSPECTION_CAPABILITY
        )));

        let with_mobile = [
            RUNTIME_HOST_CAPABILITY,
            RUNTIME_HOST_BOOTSTRAP_CAPABILITY,
            RUNTIME_HOST_MANAGED_WORKSPACE_CAPABILITY,
            RUNTIME_HOST_MOBILE_CAPABILITY,
        ];
        assert!(control(&with_mobile).is_usable(Some(RUNTIME_HOST_MOBILE_CAPABILITY)));
    }

    #[test]
    fn cli_hello_identifies_the_cli_client() {
        let payload = control_hello_payload(&control(&[
            RUNTIME_HOST_CAPABILITY,
            RUNTIME_HOST_BOOTSTRAP_CAPABILITY,
            RUNTIME_HOST_MANAGED_WORKSPACE_CAPABILITY,
        ]));

        assert_eq!(payload["clientKind"], json!("cli"));
        assert!(payload.get("supportedTabKinds").is_none());
    }

    #[test]
    fn native_app_role_is_explicit_and_default_cli_role_remains_unchanged() {
        let control = control(&[
            RUNTIME_HOST_CAPABILITY,
            RUNTIME_HOST_BOOTSTRAP_CAPABILITY,
            RUNTIME_HOST_MANAGED_WORKSPACE_CAPABILITY,
        ]);
        let normal = control_hello_payload(&control);
        assert_eq!(normal["clientKind"], "cli");
        let mut native = control_hello_payload(&control);
        native["clientKind"] = json!("app");
        assert_eq!(native["clientKind"], "app");
        assert_eq!(normal["clientKind"], "cli");
    }

    #[tokio::test]
    async fn live_host_missing_required_capability_requires_restart() {
        let (port, server) = start_hello_server().await;
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join(CONTROL_FILE_NAME),
            serde_json::to_string(&json!({
                "protocolVersion": PROTOCOL_VERSION,
                "port": port,
                "token": "token",
                "runtimeCapabilities": [
                    RUNTIME_HOST_CAPABILITY,
                    RUNTIME_HOST_BOOTSTRAP_CAPABILITY,
                    RUNTIME_HOST_MANAGED_WORKSPACE_CAPABILITY,
                ],
            }))
            .unwrap(),
        )
        .unwrap();

        let error = match RuntimeHostRpcClient::connect_with_required_capability(
            dir.path(),
            RUNTIME_HOST_ORCHESTRATION_CAPABILITY,
        )
        .await
        {
            Ok(_) => panic!("expected a restart-required capability error"),
            Err(error) => error,
        };

        assert!(error.to_string().contains("Restart Alera"));
        server.await.unwrap();
    }

    #[tokio::test]
    async fn live_host_missing_baseline_capability_requires_restart_for_orchestration() {
        let (port, server) = start_hello_server().await;
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join(CONTROL_FILE_NAME),
            serde_json::to_string(&json!({
                "protocolVersion": PROTOCOL_VERSION,
                "port": port,
                "token": "token",
                "runtimeCapabilities": [
                    RUNTIME_HOST_CAPABILITY,
                    RUNTIME_HOST_ORCHESTRATION_CAPABILITY,
                ],
            }))
            .unwrap(),
        )
        .unwrap();

        let error = match RuntimeHostRpcClient::connect_with_required_capability(
            dir.path(),
            RUNTIME_HOST_ORCHESTRATION_CAPABILITY,
        )
        .await
        {
            Ok(_) => panic!("expected a restart-required capability error"),
            Err(error) => error,
        };

        assert!(error.to_string().contains("Restart Alera"));
        server.await.unwrap();
    }

    #[tokio::test]
    async fn connect_classified_returns_not_running_on_connection_refused() {
        let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let dir = tempfile::tempdir().unwrap();
        let ctrl = RuntimeHostControl {
            protocol_version: PROTOCOL_VERSION,
            port,
            pid: None,
            token: "token".to_owned(),
            runtime_capabilities: vec![RUNTIME_HOST_CAPABILITY.to_owned()],
        };
        let failure = match RuntimeHostRpcClient::connect_control_classified_with_timeouts(
            dir.path(),
            &ctrl,
            false,
            Duration::from_secs(5),
            Duration::from_secs(5),
        )
        .await
        {
            Ok(_) => panic!("expected not_running"),
            Err(failure) => failure,
        };
        assert!(failure.is_not_running());
        assert_eq!(failure.error_kind(), "not_running");
    }

    #[tokio::test]
    async fn connect_classified_returns_busy_on_hello_timeout() {
        let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            let (_socket, _) = listener.accept().await.unwrap();
            tokio::time::sleep(Duration::from_millis(250)).await;
        });
        let dir = tempfile::tempdir().unwrap();
        let ctrl = RuntimeHostControl {
            protocol_version: PROTOCOL_VERSION,
            port,
            pid: None,
            token: "token".to_owned(),
            runtime_capabilities: vec![RUNTIME_HOST_CAPABILITY.to_owned()],
        };
        let failure = match RuntimeHostRpcClient::connect_control_classified_with_timeouts(
            dir.path(),
            &ctrl,
            false,
            Duration::from_millis(500),
            Duration::from_millis(60),
        )
        .await
        {
            Ok(_) => panic!("expected busy"),
            Err(failure) => failure,
        };
        assert!(failure.is_busy());
        assert_eq!(failure.error_kind(), "timeout");
        assert!(failure.elapsed_ms() >= 40);
        server.await.unwrap();
    }

    #[tokio::test]
    async fn connect_classified_does_not_treat_explicit_hello_rejection_as_busy() {
        let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            let (socket, _) = listener.accept().await.unwrap();
            let (read_half, mut write_half) = socket.into_split();
            let mut lines = BufReader::new(read_half).lines();
            let line = lines.next_line().await.unwrap().unwrap();
            let request: Value = serde_json::from_str(&line).unwrap();
            let response = json!({
                "id": request["id"],
                "ok": false,
                "error": "invalid token",
            });
            let mut bytes = serde_json::to_vec(&response).unwrap();
            bytes.push(b'\n');
            write_half.write_all(&bytes).await.unwrap();
        });
        let dir = tempfile::tempdir().unwrap();
        let ctrl = RuntimeHostControl {
            protocol_version: PROTOCOL_VERSION,
            port,
            pid: None,
            token: "wrong-token".to_owned(),
            runtime_capabilities: vec![RUNTIME_HOST_CAPABILITY.to_owned()],
        };
        let failure = match RuntimeHostRpcClient::connect_control_classified_with_timeouts(
            dir.path(),
            &ctrl,
            false,
            Duration::from_secs(5),
            Duration::from_secs(5),
        )
        .await
        {
            Ok(_) => panic!("expected rejection"),
            Err(failure) => failure,
        };
        assert!(!failure.is_busy());
        assert!(failure.is_not_running());
        server.await.unwrap();
    }

    async fn start_hello_server() -> (u16, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            let (socket, _) = listener.accept().await.unwrap();
            let (read_half, mut write_half) = socket.into_split();
            let mut lines = BufReader::new(read_half).lines();
            let line = lines.next_line().await.unwrap().unwrap();
            let request: Value = serde_json::from_str(&line).unwrap();
            let response = json!({
                "id": request["id"],
                "ok": true,
                "payload": {},
            });
            let mut bytes = serde_json::to_vec(&response).unwrap();
            bytes.push(b'\n');
            write_half.write_all(&bytes).await.unwrap();
        });
        (port, server)
    }
}
