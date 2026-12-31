#![cfg(test)]
//! Operation-contract coverage for `workspace.*` requests: the matrix in
//! `docs/workspace-operation-contract.md` names the replay and recovery
//! guarantees each operation keeps. These tests pin the cells the managed
//! workspace and section suites do not already cover.

use std::collections::HashMap;

use alera_core::runtime::WorkbenchLayoutRecord;
use serde_json::json;

use super::actor_test_harness::{local_client, test_actor};
use super::runtime_mutations::{run_runtime_mutation, RuntimeMutationRequest};
use crate::terminal_host::client::ClientHandle;
use crate::terminal_host::host_error::HostError;

#[tokio::test]
async fn workspace_remove_is_idempotent_for_retries() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = tempfile::tempdir().unwrap();
    let actor = test_actor(&dir, HashMap::new(), HashMap::new()).await;
    let registration = crate::project_management::register_project(
        &actor.runtime_store,
        project_dir.path().to_str().unwrap(),
        Some("Demo"),
    )
    .await
    .unwrap();
    let workspace_id = registration.main_workspace.id.clone();

    for _ in 0..2 {
        let outcome = run_runtime_mutation(
            actor.runtime_store.clone(),
            RuntimeMutationRequest::RemoveWorkspace {
                workspace_id: workspace_id.clone(),
                cascade_tabs: true,
            },
        )
        .await;
        assert!(
            outcome.result.is_ok(),
            "repeated workspace.remove should stay a no-op success"
        );
    }
}

#[tokio::test]
async fn workspace_sleep_is_idempotent_for_retries() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = tempfile::tempdir().unwrap();
    let actor = test_actor(&dir, HashMap::new(), HashMap::new()).await;
    let registration = crate::project_management::register_project(
        &actor.runtime_store,
        project_dir.path().to_str().unwrap(),
        Some("Demo"),
    )
    .await
    .unwrap();
    let workspace_id = registration.main_workspace.id.clone();

    for _ in 0..2 {
        let outcome = run_runtime_mutation(
            actor.runtime_store.clone(),
            RuntimeMutationRequest::SleepWorkspace {
                workspace_id: workspace_id.clone(),
            },
        )
        .await;
        assert!(
            outcome.result.is_ok(),
            "repeated workspace.sleep should stay a no-op success"
        );
    }
}

#[tokio::test]
async fn workspace_archive_preserves_worktree_and_is_replay_safe() {
    use alera_core::runtime::{WorkspaceKind, WorkspaceTabRecord};
    let dir = tempfile::tempdir().unwrap();
    let project_dir = tempfile::tempdir().unwrap();
    let actor = test_actor(&dir, HashMap::new(), HashMap::new()).await;
    let store = &actor.runtime_store;
    let registration = crate::project_management::register_project(
        store, project_dir.path().to_str().unwrap(), Some("Archive test"),
    ).await.unwrap();
    let main = registration.main_workspace;
    assert!(run_runtime_mutation(store.clone(), RuntimeMutationRequest::ArchiveWorkspace {
        workspace_id: main.id.clone(),
    }).await.result.is_err());
    assert!(store.find_workspace(&main.id).await.unwrap().unwrap().archived_at.is_none());

    let mut linked = main.clone();
    linked.id = "linked-archive".into();
    linked.instance_id = "linked-archive-instance".into();
    linked.kind = WorkspaceKind::Linked;
    linked.branch = Some("feature/archive".into());
    linked.is_pinned = true;
    let linked_dir = dir.path().join("linked");
    std::fs::create_dir_all(&linked_dir).unwrap();
    let file = linked_dir.join("keep.txt");
    std::fs::write(&file, "preserve me").unwrap();
    linked.path = linked_dir.to_string_lossy().into_owned();
    store.upsert_workspace(linked.clone()).await.unwrap();
    let now = chrono::Utc::now();
    let mut tab = WorkspaceTabRecord {
        id:"archive-tab".into(), workspace_id:linked.id.clone(), kind:"terminal".into(),
        title:"Saved terminal".into(), payload:json!({}), created_at:now, updated_at:now,
    };
    store.upsert_workspace_tab(tab.clone()).await.unwrap();
    store.upsert_workbench_layout(WorkbenchLayoutRecord {
        workspace_id:linked.id.clone(), data:json!({}),
    }).await.unwrap();
    let archive = || RuntimeMutationRequest::ArchiveWorkspace { workspace_id:linked.id.clone() };
    let first = run_runtime_mutation(store.clone(), archive()).await.result.unwrap();
    assert_eq!(first.response["archived"], true);
    let archived = store.find_workspace(&linked.id).await.unwrap().unwrap();
    assert!(archived.archived_at.is_some());
    assert_eq!(archived.branch, linked.branch);
    assert_eq!(archived.path, linked.path);
    assert!(archived.is_pinned);
    assert!(store.list_workspace_tabs(&linked.id).await.unwrap().is_empty());
    assert!(store.find_workbench_layout(&linked.id).await.unwrap().is_none());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "preserve me");

    // A delayed duplicate must not delete a subsequently registered Tab.
    tab.id = "late-tab".into();
    store.upsert_workspace_tab(tab).await.unwrap();
    assert!(run_runtime_mutation(store.clone(), archive()).await.result.is_ok());
    assert!(store.find_workspace_tab("late-tab").await.unwrap().is_some());
    assert_eq!(store.find_workspace(&linked.id).await.unwrap().unwrap().archived_at, archived.archived_at);
    let restored = store.set_workspace_archived(&linked.id, false).await.unwrap();
    assert!(restored.archived_at.is_none());
    assert_eq!(restored.branch, linked.branch);
    assert_eq!(restored.path, linked.path);
    assert!(restored.is_pinned);
}

