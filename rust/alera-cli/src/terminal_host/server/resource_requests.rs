use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::Value;

use super::{ServerActor, ServerCommand};
use crate::terminal_host::demand_driven_ticker::DemandDrivenTicker;
use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::resources::{
    clamp_resource_interval, resource_idle_stop_for, warming_snapshot, ResourceSampler,
    SessionPidRoot, RESOURCE_IDLE_STOP, RESOURCE_SAMPLE_INTERVAL,
};

/// Resource sampling state, driven lazily: nothing sweeps the process table
/// until a client asks, and the ticker stops itself once they stop asking.
pub(super) struct ResourceMonitorState {
    sampler: Arc<Mutex<ResourceSampler>>,
    ticker: DemandDrivenTicker,
    last_snapshot: Option<Value>,
    sample_in_flight: bool,
    release_sampler_when_ready: bool,
    /// Pid of the app process to attribute, as reported by the last caller.
    app_pid: Option<u32>,
    /// Exact App generation supplied alongside its PID, never inferred.
    app_creation: Option<u64>,
    sample_app_identity: Option<(Option<u32>, Option<u64>)>,
    /// Cadence the ticker is currently running at, following what callers say
    /// they poll at rather than a fixed value.
    interval: Duration,
}

impl Default for ResourceMonitorState {
    fn default() -> Self {
        ResourceMonitorState {
            sampler: Arc::default(),
            ticker: DemandDrivenTicker::new(RESOURCE_IDLE_STOP),
            last_snapshot: None,
            sample_in_flight: false,
            release_sampler_when_ready: false,
            app_pid: None,
            app_creation: None,
            sample_app_identity: None,
            interval: RESOURCE_SAMPLE_INTERVAL,
        }
    }
}

impl ResourceMonitorState {
    fn stop_ticker(&mut self) {
        self.ticker.stop();
        self.last_snapshot = None;
        self.app_pid = None;
        self.app_creation = None;
        self.interval = RESOURCE_SAMPLE_INTERVAL;
        if self.sample_in_flight {
            self.release_sampler_when_ready = true;
        } else if let Ok(mut sampler) = self.sampler.lock() {
            sampler.release_process_cache();
        }
    }

    fn finish_sample(&mut self, snapshot: Value) {
        self.sample_in_flight = false;
        let sample_identity = self.sample_app_identity.take();
        if self.release_sampler_when_ready {
            self.release_sampler_when_ready = false;
            if let Ok(mut sampler) = self.sampler.lock() {
                sampler.release_process_cache();
            }
            if self.ticker.is_idle() {
                return;
            }
        }
        if sample_identity.is_some_and(|identity| identity != (self.app_pid, self.app_creation)) {
            return;
        }
        self.last_snapshot = Some(snapshot);
    }

    fn note_app_identity(&mut self, pid: Option<u32>, creation: Option<u64>) {
        if pid.is_some() && (pid, creation) != (self.app_pid, self.app_creation) {
            self.app_pid = pid;
            self.app_creation = creation;
            self.last_snapshot = None;
        }
    }
}

fn count_terminal_claims<'a>(
    workspace: &str,
    saved: &'a [(String, String)],
    live: impl IntoIterator<Item = (&'a str, &'a str, &'a str)>,
) -> Option<(usize, usize)> {
    let valid = |id: &str| !id.trim().is_empty() && id.len() <= 256 && !id.contains('\0');
    let mut by_tab = HashMap::new();
    let mut by_session = HashMap::new();
    for (tab, session) in saved {
        if !valid(tab)
            || !valid(session)
            || by_tab.insert(tab.as_str(), session.as_str()).is_some()
            || by_session.insert(session.as_str(), tab.as_str()).is_some()
        {
            return None;
        }
    }
    let mut tab_ids = HashSet::new();
    let mut session_ids = HashSet::new();
    let (mut claimed, mut unclaimed) = (0, 0);
    for (owner, tab, session) in live {
        let stored_session = by_tab.get(tab);
        let stored_tab = by_session.get(session);
        if owner != workspace {
            // A saved claim can briefly disagree with the live owner during a move.
            if stored_session.is_some() || stored_tab.is_some() {
                return None;
            }
            continue;
        }
        if !valid(tab)
            || !valid(session)
            || !tab_ids.insert(tab)
            || !session_ids.insert(session)
            || tab_ids.len() > 256
        {
            return None;
        }
        match (stored_session, stored_tab) {
            (Some(&s), Some(&t)) if s == session && t == tab => claimed += 1,
            (None, None) => unclaimed += 1,
            _ => return None,
        }
    }
    Some((claimed, unclaimed))
}

