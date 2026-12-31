//! Reads the desktop repeats while it is open. They use the connection that
//! stays open. The CLI starts a process for each answer, so it is only for a
//! CLI whose bridge does not know the request, never for a lost connection.
use super::{RuntimeCliBridge, MAX_QUOTA_RESPONSE_BYTES};
use crate::native_rpc_client::{RpcError, RpcErrorKind};
use crate::terminal::{parse_registered_workspaces, workspaces_verb, RegisteredHostWorkspace};
use serde_json::{json, Value};
use std::io::{self, ErrorKind};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How long the last list stands in for a Host that is gone. A Host that is
/// replaced or started again is back well before that.
const GONE_HOST_GRACE: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Outage {
    /// The Host is there, but the connection was lost or it is too busy.
    Reconnecting,
    /// Nothing usable answers: stopped, being replaced or incompatible.
    HostGone,
}

#[derive(Debug)]
pub(super) struct ReadFailure {
    outage: Option<Outage>,
    error: io::Error,
}

impl ReadFailure {
    pub(super) fn into_io(self) -> io::Error {
        self.error
    }
}

impl From<io::Error> for ReadFailure {
    fn from(error: io::Error) -> Self {
        Self {
            outage: None,
            error,
        }
    }
}

impl From<RpcError> for ReadFailure {
    fn from(error: RpcError) -> Self {
        let outage = match error.kind {
            RpcErrorKind::Timeout
            | RpcErrorKind::Disconnected
            | RpcErrorKind::HeartbeatExhausted => Some(Outage::Reconnecting),
            RpcErrorKind::NotRunning | RpcErrorKind::IoError => Some(Outage::HostGone),
            RpcErrorKind::UnsupportedBridge
            | RpcErrorKind::HostError
            | RpcErrorKind::InvalidRequest
            | RpcErrorKind::InvalidResponse
            | RpcErrorKind::ResponseTooLarge => None,
        };
        Self {
            outage,
            error: error.into_io(),
        }
    }
}

/// Use the answer of the open connection in the shape the CLI prints, and ask
/// the CLI only when its bridge is missing or refuses the request as unknown.
pub(super) fn host_or_cli(
    answer: Result<Value, RpcError>,
    cli_shape: impl FnOnce(Value) -> io::Result<Value>,
    cli: impl FnOnce() -> io::Result<Value>,
) -> Result<Value, ReadFailure> {
    match answer {
        Ok(value) => Ok(cli_shape(value)?),
        Err(error)
            if matches!(
                error.kind,
                RpcErrorKind::UnsupportedBridge | RpcErrorKind::InvalidRequest
            ) =>
        {
            Ok(cli()?)
        }
        Err(error) => Err(error.into()),
    }
}

/// `terminal workspaces` wraps the rows of the Host in `items`.
fn workspace_cli_shape(rows: Value) -> io::Result<Value> {
    if !rows.is_array() {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "Host workspace list is malformed",
        ));
    }
    Ok(json!({ "items": rows }))
}

/// `quota snapshot` prints the answer of the Host as it is.
pub(super) fn quota_cli_shape(answer: Value) -> io::Result<Value> {
    if serde_json::to_vec(&answer)?.len() as u64 > MAX_QUOTA_RESPONSE_BYTES {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "Quota response exceeds 512 KiB",
        ));
    }
    Ok(answer)
}

/// The last list the Host gave, shared by all clones of one bridge.
#[derive(Clone, Debug, Default)]
pub(super) struct LastWorkspaces(Arc<Mutex<Option<(Instant, Vec<RegisteredHostWorkspace>)>>>);

impl LastWorkspaces {
    fn remember(&self, list: &[RegisteredHostWorkspace], now: Instant) {
        if let Ok(mut last) = self.0.lock() {
            *last = Some((now, list.to_vec()));
        }
    }

    fn instead_of(
        &self,
        failure: ReadFailure,
        now: Instant,
    ) -> io::Result<Vec<RegisteredHostWorkspace>> {
        let last = self.0.lock().ok().and_then(|last| last.clone());
        match (failure.outage, last) {
            (Some(Outage::Reconnecting), Some((_, list))) => Ok(list),
            (Some(Outage::HostGone), Some((seen, list)))
                if now.saturating_duration_since(seen) <= GONE_HOST_GRACE =>
            {
                Ok(list)
            }
            _ => Err(failure.error),
        }
    }
}

impl RuntimeCliBridge {
    /// List workspaces registered with the running Host, for showing them.
    /// While the connection is being restored this is the last known list.
    /// A missing Host is never started.
    pub fn list_registered_workspaces(&self) -> io::Result<Vec<RegisteredHostWorkspace>> {
        self.read_registered_workspaces()
            .or_else(|failure| self.last_workspaces.instead_of(failure, Instant::now()))
    }

    /// Like `list_registered_workspaces`, but only what the Host says now.
    /// For checks before something is started, changed or approved.
    pub fn current_registered_workspaces(&self) -> io::Result<Vec<RegisteredHostWorkspace>> {
        self.read_registered_workspaces()
            .map_err(ReadFailure::into_io)
    }