#[tokio::test]
async fn workspace_rename_persists_when_change_broadcast_fails_then_restart_resyncs() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = tempfile::tempdir().unwrap();
    let (handle, responses) = ClientHandle::test_channels();
    // The disconnected control receiver makes the post-commit broadcast fail.
    drop(responses);
    let mut actor = test_actor(
        &dir,
        HashMap::from([(1, local_client(handle))]),
        HashMap::new(),
    )
    .await;
    let registration = crate::project_management::register_project(
        &actor.runtime_store,
        project_dir.path().to_str().unwrap(),
        Some("Demo"),
    )
    .await
    .unwrap();
    let workspace_id = registration.main_workspace.id.clone();

    actor
        .handle_line(
            1,
            json!({
                "id": 1,
                "type": "workspace.rename",
                "payload": {"workspaceId": workspace_id, "name": "Renamed"}
            })
            .to_string(),
        )
        .await;

    let committed = actor
        .runtime_store
        .find_workspace(&workspace_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(committed.name, "Renamed");

    drop(actor);
    let restarted = test_actor(&dir, HashMap::new(), HashMap::new()).await;
    let resynced = restarted
        .runtime_store
        .find_workspace(&workspace_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(resynced.name, "Renamed");
}

#[tokio::test]
async fn layout_upsert_last_write_wins_for_the_same_workspace() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = tempfile::tempdir().unwrap();
    let actor = test_actor(&dir, HashMap::new(), HashMap::new()).await;
    let registration = crate::project_management::register_project(
        &actor.runtime_store,
        project_dir.path().to_str().unwrap(),
        Some("Demo"),
    )
    .await
    .unwrap();
    let workspace_id = registration.main_workspace.id.clone();

    for marker in ["first", "second"] {
        actor
            .runtime_store
            .upsert_workbench_layout(WorkbenchLayoutRecord {
                workspace_id: workspace_id.clone(),
                data: json!({ "marker": marker }),
            })
            .await
            .unwrap();
    }

    let layout = actor
        .runtime_store
        .find_workbench_layout(&workspace_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(layout.data["marker"], "second");
}

#[tokio::test]
async fn workspace_tag_create_rejects_case_insensitive_duplicate_names() {
    let dir = tempfile::tempdir().unwrap();
    let (handle, _responses) = ClientHandle::test_channels();
    let mut actor = test_actor(
        &dir,
        HashMap::from([(1, local_client(handle))]),
        HashMap::new(),
    )
    .await;

    let first = actor
        .workspace_tag_request(1, "workspaceTag.create", &json!({ "name": "Urgent" }))
        .await
        .unwrap();
    let first_id = first["id"].as_str().unwrap().to_string();

    let duplicate = actor
        .workspace_tag_request(1, "workspaceTag.create", &json!({ "name": "Urgent" }))
        .await;
    match duplicate {
        Err(HostError::Conflict { code, details, .. }) => {
            assert_eq!(code, "workspace_tag_name_conflict");
            assert_eq!(details["name"], "Urgent");
            assert_eq!(details["existingTagId"].as_str(), Some(first_id.as_str()));
        }
        other => panic!("expected a typed tag-name conflict, got {other:?}"),
    }

    let different_case = actor
        .workspace_tag_request(1, "workspaceTag.create", &json!({ "name": "urgent" }))
        .await;
    match different_case {
        Err(HostError::Conflict { code, .. }) => {
            assert_eq!(code, "workspace_tag_name_conflict");
        }
        other => panic!("expected a case-insensitive tag-name conflict, got {other:?}"),
    }

    let other = actor
        .workspace_tag_request(1, "workspaceTag.create", &json!({ "name": "Review" }))
        .await
        .unwrap();
    assert_eq!(other["name"], "Review");
    assert_eq!(actor.runtime_store.list_tags().await.unwrap().len(), 2);
}
