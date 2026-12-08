//! Prepare a cold complex Terminal snapshot without blocking the single
//! Host actor. A parked attachment is not yet a subscription or driver.
//! Commit only on the actor after authentication, owner and range checks.
use super::requests::{optional_string_key, require_string_key, terminal_session_id_from_tab};
use super::{ServerActor, ServerCommand};
use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::session::portable_checkpoint::{
    helper_path, try_prepare_slot, PortableCheckpointInput, PortableHistoryWindow,
    MAX_ACTIVE_WINDOWS,
};
use serde_json::{json, Value};
use std::path::PathBuf;

pub struct PortableAttachJob {
    client_id: u64,
    request_id: i64,
    ticket: uuid::Uuid,
    instance_id: u64,
    session_id: String,
    workspace_id: String,
    tab_id: String,
    view_id: Option<String>,
    // Hold this until the actor consumes the completion, not just until
    // the subprocess exits. Bound large inputs AND queued result bundles.
    _slot: tokio::sync::OwnedSemaphorePermit,
}

impl ServerActor {
    pub(super) async fn try_start_portable_attach(
        &mut self,
        client_id: u64,
        request_id: i64,
        payload: &Value,
    ) -> HostResult<bool> {
        self.try_start_portable_attach_with_helper(client_id, request_id, payload, helper_path())
            .await
    }

    async fn try_start_portable_attach_with_helper(
        &mut self,
        client_id: u64,
        request_id: i64,
        payload: &Value,
        helper: Option<PathBuf>,
    ) -> HostResult<bool> {
        self.try_start_portable_attach_with_compiler(
            client_id,
            request_id,
            payload,
            helper,
            |input, path| input.compile(path),
        )
        .await
    }

    async fn try_start_portable_attach_with_compiler<F, Fut>(
        &mut self,
        client_id: u64,
        request_id: i64,
        payload: &Value,
        helper: Option<PathBuf>,
        compile: F,
    ) -> HostResult<bool>
    where
        F: FnOnce(PortableCheckpointInput, PathBuf) -> Fut + Send + 'static,
        Fut: std::future::Future<Output = Option<PortableHistoryWindow>> + Send + 'static,
    {
        if payload.get("snapshotMode").and_then(Value::as_str) != Some("portablePagedV1")
            || payload.get("snapshotPrefix").is_some()
            || payload.get("cols").is_some()
            || payload.get("rows").is_some()
        {
            return Ok(false);
        }
        self.require_auth(client_id)?;
        self.require_request_allowed(client_id, "terminal.attach")?;
        if !self.is_mobile_client(client_id) {
            return Ok(false);
        }
        let Some(helper) = helper else {
            return Ok(false);
        };
        let tab_id = require_string_key(payload, "tabId")?;
        let Some(tab) = self
            .runtime_store
            .find_workspace_tab(&tab_id)
            .await
            .map_err(|e| HostError::state(e.to_string()))?
        else {
            return Ok(false);
        };
        if tab.kind != "terminal" {
            return Ok(false);
        }
        let session_id = optional_string_key(payload, "sessionId")
            .or_else(|| terminal_session_id_from_tab(&tab))
            .unwrap_or_else(|| tab.id.clone());
        // Only an already running, exactly scoped PTY qualifies. Creation
        // and recovery remain on the established raw attachment route.
        let Some(session) = self.sessions.get(&session_id) else {
            return Ok(false);
        };
        if !session.running()
            || session.workspace_id != tab.workspace_id
            || session.tab_id != tab.id
        {
            return Ok(false);
        }
        let view_id = payload.get("viewLeaseId").and_then(Value::as_str);
        if payload.get("viewLeaseId").is_some()
            && !view_id.is_some_and(|v| !v.trim().is_empty() && v.len() <= 128)
        {
            return Ok(false);
        }
        if (tab.payload["lastTerminalTabTransfer"].is_object() && view_id.is_none())
            || view_id.is_some_and(|view| !session.can_register_view_lease(client_id, view))
        {
            return Ok(false);
        }
        let restore_bytes = self.config.restore_snapshot_bytes as usize;
        if session.has_reusable_portable_checkpoint(client_id, view_id, restore_bytes)
            || session.portable_prepare.is_some()
            || session
                .portable_history
                .as_ref()
                .is_some_and(|w| !w.available_for(client_id, view_id))
            || session.mobile_line_checkpoint(restore_bytes).is_some()
        {
            return Ok(false);
        }
        self.verify_terminal_attachment_owner(&session_id, &tab.workspace_id, &tab_id)
            .await?;
        if self
            .runtime_store
            .find_workspace(&tab.workspace_id)
            .await
            .map_err(|e| HostError::state(e.to_string()))?
            .is_none()
        {
            return Ok(false);
        }
        let Some(slot) = try_prepare_slot() else {
            return Ok(false);
        };
        let session = self
            .sessions
            .get_mut(&session_id)
            .expect("actor owns session");
        let Some(input) = session.capture_portable_checkpoint(restore_bytes) else {
            return Ok(false);
        };
        let ticket = uuid::Uuid::new_v4();
        session.portable_prepare = Some((client_id, ticket));
        let job = PortableAttachJob {
            client_id,
            request_id,
            ticket,
            instance_id: session.instance_id(),
            session_id,
            workspace_id: tab.workspace_id,
            tab_id,
            view_id: view_id.map(str::to_owned),
            _slot: slot,
        };
        let inbox = self.inbox.clone();
        tokio::spawn(async move {
            let window = compile(input, helper).await;
            let _ = inbox.send(ServerCommand::PortableAttachPrepared { job, window });
        });
        Ok(true)
    }

