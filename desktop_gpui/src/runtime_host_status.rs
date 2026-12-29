//! Local Runtime Host facts and lifecycle behind the status-bar Runtime chip.
//!
//! Mirrors Classic's `RuntimeHostStatusSnapshot` and
//! `RuntimeHostLifecycleService`: reading status never starts a Host, while
//! Start, Stop and Update run only after an explicit click.

use crate::runtime_bridge::{wait_with_timeout, RuntimeCliBridge};
use alera_core::child_process::windowless_command;
use serde_json::Value;
use std::cmp::Ordering;
use std::ffi::OsString;
use std::io::{self, Read};
use std::process::Stdio;
use std::thread;
use std::time::{Duration, Instant};

const VERSION_TIMEOUT: Duration = Duration::from_secs(5);
/// How long the Host of another app may take until it answers.
const JOIN_TIMEOUT: Duration = Duration::from_secs(15);
const STOP_TIMEOUT: Duration = Duration::from_secs(15);
/// Classic waits the same time for the old Host to disappear.
const STOP_SETTLE_TIMEOUT: Duration = Duration::from_secs(8);
const MAX_OUTPUT_BYTES: u64 = 64 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BundledSidecar {
    pub version: String,
    pub commit: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RuntimeHostSnapshot {
    pub running: bool,
    pub bundled: BundledSidecar,
    pub host_version: Option<String>,
    pub host_commit: Option<String>,
    pub persistent: bool,
    pub active_sessions: u64,
    pub active_agents: u64,
    pub error: Option<String>,
}

/// Semantic color of the chip; the UI maps it to Classic's palette.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuntimeHostTone {
    Success,
    Warning,
    Error,
    Muted,
    Faint,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RuntimeHostStop {
    Stopped,
    /// Live work blocked a soft stop. Forcing it needs a confirmation.
    Busy(String),
}

impl RuntimeHostSnapshot {
    pub fn has_build_mismatch(&self) -> bool {
        let Some(running) = self.running_version() else {
            return false;
        };
        compare_versions(&self.bundled.version, running) == Ordering::Equal
            && matches!(
                (known_commit(self.bundled.commit.as_deref()), known_commit(self.host_commit.as_deref())),
                (Some(bundled), Some(host)) if bundled != host
            )
    }

    pub fn update_available(&self) -> bool {
        self.running_version().is_some_and(|running| {
            compare_versions(&self.bundled.version, running) == Ordering::Greater
        }) || self.has_build_mismatch()
    }

    /// Stopping now would end sessions or agents.
    pub fn has_live_work(&self) -> bool {
        self.active_sessions > 0 || self.active_agents > 0
    }

    fn running_version(&self) -> Option<&str> {
        self.host_version
            .as_deref()
            .filter(|version| self.running && !version.is_empty())
    }
}

/// Whether the app still owes the user a Host. It is asked for once, when the
/// app starts. A Host that stops later, or was stopped by the user, stays so.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HostStartup {
    #[default]
    Settled,
    Wanted,
}

impl HostStartup {
    /// True when the Host has to be started now. An unclear status, such as a
    /// slow answer, is no proof that there is none. While the user quits, none
    /// is started either, because the quit may be what stopped it.
    pub fn take(&mut self, snapshot: &RuntimeHostSnapshot, quitting: bool) -> bool {
        if quitting || (snapshot.error.is_some() && !snapshot.running) {
            return false;
        }
        std::mem::take(self) == Self::Wanted && !snapshot.running
    }

    /// The app still waits for a clear answer, so it asks again soon.
    pub fn waits(self) -> bool {
        self == Self::Wanted
    }
}

pub fn chip_label(snapshot: Option<&RuntimeHostSnapshot>) -> String {
    let Some(snapshot) = snapshot else {
        return "Runtime".into();
    };
    if snapshot.error.is_some() && !snapshot.running {
        return "Runtime error".into();
    }
    if snapshot.update_available() {
        return "Update available".into();
    }
    if !snapshot.running {
        return "Runtime stopped".into();
    }
    match snapshot.host_version.as_deref().map(str::trim) {
        Some(version) if !version.is_empty() => format!("Runtime {}", version_label(Some(version))),
        _ => "Runtime running".into(),
    }
}