    fn read_registered_workspaces(&self) -> Result<Vec<RegisteredHostWorkspace>, ReadFailure> {
        if !self.has_control_file() {
            return Err(ReadFailure {
                outage: Some(Outage::HostGone),
                error: io::Error::new(
                    ErrorKind::NotConnected,
                    "Classic Runtime Host is not running",
                ),
            });
        }
        let response = host_or_cli(
            self.rpc_client.request("workspace.listAll", json!({})),
            workspace_cli_shape,
            || self.terminal_json(&workspaces_verb()),
        )?;
        let list = parse_registered_workspaces(&response)?;
        self.last_workspaces.remember(&list, Instant::now());
        Ok(list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_quota::parse_quota_snapshots;

    /// The Host tests prove that the CLI turns `host` into `cli`.
    fn fixture() -> Value {
        serde_json::from_str(include_str!(
            "../../rust/alera-cli/tests/fixtures/polled_host_reads.json"
        ))
        .unwrap()
    }

    fn rpc_error(kind: RpcErrorKind) -> RpcError {
        RpcError {
            kind,
            elapsed_ms: 0,
            message: "test".to_owned(),
        }
    }

    fn no_cli() -> io::Result<Value> {
        panic!("the CLI must not be started")
    }

    #[test]
    fn workspaces_are_the_same_from_the_connection_and_the_cli() {
        let data = fixture();
        let shown = host_or_cli(
            Ok(data["workspaces"]["host"].clone()),
            workspace_cli_shape,
            no_cli,
        )
        .unwrap();
        assert_eq!(shown, data["workspaces"]["cli"]);
        let printed = host_or_cli(
            Err(rpc_error(RpcErrorKind::UnsupportedBridge)),
            workspace_cli_shape,
            || Ok(data["workspaces"]["cli"].clone()),
        )
        .unwrap();
        let list = parse_registered_workspaces(&shown).unwrap();
        assert_eq!(list, parse_registered_workspaces(&printed).unwrap());
        assert_eq!(list.len(), 2);
        assert!(workspace_cli_shape(json!({"items": []})).is_err());
    }

    #[test]
    fn quotas_are_the_same_from_the_connection_and_the_cli() {
        let data = fixture();
        let shown =
            host_or_cli(Ok(data["quota"]["host"].clone()), quota_cli_shape, no_cli).unwrap();
        assert_eq!(shown, data["quota"]["cli"]);
        let rows = parse_quota_snapshots(&shown).unwrap();
        assert_eq!(rows, parse_quota_snapshots(&data["quota"]["cli"]).unwrap());
        assert_eq!(rows.len(), 2);
        let huge = json!({"snapshots": ["x".repeat(MAX_QUOTA_RESPONSE_BYTES as usize)]});
        assert!(quota_cli_shape(huge).is_err());
    }

    #[test]
    fn only_a_cli_that_does_not_know_the_request_starts_a_process() {
        for kind in [
            RpcErrorKind::UnsupportedBridge,
            RpcErrorKind::InvalidRequest,
        ] {
            let mut started = 0;
            let answer = host_or_cli(Err(rpc_error(kind)), Ok, || {
                started += 1;
                Ok(json!({}))
            });
            assert!(answer.is_ok());
            assert_eq!(started, 1, "{kind:?}");
        }
        for kind in [
            RpcErrorKind::NotRunning,
            RpcErrorKind::Timeout,
            RpcErrorKind::Disconnected,
            RpcErrorKind::HeartbeatExhausted,
            RpcErrorKind::HostError,
            RpcErrorKind::InvalidResponse,
            RpcErrorKind::ResponseTooLarge,
            RpcErrorKind::IoError,
        ] {
            assert!(host_or_cli(Err(rpc_error(kind)), Ok, no_cli).is_err());
        }
    }

    #[test]
    fn the_last_list_stays_while_the_connection_is_restored() {
        let list = vec![RegisteredHostWorkspace {
            id: "ws-1".to_owned(),
            path: "/work".into(),
        }];
        let last = LastWorkspaces::default();
        let seen = Instant::now();
        let ask = |kind: RpcErrorKind, after: u64| {
            last.instead_of(rpc_error(kind).into(), seen + Duration::from_secs(after))
                .ok()
        };
        assert_eq!(ask(RpcErrorKind::Disconnected, 0), None);
        last.remember(&list, seen);
        for kind in [
            RpcErrorKind::Timeout,
            RpcErrorKind::Disconnected,
            RpcErrorKind::HeartbeatExhausted,
        ] {
            assert_eq!(ask(kind, 3_600), Some(list.clone()), "{kind:?}");
        }
        for kind in [RpcErrorKind::NotRunning, RpcErrorKind::IoError] {
            assert_eq!(ask(kind, 60), Some(list.clone()), "{kind:?}");
            assert_eq!(ask(kind, 61), None, "{kind:?}");
        }
        for kind in [RpcErrorKind::HostError, RpcErrorKind::InvalidResponse] {
            assert_eq!(ask(kind, 0), None, "{kind:?}");
        }
    }

    #[test]
    fn clones_share_the_last_list_but_checks_never_use_it() {
        let runtime = tempfile::tempdir().unwrap();
        let bridge = RuntimeCliBridge::new(runtime.path().join("missing-cli"), runtime.path());
        let list = vec![RegisteredHostWorkspace {
            id: "ws-1".to_owned(),
            path: "/work".into(),
        }];
        bridge.last_workspaces.remember(&list, Instant::now());
        let other = bridge.clone();
        // First without a control file, then with one whose Host is unreachable.
        for control_file in [false, true] {
            if control_file {
                std::fs::write(runtime.path().join("runtime-host.json"), "{}").unwrap();
            }
            assert_eq!(other.list_registered_workspaces().unwrap(), list);
            assert!(other.current_registered_workspaces().is_err());
        }
    }
}