    fn reserve_portable_window(
        &mut self,
        session_id: &str,
        client_id: u64,
        view_id: Option<&str>,
    ) -> bool {
        if let Some(existing) = self
            .sessions
            .get(session_id)
            .and_then(|s| s.portable_history.as_ref())
        {
            return existing.available_for(client_id, view_id);
        }
        if self
            .sessions
            .values()
            .filter(|s| s.portable_history.is_some())
            .count()
            < MAX_ACTIVE_WINDOWS
        {
            return true;
        }
        let victim = self
            .sessions
            .iter()
            .filter_map(|(id, s)| {
                s.portable_history
                    .as_ref()?
                    .inactive_since()
                    .map(|time| (time, id.clone()))
            })
            .min_by_key(|(time, _)| *time)
            .map(|(_, id)| id);
        if let Some(victim) = victim {
            if let Some(session) = self.sessions.get_mut(&victim) {
                session.portable_history = None;
                return true;
            }
        }
        false
    }

    pub(super) async fn finish_portable_attach(
        &mut self,
        job: PortableAttachJob,
        window: Option<PortableHistoryWindow>,
    ) {
        let result = self.commit_portable_attach(&job, window).await;
        self.finish_deferred_request(job.client_id, job.request_id, result);
    }

    async fn commit_portable_attach(
        &mut self,
        job: &PortableAttachJob,
        window: Option<PortableHistoryWindow>,
    ) -> HostResult<Value> {
        let cancelled =
            || HostError::state("Terminal changed while preparing history. Refresh and retry.");
        let session = self
            .sessions
            .get_mut(&job.session_id)
            .ok_or_else(cancelled)?;
        if session.portable_prepare != Some((job.client_id, job.ticket)) {
            return Err(cancelled());
        }
        // Clear even on rejected completion; a future request may retry.
        session.portable_prepare = None;
        if !session.running()
            || session.instance_id() != job.instance_id
            || session.workspace_id != job.workspace_id
            || session.tab_id != job.tab_id
        {
            return Err(cancelled());
        }
        self.require_auth(job.client_id)?;
        self.require_request_allowed(job.client_id, "terminal.attach")?;
        if !self.is_mobile_client(job.client_id) || self.mutation_queue.has_runtime_mutations() {
            return Err(cancelled());
        }
        let tab = self
            .runtime_store
            .find_workspace_tab(&job.tab_id)
            .await
            .map_err(|e| HostError::state(e.to_string()))?
            .ok_or_else(cancelled)?;
        if tab.kind != "terminal"
            || tab.workspace_id != job.workspace_id
            || terminal_session_id_from_tab(&tab).unwrap_or_else(|| tab.id.clone())
                != job.session_id
        {
            return Err(cancelled());
        }
        self.verify_terminal_attachment_owner(&job.session_id, &job.workspace_id, &job.tab_id)
            .await?;
        if let Some(window) = window {
            if self.reserve_portable_window(&job.session_id, job.client_id, job.view_id.as_deref())
            {
                let restore_bytes = self.config.restore_snapshot_bytes as usize;
                self.sessions
                    .get_mut(&job.session_id)
                    .expect("actor owns session")
                    .install_portable_checkpoint(
                        window,
                        job.client_id,
                        job.view_id.as_deref(),
                        restore_bytes,
                    );
            }
        }
        // Re-enter the established attachment path at the current output
        // cursor. It rechecks durable ownership and registers the view only
        // now; stale/unsupported worker results use the full raw snapshot.
        let mut payload = json!({"tabId":job.tab_id,"sessionId":job.session_id,
            "snapshotMode":"portablePagedV1"});
        if let Some(view) = &job.view_id {
            payload["viewLeaseId"] = json!(view);
        }
        self.attach_mobile_terminal(job.client_id, &payload).await
    }
}