pub fn chip_tone(snapshot: Option<&RuntimeHostSnapshot>) -> RuntimeHostTone {
    match snapshot {
        None => RuntimeHostTone::Muted,
        Some(value) if value.error.is_some() && !value.running => RuntimeHostTone::Error,
        Some(value) if value.update_available() => RuntimeHostTone::Warning,
        Some(value) if value.running => RuntimeHostTone::Success,
        Some(_) => RuntimeHostTone::Faint,
    }
}

/// `v1.2.3`, keeping an existing prefix.
pub fn version_label(version: Option<&str>) -> String {
    let value = version.unwrap_or_default().trim();
    if value.is_empty() {
        "-".into()
    } else if value.starts_with(['v', 'V']) {
        value.into()
    } else {
        format!("v{value}")
    }
}

pub fn build_label(commit: Option<&str>) -> String {
    let value = commit.unwrap_or_default().trim();
    if value.is_empty() {
        "-".into()
    } else {
        value.chars().take(7).collect()
    }
}

fn known_commit(commit: Option<&str>) -> Option<&str> {
    commit
        .map(str::trim)
        .filter(|value| !value.is_empty() && !value.eq_ignore_ascii_case("unknown"))
}

/// Compare semver cores like Classic: pre-release and build metadata do not
/// order, and an unparseable version sorts below every parseable one.
fn compare_versions(left: &str, right: &str) -> Ordering {
    match (semver_core(left), semver_core(right)) {
        (None, None) => left.cmp(right),
        (left, right) => left.cmp(&right),
    }
}

fn semver_core(value: &str) -> Option<[u64; 3]> {
    let core = value.trim().split(['-', '+']).next()?;
    let parts = core.split('.').collect::<Vec<_>>();
    if parts.len() > 3 {
        return None;
    }
    let mut numbers = [0; 3];
    for (slot, part) in numbers.iter_mut().zip(parts) {
        *slot = part.parse().ok()?;
    }
    Some(numbers)
}

fn parse_host_status(bytes: &[u8], bundled: BundledSidecar) -> io::Result<RuntimeHostSnapshot> {
    let payload: Value = serde_json::from_slice(bytes)?;
    let running = payload["running"].as_bool().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "CLI status response is missing running boolean",
        )
    })?;
    let host = &payload["host"];
    let text = |key: &str| host[key].as_str().map(str::to_owned);
    Ok(RuntimeHostSnapshot {
        running,
        bundled,
        host_version: text("runtimeHostVersion"),
        host_commit: text("runtimeHostCommit"),
        persistent: host["persistent"] == true,
        active_sessions: host["activeSessions"].as_u64().unwrap_or(0),
        active_agents: host["activeAgents"].as_u64().unwrap_or(0),
        error: None,
    })
}

fn parse_bundled(bytes: &[u8]) -> io::Result<BundledSidecar> {
    let payload: Value = serde_json::from_slice(bytes)?;
    let version = payload["cliVersion"]
        .as_str()
        .filter(|version| !version.is_empty())
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "CLI version response is missing cliVersion",
            )
        })?;
    Ok(BundledSidecar {
        version: version.into(),
        commit: payload["cliCommit"].as_str().map(str::to_owned),
    })
}

/// The Host refuses a soft stop with this exact, complete sentence.
fn busy_reason(stderr: &str) -> Option<String> {
    stderr.lines().find_map(|line| {
        line.trim()
            .strip_suffix(" Retry with --force to stop it.")
            .filter(|reason| reason.starts_with("Runtime host has "))
            .map(str::to_owned)
    })
}

