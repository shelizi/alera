#![cfg(test)]

use super::{
    MobileDevice, MobileDevicePermission, MobilePairingOffer, NewOrchestrationTask,
    OrchestrationTask, OrchestrationTaskStatus, Project, ProjectKind, RuntimeStore,
    WorkbenchLayoutRecord, Workspace, WorkspaceKind, WorkspaceStatus, WorkspaceTabRecord,
    LOCAL_HOST_ID,
};
use chrono::Utc;
use serde_json::{json, Value};
use sqlx::Row;
use std::future::Future;
use std::time::Duration;

#[tokio::test]
async fn runtime_database_connections_wait_for_transient_wal_writers() {
    let dir = tempfile::tempdir().expect("private runtime dir");
    let store = RuntimeStore::open_for_test(dir.path())
        .await
        .expect("open runtime");
    let mut writer = store.pool().acquire().await.expect("writer connection");
    let mut second = store.pool().acquire().await.expect("reader connection");
    for connection in [&mut writer, &mut second] {
        let row = sqlx::query("PRAGMA busy_timeout")
            .fetch_one(&mut **connection)
            .await
            .expect("busy timeout PRAGMA");
        let millis: i64 = row.try_get(0).expect("timeout in milliseconds");
        assert_eq!(millis, 15_000, "all connections must wait for a writer");
    }

    sqlx::query("BEGIN IMMEDIATE")
        .execute(&mut *writer)
        .await
        .expect("reserve write lock");
    let (tx, rx) = tokio::sync::oneshot::channel();
    let delayed_write = tokio::spawn(async move {
        let result = sqlx::query("CREATE TABLE IF NOT EXISTS busy_timeout_probe (id INTEGER)")
            .execute(&mut *second)
            .await;
        let _ = tx.send(result.map(|_| ()));
    });
    tokio::time::sleep(Duration::from_millis(150)).await;
    sqlx::query("ROLLBACK")
        .execute(&mut *writer)
        .await
        .expect("release write lock");
    rx.await
        .expect("delayed write completed")
        .expect("transient lock must not fail a write");
    delayed_write.await.expect("write join");
}

#[tokio::test]
async fn begin_write_reserves_the_writer_before_the_first_statement() {
    let dir = tempfile::tempdir().unwrap();
    let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
    let mut other = store.pool().acquire().await.unwrap();
    sqlx::query("PRAGMA busy_timeout = 0")
        .execute(&mut *other)
        .await
        .unwrap();

    let held = store.begin_write().await.unwrap();
    let refused = sqlx::query("BEGIN IMMEDIATE").execute(&mut *other).await;
    assert!(
        refused.is_err(),
        "the write lock was not taken at the start"
    );

    held.rollback().await.unwrap();
    sqlx::query("BEGIN IMMEDIATE")
        .execute(&mut *other)
        .await
        .unwrap();
    sqlx::query("ROLLBACK").execute(&mut *other).await.unwrap();
}

/// Runs store changes while another connection holds the write lock.
struct Contention {
    _dir: tempfile::TempDir,
    store: RuntimeStore,
    refused: Vec<String>,
}

impl Contention {
    async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        Self {
            _dir: dir,
            store,
            refused: Vec::new(),
        }
    }

    /// A refused change is noted and made again without the other writer, so
    /// one run names every change that does not wait.
    async fn waits<T, F>(&mut self, name: &str, change: impl Fn(RuntimeStore) -> F) -> T
    where
        F: Future<Output = anyhow::Result<T>>,
    {
        let mut writer = self.store.pool().acquire().await.unwrap();
        sqlx::query("BEGIN IMMEDIATE")
            .execute(&mut *writer)
            .await
            .unwrap();
        let contended = change(self.store.clone());
        tokio::pin!(contended);
        let early = tokio::time::timeout(Duration::from_millis(80), &mut contended).await;
        sqlx::query("ROLLBACK").execute(&mut *writer).await.unwrap();
        drop(writer);
        let result = match early {
            Ok(Ok(_)) => panic!("{name} finished while another connection held the write lock"),
            Ok(Err(error)) => Err(error),
            Err(_) => contended.await,
        };
        match result {
            Ok(value) => value,
            Err(error) => {
                self.refused.push(format!("{name}: {error}"));
                change(self.store.clone()).await.unwrap()
            }
        }
    }

    fn finish(self) {
        assert!(
            self.refused.is_empty(),
            "these changes failed instead of waiting: {:#?}",
            self.refused
        );
    }
}

fn tab(id: &str, workspace_id: &str, payload: Value) -> WorkspaceTabRecord {
    let now = Utc::now();
    WorkspaceTabRecord {
        id: id.to_string(),
        workspace_id: workspace_id.to_string(),
        kind: "terminal".to_string(),
        title: id.to_string(),
        created_at: now,
        updated_at: now,
        payload,
    }
}

