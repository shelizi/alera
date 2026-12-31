#![cfg(test)]

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use alera_core::runtime::{
    NewOrchestrationTask, OrchestrationDispatchStatus, OrchestrationTaskStatus,
};
use serde_json::json;

use super::actor_test_harness::{local_client, test_actor};
use super::deferred_admission::DeferredAdmission;
use super::runtime_mutations::RuntimeMutationRequest;
use super::{ServerActor, ServerCommand};
use crate::terminal_host::client::ClientHandle;
use crate::terminal_host::orchestration::agent_presence::AgentPresenceState;
use crate::terminal_host::session::Session;

struct CoordinatorFixture {
    actor: ServerActor,
    responses: tokio::sync::mpsc::UnboundedReceiver<crate::terminal_host::client::ClientFrame>,
    commands: tokio::sync::mpsc::UnboundedReceiver<ServerCommand>,
    run_id: String,
    _dir: tempfile::TempDir,
}

impl CoordinatorFixture {
    async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let (handle, responses) = ClientHandle::test_channels();
        let mut actor = test_actor(
            &dir,
            HashMap::from([(1, local_client(handle))]),
            HashMap::new(),
        )
        .await;
        actor.deferred_admission = Arc::new(DeferredAdmission::paused_with_limits(
            usize::MAX,
            usize::MAX,
            0,
        ));
        let (inbox, commands) = tokio::sync::mpsc::unbounded_channel();
        actor.inbox = inbox;

        actor
            .runtime_store
            .create_orchestration_task(NewOrchestrationTask {
                spec: "do the work".to_string(),
                task_title: None,
                display_name: None,
                deps: Vec::new(),
                parent_id: None,
                created_by_terminal_handle: Some("coord".to_string()),
                run_id: None,
                workspace_id: "workspace-1".to_string(),
                coordinator_handle: "coord".to_string(),
                result_schema: None,
            })
            .await
            .unwrap();
        let mut worker = Session::driver_test_stub("worker-1", 80, 24);
        worker.workspace_id = "workspace-1".to_string();
        actor.sessions.insert("worker-1".to_string(), worker);
        actor
            .agent_presence
            .update("worker-1", "codex".to_string(), AgentPresenceState::Done);

        let run = actor
            .orchestration_run(&json!({
                "spec": "coordinate",
                "from": "coord",
                "workspace": "workspace-1",
                "agent": "codex",
                "pollIntervalMs": 600_000,
            }))
            .await
            .unwrap();
        let run_id = run["runId"].as_str().unwrap().to_string();
        Self {
            actor,
            responses,
            commands,
            run_id,
            _dir: dir,
        }
    }

    async fn tick(&mut self) {
        self.actor
            .handle(ServerCommand::CoordinatorTick {
                run_id: self.run_id.clone(),
            })
            .await;
    }

    async fn status_is_answered(&mut self) {
        self.actor
            .handle_line(
                1,
                json!({"id": 7, "type": "status.get", "payload": {}}).to_string(),
            )
            .await;
        let status = tokio::time::timeout(Duration::from_secs(1), self.responses.recv())
            .await
            .expect("status.get must answer while the drift probe is parked")
            .unwrap()
            .as_json()
            .unwrap();
        assert_eq!(status["id"], 7);
        assert_eq!(status["ok"], true);
    }

    async fn release_probe(&mut self) {
        self.actor.deferred_admission.add_test_permits(1);
        let command = tokio::time::timeout(Duration::from_secs(1), self.commands.recv())
            .await
            .expect("the drift probe should report completion off the actor")
            .unwrap();
        assert!(
            matches!(command, ServerCommand::CoordinatorDriftProbed { .. }),
            "expected a drift probe completion command"
        );
        self.actor.handle(command).await;
    }

    async fn active_dispatch(&self) -> Option<OrchestrationDispatchStatus> {
        self.actor
            .runtime_store
            .active_orchestration_dispatch_for_handle("worker-1")
            .await
            .unwrap()
            .map(|dispatch| dispatch.status)
    }

    async fn register_removal_scopes(&mut self) {
        use alera_core::runtime::{Project, ProjectKind, Workspace};
        let now = chrono::Utc::now();
        let root = self._dir.path().join("scopes");
        std::fs::create_dir_all(&root).unwrap();
        self.actor.runtime_store.upsert_project(Project {
            id: "test-project".into(),
            name: "Test project".into(),
            repo_path: root.to_string_lossy().into_owned(),
            created_at: now,
            updated_at: now,
            kind: ProjectKind::Folder,
        }).await.unwrap();
        for id in ["workspace-1", "remove-workspace"] {
            let path = root.join(id);
            std::fs::create_dir_all(&path).unwrap();
            let workspace: Workspace = serde_json::from_value(json!({
                "id": id, "instanceId": format!("{id}-instance"),
                "hostId": alera_core::runtime::LOCAL_HOST_ID,
                "projectId": "test-project", "name": id,
                "path": path.to_string_lossy(), "createdAt": now, "updatedAt": now,
                "kind": "linked", "status": "active", "reusesExistingBranch": false
            })).unwrap();
            self.actor.runtime_store.upsert_workspace(workspace).await.unwrap();
        }
        self.actor.sessions.get_mut("worker-1").unwrap().working_directory =
            root.join("workspace-1").to_string_lossy().into_owned();
    }

    fn park_managed_removal(&mut self, target: &str) {
        self.actor.park_runtime_mutations();
        self.actor.start_runtime_mutation(
            1, 9, RuntimeMutationRequest::RemoveManagedWorkspace {
                request: serde_json::from_value(json!({
                    "id": target, "closeSessions": true
                })).unwrap(),
            },
        );
    }
}