/// Preserve a previously running snapshot across a single timeout so transient
/// CPU spikes do not flip the status chip to "Runtime error" or "Runtime stopped".
pub fn apply_status_refresh_outcome(
    previous: Option<&RuntimeHostSnapshot>,
    bundled: BundledSidecar,
    result: io::Result<RuntimeHostSnapshot>,
) -> (RuntimeHostSnapshot, Option<&'static str>) {
    match result {
        Ok(snapshot) => (snapshot, None),
        Err(error) => {
            let kind = crate::native_rpc_client::classify_io_error_kind(&error);
            if error.kind() == io::ErrorKind::TimedOut {
                if let Some(prev) = previous.filter(|snapshot| snapshot.running) {
                    return (prev.clone(), Some(kind));
                }
            }
            (
                RuntimeHostSnapshot {
                    bundled,
                    error: Some(error.to_string()),
                    ..Default::default()
                },
                Some(kind),
            )
        }
    }
}

impl RuntimeCliBridge {
    /// Never starts a Host. `bundled` is constant for this process, so callers
    /// pass the previous value back instead of probing the CLI again.
    pub fn runtime_host_snapshot(&self, bundled: Option<BundledSidecar>) -> RuntimeHostSnapshot {
        self.runtime_host_refresh(bundled, None).0
    }