impl ServerActor {
    pub(super) async fn native_terminal_claims(
        &self,
        client_id: u64,
        payload: &Value,
    ) -> HostResult<Value> {
        use super::client_delivery::LocalClientRole;
        use super::ClientKind;

        if !self.clients.get(&client_id).is_some_and(|client| {
            client.authenticated
                && client.kind == ClientKind::Local
                && client.local_role == LocalClientRole::App
        }) {
            return Err(HostError::unauthorized(
                "Terminal claims require a local authenticated App.",
            ));
        }
        let (workspace, target) = crate::terminal_host::native_terminal_claim_query(payload)
            .ok_or_else(|| HostError::format("Invalid terminal claims workspace"))?;
        let unavailable = || HostError::state("Saved terminal links are unavailable.");
        if self.mutation_queue.has_runtime_mutations() || self.sessions.len() > 4096 {
            return Err(unavailable());
        }
        let saved = tokio::time::timeout(
            Duration::from_millis(500),
            self.runtime_store.native_terminal_tab_claims(workspace),
        )
        .await
        .ok()
        .and_then(Result::ok)
        .flatten()
        .ok_or_else(unavailable)?;
        let live = self
            .sessions
            .values()
            .filter(|session| session.running())
            .map(|session| {
                (
                    session.workspace_id(),
                    session.tab_id.as_str(),
                    session.id.as_str(),
                )
            });
        let (claimed, unclaimed) =
            count_terminal_claims(workspace, &saved, live.clone()).ok_or_else(unavailable)?;
        if let Some((tab, session)) = target {
            if !saved.iter().any(|(t, s)| t == tab && s == session)
                || !live.clone().any(|row| row == (workspace, tab, session))
                || live.filter(|(_, _, id)| *id == session).count() != 1
            {
                return Err(unavailable());
            }
            return Ok(serde_json::json!({
                "kind": "nativeTerminalClaimV2",
                "workspace": workspace,
                "tabId": tab,
                "sessionId": session,
            }));
        }
        Ok(serde_json::json!({
            "kind": "nativeTerminalClaimsV1",
            "workspace": workspace,
            "claimed": claimed,
            "unclaimed": unclaimed,
        }))
    }

    /// Answer `resources.snapshot` with the most recent sweep and keep the
    /// ticker alive for the caller.
    ///
    /// Never blocks on a sweep: a client polling every two seconds would
    /// otherwise serialize behind a process-table walk.
    pub(super) fn handle_resource_snapshot(&mut self, payload: &Value) -> HostResult<Value> {
        let app_pid = parse_app_pid(payload)?;
        let app_creation = parse_app_creation(payload, app_pid)?;
        let interval = parse_sample_interval(payload)?.unwrap_or(RESOURCE_SAMPLE_INTERVAL);
        self.resources.note_app_identity(app_pid, app_creation);
        self.resources
            .ticker
            .set_idle_stop(resource_idle_stop_for(interval));
        self.resources.ticker.note_request();
        let running = self.resources.ticker.is_running();
        if !running || self.resources.interval != interval {
            self.resources.interval = interval;
            self.start_resource_ticker(!running);
        }
        Ok(self
            .resources
            .last_snapshot
            .clone()
            .unwrap_or_else(warming_snapshot))
    }

    /// (Re)start the ticker at the current cadence.
    ///
    /// `reset_baseline` is what distinguishes the two reasons to do this. The
    /// CPU numbers are deltas between refreshes, so after an idle gap the next
    /// delta would describe minutes of history as if it were the last tick and
    /// the baseline has to restart with the ticker. A cadence change on a
    /// ticker that never stopped has no such gap, and resetting there would put
    /// the panel back into "measuring" every time the user hovers it.
    fn start_resource_ticker(&mut self, reset_baseline: bool) {
        if reset_baseline {
            if let Ok(mut sampler) = self.resources.sampler.lock() {
                sampler.reset_cpu_baseline();
            }
        }
        let inbox = self.inbox.clone();
        self.resources
            .ticker
            .start(self.resources.interval, move || {
                inbox.send(ServerCommand::ResourceSampleTick).is_ok()
            });
    }