#[cfg(test)]
mod tests {
    use super::super::actor_test_harness::{local_client, mobile_client, test_actor};
    use super::*;
    use crate::terminal_host::client::{ClientFrame, ClientHandle};
    use crate::terminal_host::protocol::decode_bytes;
    use crate::terminal_host::session::{Session, SessionDriver};
    use alera_core::runtime::{Project, ProjectKind, Workspace, WorkspaceTabRecord};
    use std::collections::HashMap;
    use std::time::{Duration, Instant};
    use tokio::sync::{mpsc, oneshot};

    async fn seed(actor: &ServerActor, dir: &tempfile::TempDir) {
        let now = chrono::Utc::now();
        actor
            .runtime_store
            .upsert_project(Project {
                id: "portable-project".into(),
                name: "Portable".into(),
                repo_path: dir.path().to_string_lossy().into_owned(),
                created_at: now,
                updated_at: now,
                kind: ProjectKind::Folder,
            })
            .await
            .unwrap();
        let workspace: Workspace = serde_json::from_value(json!({
            "id":"workspace","projectId":"portable-project","instanceId":"portable-instance",
            "hostId":"local","name":"Workspace","path":dir.path().to_string_lossy(),
            "createdAt":now,"updatedAt":now,"kind":"main","status":"active",
            "reusesExistingBranch":false
        }))
        .unwrap();
        actor
            .runtime_store
            .upsert_workspace(workspace)
            .await
            .unwrap();
        actor
            .runtime_store
            .upsert_workspace_tab(WorkspaceTabRecord {
                id: "tab-s1".into(),
                workspace_id: "workspace".into(),
                kind: "terminal".into(),
                title: "Terminal".into(),
                created_at: now,
                updated_at: now,
                payload: json!({"terminalSessionId":"s1"}),
            })
            .await
            .unwrap();
    }

    fn large_session() -> Session {
        let mut session = Session::driver_test_stub("s1", 80, 24);
        session.set_max_bytes(2 * 1024 * 1024);
        session.append_output(&b"\x1b[31mrow abcdefghijklmnopqrstuvwxyz\x1b[0m\r\n".repeat(20000));
        session.append_output(b"\x1b[?1049h\x1b[?2004h\x1b[3;5Hworking");
        session
    }