    pub fn runtime_host_refresh(
        &self,
        bundled: Option<BundledSidecar>,
        previous: Option<&RuntimeHostSnapshot>,
    ) -> (RuntimeHostSnapshot, Option<(&'static str, u64)>) {
        let bundled = match bundled.map_or_else(|| self.bundled_sidecar(), Ok) {
            Ok(bundled) => bundled,
            Err(error) => {
                let kind = crate::native_rpc_client::classify_io_error_kind(&error);
                return (
                    RuntimeHostSnapshot {
                        error: Some(error.to_string()),
                        ..Default::default()
                    },
                    Some((kind, 0)),
                );
            }
        };
        let started = Instant::now();
        let parsed = self
            .runtime_status_bytes()
            .and_then(|bytes| parse_host_status(&bytes, bundled.clone()));
        let elapsed_ms = started.elapsed().as_millis() as u64;
        let (snapshot, error_kind) = apply_status_refresh_outcome(previous, bundled, parsed);
        (snapshot, error_kind.map(|kind| (kind, elapsed_ms)))
    }

    pub fn start_runtime_host_explicitly(&self) -> io::Result<()> {
        let Err(error) = self.restore_saved_host_tabs_explicitly() else {
            return Ok(());
        };
        // Another app may start one at the same moment. It holds the lock
        // before it answers, and only the first of them gets it.
        if !error.to_string().contains("ownership lock is held") {
            return Err(error);
        }
        let deadline = Instant::now() + JOIN_TIMEOUT;
        while Instant::now() < deadline {
            thread::sleep(Duration::from_millis(200));
            if self.runtime_host_snapshot(None).running {
                return Ok(());
            }
        }
        Err(error)
    }

    /// The reply may be lost while the Host tears its sessions down, so the
    /// outcome is decided by whether the Host is gone, not by the CLI's exit.
    pub fn stop_runtime_host(&self, force: bool) -> io::Result<RuntimeHostStop> {
        let mut args = vec!["runtime", "--json", "--runtime-dir"]
            .into_iter()
            .map(OsString::from)
            .collect::<Vec<_>>();
        args.push(self.agent_cli_paths().1.as_os_str().to_owned());
        args.push("stop".into());
        if force {
            args.push("--force".into());
        }
        let refused = match self.run_host_command(&args, STOP_TIMEOUT) {
            Ok(_) => None,
            Err(error) => Some(error),
        };
        if let Some(reason) = refused.as_ref().and_then(|error| busy_reason(&error.to_string())) {
            return if force {
                Err(io::Error::other(reason))
            } else {
                Ok(RuntimeHostStop::Busy(reason))
            };
        }
        let deadline = Instant::now() + STOP_SETTLE_TIMEOUT;
        loop {
            let bytes = self.runtime_status_bytes()?;
            if !parse_host_status(&bytes, BundledSidecar::default())?.running {
                return Ok(RuntimeHostStop::Stopped);
            }
            if Instant::now() >= deadline {
                return Err(refused.unwrap_or_else(|| {
                    io::Error::new(
                        io::ErrorKind::TimedOut,
                        "The runtime host did not stop in time.",
                    )
                }));
            }
            thread::sleep(Duration::from_millis(100));
        }
    }

    fn bundled_sidecar(&self) -> io::Result<BundledSidecar> {
        let args = [
            OsString::from("version"),
            OsString::from("--json"),
            OsString::from("--runtime-dir"),
            self.agent_cli_paths().1.as_os_str().to_owned(),
        ];
        parse_bundled(&self.run_host_command(&args, VERSION_TIMEOUT)?)
    }

    fn run_host_command(&self, args: &[OsString], timeout: Duration) -> io::Result<Vec<u8>> {
        fn drain(pipe: impl Read + Send + 'static) -> thread::JoinHandle<Vec<u8>> {
            thread::spawn(move || {
                let mut bytes = Vec::new();
                let _ = pipe.take(MAX_OUTPUT_BYTES).read_to_end(&mut bytes);
                bytes
            })
        }
        let mut child = windowless_command(self.agent_cli_paths().0)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let stdout = child.stdout.take().map(drain);
        let stderr = child.stderr.take().map(drain);
        let status = wait_with_timeout(&mut child, timeout);
        let collect = |pipe: Option<thread::JoinHandle<Vec<u8>>>| {
            pipe.and_then(|reader| reader.join().ok()).unwrap_or_default()
        };
        let (stdout, stderr) = (collect(stdout), collect(stderr));
        let status = status?;
        if status.success() {
            return Ok(stdout);
        }
        let reason = String::from_utf8_lossy(&stderr).trim().chars().take(1024).collect::<String>();
        Err(io::Error::other(if reason.is_empty() {
            format!("Alera CLI returned {status}")
        } else {
            reason
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn running(host: &str, bundled: &str) -> RuntimeHostSnapshot {
        RuntimeHostSnapshot {
            running: true,
            bundled: BundledSidecar { version: bundled.into(), commit: Some("aaaaaaaa1".into()) },
            host_version: Some(host.into()),
            host_commit: Some("aaaaaaaa1".into()),
            ..Default::default()
        }
    }

    #[test]
    fn the_host_is_started_once_and_only_when_there_is_none() {
        let stopped = RuntimeHostSnapshot::default();
        let unclear = RuntimeHostSnapshot { error: Some("x".into()), ..Default::default() };
        let mut startup = HostStartup::Wanted;
        assert!(!startup.take(&unclear, false));
        assert!(startup.waits());
        // The user quits before it was started, then stays after all.
        assert!(!startup.take(&stopped, true));
        assert!(startup.take(&stopped, false));
        assert!(!startup.waits());
        assert!(!startup.take(&stopped, false));
        let mut startup = HostStartup::Wanted;
        assert!(!startup.take(&running("0.91.2", "0.91.2"), false));
        // The user stopped it, or it ended by itself.
        assert!(!startup.take(&stopped, false));
        assert!(!HostStartup::default().take(&stopped, false));
    }

    #[test]
    fn chip_labels_and_tones_match_classic() {
        assert_eq!(chip_label(None), "Runtime");
        assert_eq!(chip_tone(None), RuntimeHostTone::Muted);
        let current = running("0.91.2", "0.91.2");
        assert_eq!(chip_label(Some(&current)), "Runtime v0.91.2");
        assert_eq!(chip_tone(Some(&current)), RuntimeHostTone::Success);
        let old = running("0.91.2", "0.91.10+3");
        assert_eq!(chip_label(Some(&old)), "Update available");
        assert_eq!(chip_tone(Some(&old)), RuntimeHostTone::Warning);
        let stopped = RuntimeHostSnapshot::default();
        assert_eq!(chip_label(Some(&stopped)), "Runtime stopped");
        assert_eq!(chip_tone(Some(&stopped)), RuntimeHostTone::Faint);
        let failed = RuntimeHostSnapshot { error: Some("x".into()), ..Default::default() };
        assert_eq!(chip_label(Some(&failed)), "Runtime error");
        assert_eq!(chip_tone(Some(&failed)), RuntimeHostTone::Error);
        let unversioned = RuntimeHostSnapshot { running: true, ..Default::default() };
        assert_eq!(chip_label(Some(&unversioned)), "Runtime running");
    }

    #[test]
    fn update_needs_a_newer_version_or_a_known_different_build() {
        assert!(!running("0.92.0", "0.91.9").update_available());
        let mut rebuilt = running("0.91.2+8", "0.91.2");
        rebuilt.host_commit = Some("bbbbbbbb2".into());
        assert!(rebuilt.has_build_mismatch() && rebuilt.update_available());
        rebuilt.host_commit = Some("unknown".into());
        assert!(!rebuilt.update_available());
        assert_eq!(compare_versions("dev", "0.0.1"), Ordering::Less);
        assert_eq!(compare_versions("1.2", "1.2.0"), Ordering::Equal);
    }

    #[test]
    fn parses_host_status_and_bundled_version() {
        let bundled = parse_bundled(br#"{"cliVersion":"0.91.2","cliCommit":"abc"}"#).unwrap();
        let value = parse_host_status(
            br#"{"running":true,"host":{"runtimeHostVersion":"0.91.2","runtimeHostCommit":"abc","persistent":true,"activeSessions":4,"activeAgents":2}}"#,
            bundled,
        ).unwrap();
        assert!(value.running && value.persistent && value.has_live_work());
        assert_eq!((value.active_sessions, value.active_agents), (4, 2));
        assert!(!value.update_available());
        assert!(!parse_host_status(br#"{"running":false,"host":null}"#, Default::default()).unwrap().running);
        assert!(parse_host_status(b"{}", Default::default()).is_err());
        assert!(parse_bundled(b"{}").is_err());
    }

    #[test]
    fn only_the_complete_host_refusal_asks_for_force() {
        let refusal = "Runtime host has 2 active agent(s), 3 active terminal session(s), 0 active background job(s), and 0 active push subscription(s). Retry with --force to stop it.";
        assert!(busy_reason(refusal).unwrap().ends_with("push subscription(s)."));
        assert_eq!(busy_reason("connection closed"), None);
        assert_eq!(busy_reason("Retry with --force to stop it."), None);
    }

    #[test]
    fn labels_match_classic() {
        assert_eq!(version_label(Some("1.2.3")), "v1.2.3");
        assert_eq!(version_label(Some("v1.2.3")), "v1.2.3");
        assert_eq!(version_label(None), "-");
        assert_eq!(build_label(Some("0123456789")), "0123456");
        assert_eq!(build_label(None), "-");
    }

    #[test]
    fn timeout_preserves_running_snapshot_while_offline_sets_error() {
        let prev = running("0.91.2", "0.91.2");
        let bundled = prev.bundled.clone();
        let (kept, kind) = apply_status_refresh_outcome(
            Some(&prev),
            bundled.clone(),
            Err(io::Error::new(io::ErrorKind::TimedOut, "busy")),
        );
        assert_eq!(kept, prev);
        assert_eq!(kind, Some("timeout"));

        let (offline, kind) = apply_status_refresh_outcome(
            Some(&prev),
            bundled.clone(),
            Err(io::Error::new(io::ErrorKind::NotConnected, "offline")),
        );
        assert!(!offline.running);
        assert!(offline.error.is_some());
        assert_eq!(kind, Some("not_connected"));

        let (initial_timeout, kind) = apply_status_refresh_outcome(
            None,
            bundled,
            Err(io::Error::new(io::ErrorKind::TimedOut, "busy")),
        );
        assert!(!initial_timeout.running);
        assert!(initial_timeout.error.is_some());
        assert_eq!(kind, Some("timeout"));
    }
}