    /// One tick: stop if nobody is watching, otherwise start a sweep on a
    /// blocking thread.
    pub(super) fn handle_resource_sample_tick(&mut self) {
        if self.resources.ticker.is_idle() {
            self.resources.stop_ticker();
            return;
        }
        if self.resources.sample_in_flight {
            // A previous sweep is still running on a loaded machine. Skipping
            // keeps blocking threads from piling up.
            return;
        }
        self.resources.sample_in_flight = true;
        let roots = self.resource_session_roots();
        let sampler = Arc::clone(&self.resources.sampler);
        let host_pid = std::process::id();
        let app_pid = self.resources.app_pid;
        let app_creation = self.resources.app_creation;
        self.resources.sample_app_identity = Some((app_pid, app_creation));
        let inbox = self.inbox.clone();
        tokio::task::spawn_blocking(move || {
            let snapshot = match sampler.lock() {
                Ok(mut sampler) => {
                    sampler.sample_with_app_identity(&roots, host_pid, app_pid, app_creation)
                }
                Err(_) => warming_snapshot(),
            };
            let _ = inbox.send(ServerCommand::ResourceSampleReady { snapshot });
        });
    }

    pub(super) fn handle_resource_sample_ready(&mut self, snapshot: Value) {
        self.resources.finish_sample(snapshot);
    }

    fn resource_session_roots(&self) -> Vec<SessionPidRoot> {
        self.sessions
            .values()
            .map(|session| SessionPidRoot {
                session_id: session.id.clone(),
                workspace_id: session.workspace_id.clone(),
                tab_id: session.tab_id.clone(),
                running: session.running(),
                shell: session.shell(),
            })
            .collect()
    }
}

/// The app measures itself through the host because only the host runs the
/// sampler. The pid travels per request rather than in `configure`: it belongs
/// to one client, not to the host's shared configuration.
/// The cadence the caller says it polls at, clamped to what the sampler serves.
///
/// Additive: a client that sends nothing gets the host's own default, which is
/// what an app predating this expects.
fn parse_sample_interval(payload: &Value) -> HostResult<Option<Duration>> {
    match payload.get("intervalMs") {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_u64()
            .filter(|milliseconds| *milliseconds > 0)
            .map(|milliseconds| Some(clamp_resource_interval(Duration::from_millis(milliseconds))))
            .ok_or_else(|| HostError::state("intervalMs must be a positive integer.")),
    }
}

fn parse_app_pid(payload: &Value) -> HostResult<Option<u32>> {
    match payload.get("appPid") {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_u64()
            .and_then(|pid| u32::try_from(pid).ok())
            .filter(|pid| *pid > 0)
            .map(Some)
            .ok_or_else(|| HostError::state("appPid must be a positive integer.")),
    }
}