    async fn response(rx: &mut mpsc::UnboundedReceiver<ClientFrame>, id: i64) -> Value {
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let frame = rx.recv().await.expect("response");
                if let Some(value) = frame.as_json() {
                    if value["id"] == id {
                        return value;
                    }
                }
            }
        })
        .await
        .unwrap_or_else(|_| panic!("response {id} deadline"))
    }

    #[tokio::test]
    async fn portable_attach_parks_without_blocking_other_terminal_and_commits_current_cursor() {
        let Some(path) = std::env::var_os("ALERA_TEST_CHECKPOINT_WORKER") else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let (phone, mut phone_rx) = ClientHandle::test_channels();
        let (desktop, mut desktop_rx) = ClientHandle::test_channels();
        let mut other = Session::driver_test_stub("s2", 80, 24);
        let mut capture = other.capture_test_input();
        other.attach(2);
        let mut actor = test_actor(
            &dir,
            HashMap::from([
                (1, mobile_client(phone, "phone")),
                (2, local_client(desktop)),
            ]),
            HashMap::from([("s1".into(), large_session()), ("s2".into(), other)]),
        )
        .await;
        actor.config.restore_snapshot_bytes = 2 * 1024 * 1024;
        seed(&actor, &dir).await;
        let (inbox, mut rx) = mpsc::unbounded_channel();
        actor.inbox = inbox;
        let payload =
            json!({"tabId":"tab-s1","snapshotMode":"portablePagedV1","viewLeaseId":"phone-view"});
        let (entered_tx, entered_rx) = oneshot::channel();
        let (release_tx, release_rx) = oneshot::channel();
        assert!(actor
            .try_start_portable_attach_with_compiler(
                1,
                101,
                &payload,
                Some(path.into()),
                move |input, path| async move {
                    let _ = entered_tx.send(());
                    release_rx.await.ok()?;
                    input.compile(path).await
                }
            )
            .await
            .unwrap());
        entered_rx.await.unwrap();
        assert!(actor.sessions["s1"].portable_prepare.is_some());
        assert!(!actor.sessions["s1"].clients.contains(&1));
        assert!(matches!(actor.sessions["s1"].driver, SessionDriver::Idle));
        assert!(phone_rx.try_recv().is_err());

        // The compiler is deliberately held behind a gate. The real actor
        // request handler must service unrelated Terminal I/O now, not
        // after the worker or a timeout.
        let clock = Instant::now();
        actor
            .handle_line(
                2,
                json!({"id":202,"type":"resize","payload":{
            "sessionId":"s2","cols":72,"rows":22}})
                .to_string(),
            )
            .await;
        assert_eq!(response(&mut desktop_rx, 202).await["ok"], true);
        actor
            .handle_line(
                2,
                json!({"id":203,"type":"write","payload":{
            "sessionId":"s2","dataBase64":"aGk="}})
                .to_string(),
            )
            .await;
        assert_eq!(capture().unwrap().0, b"hi");
        // The stub captures the real writer admission but has no writer
        // thread. Deliver the exact completion that a successful write
        // would emit, still before releasing the checkpoint compiler.
        actor
            .handle_pty_event(
                "s2".into(),
                crate::terminal_host::session::PtyEvent::InputWritten {
                    completion: crate::terminal_host::session::PtyWriteCompletion::ClientRequest {
                        client_id: 2,
                        request_id: 203,
                    },
                    error: None,
                },
            )
            .await;
        assert_eq!(response(&mut desktop_rx, 203).await["ok"], true);
        assert_eq!(actor.sessions["s2"].current_dims, (72, 22));
        eprintln!(
            "portable attach gated: unrelated resize+write {} ms",
            clock.elapsed().as_millis()
        );
        assert!(rx.try_recv().is_err(), "compiler has not been released");

        // Output emitted during preparation belongs to the final snapshot
        // suffix; neither duplicate nor lose it when subscribing the phone.
        actor.sessions.get_mut("s1").unwrap().append_output(b"new");
        release_tx.send(()).unwrap();
        let command = tokio::time::timeout(Duration::from_secs(8), rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert!(matches!(
            &command,
            ServerCommand::PortableAttachPrepared {
                window: Some(_),
                ..
            }
        ));
        actor.handle(command).await;
        let reply = response(&mut phone_rx, 101).await;
        assert_eq!(reply["ok"], true, "{reply}");
        let attachment = &reply["payload"]["attachment"];
        assert_eq!(attachment["snapshotMode"], "portablePagedV1");
        assert_eq!(
            decode_bytes(attachment.get("snapshotBase64")).unwrap(),
            b"new"
        );
        assert_eq!(
            attachment["outputCursor"].as_u64().unwrap(),
            attachment["portableCheckpoint"]["endCursor"]
                .as_u64()
                .unwrap()
                + 3
        );
        assert!(actor.sessions["s1"].has_view_lease(1, "phone-view"));
        assert!(actor.sessions["s1"].portable_prepare.is_none());
    }

    #[tokio::test]
    async fn portable_attach_discarded_after_detach_or_pty_replacement() {
        let dir = tempfile::tempdir().unwrap();
        let (phone, mut phone_rx) = ClientHandle::test_channels();
        let mut actor = test_actor(
            &dir,
            HashMap::from([(1, mobile_client(phone, "phone"))]),
            HashMap::from([("s1".into(), large_session())]),
        )
        .await;
        actor.config.restore_snapshot_bytes = 2 * 1024 * 1024;
        seed(&actor, &dir).await;
        let (inbox, mut rx) = mpsc::unbounded_channel();
        actor.inbox = inbox;
        let payload = json!({"tabId":"tab-s1","snapshotMode":"portablePagedV1"});
        for (id, replace) in [(100, false), (200, true)] {
            let (release_tx, release_rx) = oneshot::channel();
            assert!(actor
                .try_start_portable_attach_with_compiler(
                    1,
                    id,
                    &payload,
                    Some(PathBuf::from("test-gated-compiler")),
                    move |_, _| async move {
                        let _ = release_rx.await;
                        None
                    }
                )
                .await
                .unwrap());
            if replace {
                actor.sessions.insert("s1".into(), large_session());
            } else {
                actor.sessions.get_mut("s1").unwrap().detach(1);
            }
            release_tx.send(()).unwrap();
            let command = tokio::time::timeout(Duration::from_secs(5), rx.recv())
                .await
                .unwrap()
                .unwrap();
            actor.handle(command).await;
            assert_eq!(response(&mut phone_rx, id).await["ok"], false);
            assert!(!actor.sessions["s1"].clients.contains(&1));
            assert!(actor.sessions["s1"].portable_prepare.is_none());
            assert!(matches!(actor.sessions["s1"].driver, SessionDriver::Idle));
        }
    }
}