#[tokio::test]
async fn coordinator_dispatch_resumes_during_unrelated_managed_removal() {
    let mut fixture = CoordinatorFixture::new().await;
    fixture.register_removal_scopes().await;
    fixture.park_managed_removal("remove-workspace");
    fixture.tick().await;
    assert!(fixture.actor.pending_drift_probes.contains(&fixture.run_id));
    fixture.release_probe().await;
    assert_eq!(fixture.active_dispatch().await, Some(OrchestrationDispatchStatus::AwaitingAcceptance));
}

#[tokio::test]
async fn coordinator_probe_cannot_dispatch_into_removal_target() {
    let mut fixture = CoordinatorFixture::new().await;
    fixture.register_removal_scopes().await;
    fixture.tick().await;
    fixture.park_managed_removal("workspace-1");
    fixture.release_probe().await;
    assert_eq!(fixture.active_dispatch().await, None);
    fixture.tick().await;
    assert!(!fixture.actor.pending_drift_probes.contains(&fixture.run_id));
}

#[tokio::test]
async fn coordinator_drift_probe_defers_dispatch_without_stalling_the_mailbox() {
    let mut fixture = CoordinatorFixture::new().await;

    fixture.tick().await;
    assert_eq!(
        fixture.active_dispatch().await,
        None,
        "the dispatch round must park behind the off-actor drift probe"
    );
    fixture.status_is_answered().await;

    fixture.release_probe().await;
    assert_eq!(
        fixture.active_dispatch().await,
        Some(OrchestrationDispatchStatus::AwaitingAcceptance),
        "the dispatch round resumes once the probe completion lands"
    );
}

#[tokio::test]
async fn coordinator_drift_probe_completion_is_dropped_when_the_run_stopped() {
    let mut fixture = CoordinatorFixture::new().await;

    fixture.tick().await;
    assert_eq!(fixture.active_dispatch().await, None);

    fixture.actor.coordinators.remove(&fixture.run_id);
    fixture.release_probe().await;

    assert_eq!(fixture.active_dispatch().await, None);
    let tasks = fixture
        .actor
        .runtime_store
        .list_scoped_orchestration_tasks(None, Some(&fixture.run_id), None)
        .await
        .unwrap();
    assert!(tasks
        .iter()
        .all(|task| task.status == OrchestrationTaskStatus::Ready));
}