fn layout(workspace_id: &str, tabs: &[&str]) -> Value {
    let group = format!("{workspace_id}/main");
    json!({
        "workspaceId": workspace_id,
        "root": {"type": "leaf", "groupId": group},
        "activeGroupId": group,
        "groups": {group.clone(): {
            "id": group, "tabIds": tabs, "activeTabId": tabs.last()
        }}
    })
}

async fn add_workspace(store: &RuntimeStore, id: &str, project_id: &str) {
    let now = Utc::now();
    store
        .upsert_project(Project {
            id: project_id.to_string(),
            name: project_id.to_string(),
            repo_path: format!("/tmp/{project_id}"),
            created_at: now,
            updated_at: now,
            kind: ProjectKind::GitRepository,
        })
        .await
        .unwrap();
    store
        .upsert_workspace(Workspace {
            id: id.to_string(),
            instance_id: format!("instance-{id}"),
            host_id: LOCAL_HOST_ID.to_string(),
            project_id: project_id.to_string(),
            name: id.to_string(),
            branch: None,
            path: format!("/tmp/{project_id}/{id}"),
            created_at: now,
            updated_at: now,
            kind: WorkspaceKind::Linked,
            status: WorkspaceStatus::Active,
            source_branch: None,
            reuses_existing_branch: false,
            is_pinned: false,
            tag_ids: Vec::new(),
            tag_names: Vec::new(),
            section_id: None,
            parent_workspace_id: None,
            child_count: 0,
            archived_at: None,
        })
        .await
        .unwrap();
}

async fn add_task(store: &RuntimeStore) -> anyhow::Result<OrchestrationTask> {
    let done = store
        .list_orchestration_tasks(None)
        .await?
        .first()
        .map(|task| task.id.clone());
    store
        .create_orchestration_task(NewOrchestrationTask {
            spec: "work".to_string(),
            task_title: None,
            display_name: None,
            // Tasks without dependencies read nothing before they write.
            deps: done.into_iter().collect(),
            parent_id: None,
            created_by_terminal_handle: None,
            run_id: None,
            workspace_id: "workspace".to_string(),
            coordinator_handle: "coordinator".to_string(),
            result_schema: None,
        })
        .await
}

#[tokio::test]
async fn tab_and_workspace_changes_wait_for_another_writer() {
    let mut contention = Contention::new().await;
    for (workspace, project) in [("a", "p"), ("b", "p"), ("c", "q")] {
        add_workspace(&contention.store, workspace, project).await;
    }
    contention
        .waits("save a new tab", |store| async move {
            store.upsert_workspace_tab(tab("one", "a", json!({}))).await
        })
        .await;
    contention
        .waits("save a known tab", |store| async move {
            store.upsert_workspace_tab(tab("one", "a", json!({}))).await
        })
        .await;
    contention
        .waits("save a layout", |store| async move {
            store
                .upsert_workbench_layout(WorkbenchLayoutRecord {
                    workspace_id: "a".to_string(),
                    data: layout("a", &["one"]),
                })
                .await
        })
        .await;
    contention
        .waits("remove a tab", |store| async move {
            store.remove_workspace_tab("one").await
        })
        .await;
    contention
        .waits("remove the tabs of a workspace", |store| async move {
            store.remove_workspace_tabs_for_workspace("a").await
        })
        .await;
    contention
        .waits("sleep a workspace", |store| async move {
            store.sleep_workspace("a").await
        })
        .await;
    contention
        .waits("remove a workspace", |store| async move {
            store.remove_workspace("c", true).await
        })
        .await;
    contention
        .waits("remove a project", |store| async move {
            store.remove_project("p").await
        })
        .await;
    contention.finish();
}

#[tokio::test]
async fn terminal_moves_wait_for_another_writer() {
    let mut contention = Contention::new().await;
    for workspace in ["source", "target"] {
        add_workspace(&contention.store, workspace, "p").await;
    }
    let store = &contention.store;
    store
        .upsert_workspace_tab(tab("moved", "source", json!({})))
        .await
        .unwrap();
    for (workspace, tabs) in [("source", vec!["moved"]), ("target", vec![])] {
        store
            .upsert_workbench_layout(WorkbenchLayoutRecord {
                workspace_id: workspace.to_string(),
                data: layout(workspace, &tabs),
            })
            .await
            .unwrap();
    }
    let token = format!("{}:1", uuid::Uuid::new_v4());
    let token = token.as_str();
    contention
        .waits("move a terminal", |store| async move {
            store
                .transfer_terminal_tab_storage(
                    "moved",
                    "source",
                    "target",
                    "move-1",
                    Some(&layout("source", &["moved"])),
                    Some(&layout("target", &[])),
                    &layout("source", &[]),
                    &layout("target", &["moved"]),
                    "/tmp",
                    token,
                )
                .await
        })
        .await;
    contention
        .waits("note the exit of a moved terminal", |store| async move {
            store
                .record_transferred_terminal_exit("moved", "moved", "target", token, 0)
                .await
        })
        .await;
    contention
        .waits("close a moved terminal", |store| async move {
            store
                .remove_transferred_terminal_after_verified_original_exit(
                    "moved", "moved", "target", "move-1", token, "view", 0,
                )
                .await
        })
        .await;
    contention.finish();
}