/// Decimal string avoids loss of FILETIME's subsecond bits through JSON
/// implementations that represent numbers as IEEE-754 doubles.
fn parse_app_creation(payload: &Value, pid: Option<u32>) -> HostResult<Option<u64>> {
    match payload.get("appCreationFiletime") {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_str()
            .filter(|s| !s.is_empty() && s.len() <= 20 && s.bytes().all(|b| b.is_ascii_digit()))
            .and_then(|s| s.parse::<u64>().ok())
            .filter(|ticks| pid.is_some() && *ticks >= 116_444_736_010_000_000)
            .map(Some)
            .ok_or_else(|| {
                HostError::state(
                    "appCreationFiletime must be a valid decimal FILETIME with appPid.",
                )
            }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn persisted_claim_projection_fails_closed_for_conflicting_or_partial_live_identity() {
        let saved = [("tab".into(), "shell".into())];
        assert_eq!(
            count_terminal_claims(
                "one",
                &saved,
                [
                    ("one", "tab", "shell"),
                    ("one", "other", "free"),
                    ("two", "ignored", "foreign"),
                ]
            ),
            Some((1, 1))
        );
        for invalid in [
            vec![("two", "tab", "shell")],
            vec![("one", "tab", "replacement")],
            vec![("one", "wrong", "shell")],
            vec![("one", "", "blank")],
            vec![("one", "tab", "shell"), ("one", "tab", "shell")],
        ] {
            assert_eq!(count_terminal_claims("one", &saved, invalid), None);
        }
        let duplicate = [
            ("tab".into(), "shell".into()),
            ("duplicate".into(), "shell".into()),
        ];
        assert_eq!(count_terminal_claims("one", &duplicate, []), None);
        let ids = (0..257).map(|i| format!("id-{i}")).collect::<Vec<_>>();
        let live = ids.iter().map(|id| ("one", id.as_str(), id.as_str()));
        assert_eq!(
            count_terminal_claims("one", &[], live.clone().take(256)),
            Some((0, 256))
        );
        assert_eq!(count_terminal_claims("one", &[], live), None);
    }

    #[tokio::test]
    async fn native_terminal_claims_are_app_only_and_use_authoritative_local_rows() {
        use crate::terminal_host::{
            client::ClientHandle,
            host_error::OutcomeClass,
            server::{
                actor_test_harness::{mobile_client, test_actor},
                ClientState,
            },
            session::Session,
        };
        let dir = tempfile::tempdir().unwrap();
        let (app, mut app_rx) = ClientHandle::test_channels();
        let (cli, _cli_rx) = ClientHandle::test_channels();
        let (mobile, _mobile_rx) = ClientHandle::test_channels();
        let (late, _late_rx) = ClientHandle::test_channels();
        let mut late = ClientState::local(late, true);
        late.authenticated = false;

        let session = |workspace: &str, tab: &str, id: &str| {
            let mut session = Session::driver_test_stub(id, 80, 24);
            session.workspace_id = workspace.into();
            session.tab_id = tab.into();
            (id.to_owned(), session)
        };
        let mut actor = test_actor(
            &dir,
            HashMap::from([
                (1, ClientState::local(app, true)),
                (2, ClientState::local(cli, false)),
                (3, mobile_client(mobile, "synthetic")),
                (4, late),
            ]),
            HashMap::from([
                session("one", "first", "owned"),
                session("one", "legacy", "legacy"),
                session("one", "no-tab", "unclaimed"),
                session("two", "foreign-tab", "foreign"),
            ]),
        )
        .await;

        let pool = actor.runtime_store.pool().clone();
        let pool = &pool;
        for (id, host, status, archived) in [
            ("one", "local", "active", None),
            ("two", "local", "active", None),
            ("empty", "local", "active", None),
            ("remote", "not-local", "active", None),
            ("removed", "local", "removed", None),
            ("archived", "local", "active", Some("now")),
        ] {
            sqlx::query("INSERT INTO workspaces(id,instanceId,hostId,projectId,name,path,createdAt,updatedAt,kind,status,archivedAt) VALUES (?1,?1,?2,'p','Synthetic','path','now','now','directory',?3,?4)")
                .bind(id).bind(host).bind(status).bind(archived).execute(pool).await.unwrap();
        }
        for (id, workspace, kind, payload) in [
            (
                "first",
                "one",
                "terminal",
                r#"{"terminalSessionId":"owned","initialCommand":"private command"}"#,
            ),
            ("legacy", "one", "terminal", "{}"),
            ("foreign-tab", "two", "terminal", "[]"),
            ("editor", "one", "editor", "[]"),
        ] {
            sqlx::query("INSERT INTO workspaceTabs(id,workspaceId,kind,title,createdAt,updatedAt,payloadJson) VALUES (?,?,?,'private title','now','now',?)")
                .bind(id).bind(workspace).bind(kind).bind(payload).execute(pool).await.unwrap();
        }
        let request = json!({"workspace":"one"});
        for client in [2, 3, 4, 5] {
            assert_eq!(
                actor
                    .native_terminal_claims(client, &request)
                    .await
                    .unwrap_err()
                    .outcome_class(),
                OutcomeClass::Unauthorized
            );
        }
        assert_eq!(
            actor.native_terminal_claims(1, &request).await.unwrap(),
            json!({"kind":"nativeTerminalClaimsV1","workspace":"one","claimed":2,"unclaimed":1})
        );
        let exact = json!({"workspace":"one","tabId":"first","sessionId":"owned"});
        assert_eq!(
            actor.native_terminal_claims(1, &exact).await.unwrap(),
            json!({"kind":"nativeTerminalClaimV2","workspace":"one","tabId":"first","sessionId":"owned"})
        );
        for client in [2, 3, 4, 5] {
            assert_eq!(
                actor.native_terminal_claims(client, &exact).await.unwrap_err().outcome_class(),
                OutcomeClass::Unauthorized,
            );
        }
        for (workspace, tab, session) in [
            ("one", "first", "legacy"),
            ("one", "no-tab", "unclaimed"),
            ("one", "foreign-tab", "foreign"),
            ("two", "first", "owned"),
        ] {
            let request = json!({"workspace":workspace,"tabId":tab,"sessionId":session});
            assert!(actor.native_terminal_claims(1, &request).await.is_err());
        }
        assert_eq!(
            actor
                .native_terminal_claims(1, &json!({"workspace":"empty"}))
                .await
                .unwrap(),
            json!({"kind":"nativeTerminalClaimsV1","workspace":"empty","claimed":0,"unclaimed":0})
        );
        actor
            .handle_line(
                1,
                json!({"id":11,"type":"resources.nativeTerminalClaims","payload":request})
                    .to_string(),
            )
            .await;
        let wire = app_rx.try_recv().unwrap().as_json().unwrap();
        assert_eq!(
            wire["payload"],
            json!({
                "kind":"nativeTerminalClaimsV1","workspace":"one","claimed":2,"unclaimed":1
            })
        );
        actor
            .handle_line(
                1,
                json!({"id":12,"type":"resources.nativeTerminalClaims","payload":exact})
                    .to_string(),
            )
            .await;
        let wire = app_rx.try_recv().unwrap().as_json().unwrap();
        assert_eq!(wire["payload"], json!({
            "kind":"nativeTerminalClaimV2","workspace":"one","tabId":"first","sessionId":"owned"
        }));
        assert!(actor
            .require_request_allowed(3, "resources.nativeTerminalClaims")
            .is_err());
        sqlx::query("INSERT INTO workspaceTabs(id,workspaceId,kind,title,createdAt,updatedAt) VALUES (NULL,'empty','terminal','private','now','now')")
            .execute(pool).await.unwrap();
        assert!(actor
            .native_terminal_claims(1, &json!({"workspace":"empty"}))
            .await
            .is_err());
        sqlx::query("DELETE FROM workspaceTabs WHERE workspaceId = 'empty' AND id IS NULL")
            .execute(pool)
            .await
            .unwrap();

        for workspace in ["two", "missing", "remote", "removed", "archived", "*"] {
            assert!(actor
                .native_terminal_claims(1, &json!({"workspace":workspace}))
                .await
                .is_err());
        }
        for payload in [
            "[]",
            r#"{"terminalSessionId":null}"#,
            r#"{"terminalSessionId":" "}"#,
            r#"{"terminalSessionId":"foreign","terminalSessionId":"owned"}"#,
        ] {
            sqlx::query("UPDATE workspaceTabs SET payloadJson=? WHERE id='first'")
                .bind(payload)
                .execute(pool)
                .await
                .unwrap();
            assert!(
                actor.native_terminal_claims(1, &request).await.is_err(),
                "{payload}"
            );
        }
        sqlx::query(
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i < 257)
            INSERT INTO workspaceTabs(id,workspaceId,kind,title,createdAt,updatedAt)
            SELECT 'cap-'||i,'empty','terminal','private','now','now' FROM n",
        )
        .execute(pool)
        .await
        .unwrap();
        assert!(actor
            .native_terminal_claims(1, &json!({"workspace":"empty"}))
            .await
            .is_err());
    }

    #[test]
    fn an_absent_app_pid_is_accepted() {
        assert_eq!(parse_app_pid(&json!({})).unwrap(), None);
        assert_eq!(parse_app_pid(&json!({ "appPid": null })).unwrap(), None);
    }

    #[test]
    fn a_valid_app_pid_is_parsed() {
        assert_eq!(
            parse_app_pid(&json!({ "appPid": 4242 })).unwrap(),
            Some(4242)
        );
    }

    #[test]
    fn a_nonsense_app_pid_is_rejected() {
        assert!(parse_app_pid(&json!({ "appPid": 0 })).is_err());
        assert!(parse_app_pid(&json!({ "appPid": -1 })).is_err());
        assert!(parse_app_pid(&json!({ "appPid": "one" })).is_err());
    }

    #[test]
    fn app_creation_is_optional_lossless_and_bound_to_a_pid() {
        let ticks = 133_500_000_000_000_123u64;
        let payload = json!({"appPid": 42, "appCreationFiletime": ticks.to_string()});
        assert_eq!(parse_app_creation(&payload, Some(42)).unwrap(), Some(ticks));
        assert!(parse_app_creation(&payload, None).is_err());
        for invalid in [
            json!(ticks),
            json!("0"),
            json!("-1"),
            json!("18446744073709551616"),
            json!("abc"),
        ] {
            assert!(
                parse_app_creation(&json!({"appCreationFiletime": invalid}), Some(42)).is_err()
            );
        }
        assert_eq!(parse_app_creation(&json!({}), Some(42)).unwrap(), None);
    }

    #[test]
    fn app_generation_changes_discard_stale_and_in_flight_snapshots() {
        let mut resources = ResourceMonitorState::default();
        resources.note_app_identity(Some(42), Some(133_500_000_000_000_123));
        resources.last_snapshot = Some(json!({"old": true}));
        resources.sample_app_identity = Some((resources.app_pid, resources.app_creation));
        resources.sample_in_flight = true;
        // A bare-PID client cannot accidentally reuse a prior exact seal.
        resources.note_app_identity(Some(42), None);
        assert!(resources.last_snapshot.is_none());
        assert!(resources.app_creation.is_none());
        resources.finish_sample(json!({"old": true}));
        assert!(resources.last_snapshot.is_none());
        resources.note_app_identity(None, None);
        assert_eq!(resources.app_pid, Some(42));
        resources.sample_app_identity = Some((resources.app_pid, resources.app_creation));
        resources.finish_sample(json!({"new": true}));
        assert_eq!(resources.last_snapshot, Some(json!({"new": true})));
        resources.stop_ticker();
        assert!(resources.app_pid.is_none() && resources.app_creation.is_none());
    }

    #[test]
    fn an_absent_interval_leaves_the_host_default_in_place() {
        assert_eq!(parse_sample_interval(&json!({})).unwrap(), None);
        assert_eq!(
            parse_sample_interval(&json!({ "intervalMs": null })).unwrap(),
            None
        );
    }

    #[test]
    fn a_stated_interval_is_parsed_and_clamped() {
        assert_eq!(
            parse_sample_interval(&json!({ "intervalMs": 15_000 })).unwrap(),
            Some(Duration::from_secs(15))
        );
        assert_eq!(
            parse_sample_interval(&json!({ "intervalMs": 50 })).unwrap(),
            Some(RESOURCE_SAMPLE_INTERVAL)
        );
    }

    #[test]
    fn a_nonsense_interval_is_rejected() {
        assert!(parse_sample_interval(&json!({ "intervalMs": 0 })).is_err());
        assert!(parse_sample_interval(&json!({ "intervalMs": -1 })).is_err());
        assert!(parse_sample_interval(&json!({ "intervalMs": "fast" })).is_err());
    }

    #[test]
    fn stopping_an_idle_monitor_releases_cached_resources() {
        let mut resources = ResourceMonitorState::default();
        resources
            .sampler
            .lock()
            .unwrap()
            .sample(&[], std::process::id(), None);
        resources.last_snapshot = Some(json!({"sample": true}));
        resources.app_pid = Some(42);

        resources.stop_ticker();

        assert!(resources.last_snapshot.is_none());
        assert!(resources.app_pid.is_none());
        assert_eq!(
            resources
                .sampler
                .lock()
                .unwrap()
                .sample(&[], std::process::id(), None)["warming"],
            json!(true)
        );
    }

    #[test]
    fn an_in_flight_idle_sample_is_discarded_before_releasing_its_cache() {
        let mut resources = ResourceMonitorState::default();
        resources
            .sampler
            .lock()
            .unwrap()
            .sample(&[], std::process::id(), None);
        resources.sample_in_flight = true;

        resources.stop_ticker();
        assert!(resources.release_sampler_when_ready);

        resources.finish_sample(json!({"stale": true}));

        assert!(!resources.sample_in_flight);
        assert!(!resources.release_sampler_when_ready);
        assert!(resources.last_snapshot.is_none());
        assert_eq!(
            resources
                .sampler
                .lock()
                .unwrap()
                .sample(&[], std::process::id(), None)["warming"],
            json!(true)
        );
    }
}