#[tokio::test]
async fn coordinator_drift_probe_completion_yields_to_runtime_mutations() {
    let mut fixture = CoordinatorFixture::new().await;

    fixture.tick().await;
    assert_eq!(fixture.active_dispatch().await, None);

    fixture.actor.park_runtime_mutations();
    fixture.actor.start_runtime_mutation(
        1,
        9,
        RuntimeMutationRequest::RemoveWorkspace {
            workspace_id: "workspace-1".to_string(),
            cascade_tabs: true,
        },
    );
    fixture.release_probe().await;

    assert_eq!(
        fixture.active_dispatch().await,
        None,
        "a probe landing mid-mutation must not interleave dispatch writes"
    );
    let tasks = fixture
        .actor
        .runtime_store
        .list_scoped_orchestration_tasks(None, Some(&fixture.run_id), None)
        .await
        .unwrap();
    assert!(tasks
        .iter()
        .all(|task| task.status == OrchestrationTaskStatus::Ready));
}

#[tokio::test]
async fn coordinator_ready_fifo_skips_pending_gate_during_unrelated_removal() {
    let mut fixture = CoordinatorFixture::new().await;
    fixture.register_removal_scopes().await;
    fixture.tick().await;
    assert!(fixture.actor.pending_drift_probes.contains(&fixture.run_id));
    fixture.park_managed_removal("remove-workspace");

    let store = &fixture.actor.runtime_store;
    let ready_ids = store
        .scoped_ready_orchestration_task_ids(&fixture.run_id, Some("workspace-1"))
        .await
        .unwrap();
    assert_eq!(ready_ids.len(), 1);
    // Simulate the deferred repair window: a pending gate exists while the
    // associated task still has its previous ready status.
    sqlx::query("INSERT INTO orchestrationDecisionGates (id,task_id,question,status) VALUES ('pending-gate',?,'approval required','pending')")
        .bind(&ready_ids[0]).execute(store.pool()).await.unwrap();
    sqlx::query("UPDATE orchestrationTasks SET created_at='2026-01-01 00:00:00' WHERE id=?")
        .bind(&ready_ids[0]).execute(store.pool()).await.unwrap();
    sqlx::query("INSERT INTO orchestrationTasks (id,spec,status,run_id,workspace_id,coordinator_handle,created_at) VALUES ('eligible','updated work','ready',?,'workspace-1','coord','2026-01-02 00:00:00')")
        .bind(&fixture.run_id).execute(store.pool()).await.unwrap();

    fixture.release_probe().await;
    let store = &fixture.actor.runtime_store;
    let dispatch = store
        .active_orchestration_dispatch_for_handle("worker-1")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(dispatch.task_id, "eligible");
    assert!(store
        .active_orchestration_dispatch_for_task(&ready_ids[0])
        .await
        .unwrap()
        .is_none());
}

#[tokio::test]
async fn coordinator_drift_probe_executes_fresh_fifo_instead_of_old_task_snapshot() {
    let mut fixture = CoordinatorFixture::new().await;
    fixture.tick().await;
    assert_eq!(fixture.active_dispatch().await, None);
    let store = &fixture.actor.runtime_store;
    sqlx::query("UPDATE orchestrationTasks SET status='cancelled' WHERE run_id=?")
        .bind(&fixture.run_id)
        .execute(store.pool())
        .await
        .unwrap();
    // Both tasks become ready after the initial plan, while the drift probe
    // is parked. Only the first in the new FIFO should be assigned.
    for (id, created_at) in [
        ("new-later", "2026-01-02 00:00:00"),
        ("new-first", "2026-01-01 00:00:00"),
    ] {
        sqlx::query("INSERT INTO orchestrationTasks (id,spec,status,run_id,workspace_id,coordinator_handle,created_at) VALUES (?,'updated work','ready',?,'workspace-1','coord',?)")
            .bind(id).bind(&fixture.run_id).bind(created_at).execute(store.pool()).await.unwrap();
    }
    fixture.release_probe().await;
    let store = &fixture.actor.runtime_store;
    let dispatch = store
        .active_orchestration_dispatch_for_handle("worker-1")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(dispatch.task_id, "new-first");
    assert_eq!(
        dispatch.status,
        OrchestrationDispatchStatus::AwaitingAcceptance
    );
    assert_eq!(
        store
            .scoped_ready_orchestration_task_ids(&fixture.run_id, Some("workspace-1"))
            .await
            .unwrap(),
        vec!["new-later"]
    );
}