#[tokio::test]
async fn orchestration_changes_wait_for_another_writer() {
    let mut contention = Contention::new().await;
    contention
        .waits("start a coordinator run", |store| async move {
            store
                .create_scoped_orchestration_coordinator_run(
                    "work",
                    Some("coordinator"),
                    1000,
                    "workspace",
                    1,
                )
                .await
        })
        .await;
    let first = add_task(&contention.store).await.unwrap();
    let first = first.id.as_str();
    contention
        .waits("change the status of a task", |store| async move {
            store
                .update_orchestration_task_status(first, OrchestrationTaskStatus::Completed, None)
                .await
        })
        .await;
    let second = contention
        .waits("add a task", |store| async move { add_task(&store).await })
        .await;
    let second = second.id.as_str();
    let gate = contention
        .waits("ask a question", |store| async move {
            store.create_orchestration_gate(second, "which", &[]).await
        })
        .await;
    let gate = gate.id.as_str();
    contention
        .waits("answer a question", |store| async move {
            store.resolve_orchestration_gate(gate, "this").await
        })
        .await;
    let dispatch = contention
        .waits("dispatch a task", |store| async move {
            store
                .create_scoped_orchestration_dispatch(
                    second,
                    "worker",
                    None,
                    "workspace",
                    "coordinator",
                    None,
                    "return-immediately",
                    "keep-open",
                )
                .await
        })
        .await;
    let dispatch = dispatch.id.as_str();
    contention
        .waits("fail a dispatch", |store| async move {
            store.fail_orchestration_dispatch(dispatch, "lost").await
        })
        .await;
    let again = contention
        .store
        .create_orchestration_dispatch(second, "worker")
        .await
        .unwrap();
    let again = again.id.as_str();
    contention
        .waits("complete a dispatch", |store| async move {
            store
                .complete_orchestration_dispatch(again, "worker", "{}")
                .await
        })
        .await;
    let third = add_task(&contention.store).await.unwrap();
    let third = third.id.as_str();
    contention
        .store
        .create_orchestration_dispatch(third, "worker")
        .await
        .unwrap();
    contention
        .store
        .stall_expired_orchestration_dispatches("2999-01-01 00:00:00")
        .await
        .unwrap();
    contention
        .waits("ask about a stalled task", |store| async move {
            store
                .create_orchestration_stall_gate(third, "alive", &[])
                .await
        })
        .await;
    contention
        .waits("cancel a task", |store| async move {
            store.cancel_orchestration_task(third, "not needed").await
        })
        .await;
    contention.finish();
}

#[tokio::test]
async fn pairing_and_path_changes_wait_for_another_writer() {
    let mut contention = Contention::new().await;
    let now = Utc::now();
    contention
        .store
        .upsert_mobile_pairing_offer(MobilePairingOffer {
            id: "offer".to_string(),
            endpoint: "ws://localhost:6768".to_string(),
            secret_hash: "secret".to_string(),
            expected_device_name: None,
            server_public_key_b64: None,
            created_at: now,
            expires_at: now + chrono::Duration::minutes(10),
            claimed_device_id: None,
        })
        .await
        .unwrap();
    contention
        .waits("pair a phone", |store| async move {
            store
                .claim_mobile_pairing_offer(
                    "offer",
                    "secret",
                    MobileDevice {
                        id: "phone".to_string(),
                        display_name: "Phone".to_string(),
                        token_hash: "token".to_string(),
                        public_key_b64: None,
                        permission: MobileDevicePermission::FullControl,
                        paired_at: now,
                        last_seen_at: None,
                        last_ip: None,
                        revoked_at: None,
                    },
                )
                .await
        })
        .await;
    add_workspace(&contention.store, "workspace", "p").await;
    sqlx::query("UPDATE workspaces SET path = ?")
        .bind(r"\\?\E:\Work\Repo")
        .execute(contention.store.pool())
        .await
        .unwrap();
    contention
        .waits("retire removed features", |store| async move {
            store.retire_removed_features().await
        })
        .await;
    contention
        .waits("rewrite saved paths", |store| async move {
            store.normalize_verbatim_root_paths().await
        })
        .await;
    contention.finish();
}
