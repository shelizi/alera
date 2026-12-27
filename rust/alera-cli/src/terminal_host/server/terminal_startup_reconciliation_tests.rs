use std::collections::HashMap;

use alera_core::runtime::{
    Project, ProjectKind, Workspace, WorkspaceKind, WorkspaceStatus, WorkspaceTabRecord,
};
use chrono::Utc;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use super::super::actor_test_harness::test_actor;
use crate::terminal_host::resources::seal_shell_process;

fn tab(id: &str, payload: Value) -> WorkspaceTabRecord {
    let now = Utc::now();
    WorkspaceTabRecord {
        id: id.into(),
        workspace_id: "workspace".into(),
        kind: "terminal".into(),
        title: "Terminal".into(),
        created_at: now,
        updated_at: now,
        payload,
    }
}

/// Publishes a worker record that names this test process, so it counts as
/// alive while nothing listens for a Host.
fn publish_unreachable_worker(runtime_dir: &std::path::Path, session_id: &str, tab_id: &str) {
    let this = seal_shell_process(std::process::id()).expect("test process is alive");
    let registry = runtime_dir.join("pty-workers");
    std::fs::create_dir_all(&registry).unwrap();
    let name = hex::encode(Sha256::digest(session_id.as_bytes()));
    let path = registry.join(format!("{name}.json"));
    std::fs::write(
        &path,
        json!({
            "schemaVersion": 2,
            "sessionId": session_id,
            "workspaceId": "workspace",
            "tabId": tab_id,
            "workingDirectory": ".",
            "workerPid": std::process::id(),
            "workerStartTime": this.start_time,
            "shellPid": std::process::id(),
            "port": 1,
            "token": "00000000-0000-0000-0000-000000000000"
        })
        .to_string(),
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&registry, std::fs::Permissions::from_mode(0o700)).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
    }
}

#[tokio::test]
async fn startup_keeps_running_terminals_it_cannot_reach_and_starts_no_opened_ones() {
    let dir = tempfile::tempdir().unwrap();
    let mut actor = test_actor(&dir, HashMap::new(), HashMap::new()).await;
    let now = Utc::now();
    actor
        .runtime_store
        .upsert_project(Project {
            id: "project".into(),
            name: "Fixture".into(),
            repo_path: dir.path().to_string_lossy().into_owned(),
            created_at: now,
            updated_at: now,
            kind: ProjectKind::GitRepository,
        })
        .await
        .unwrap();
    actor
        .runtime_store
        .upsert_workspace(Workspace {
            id: "workspace".into(),
            instance_id: "workspace-instance".into(),
            host_id: "local".into(),
            project_id: "project".into(),
            name: "Main".into(),
            branch: None,
            path: dir.path().to_string_lossy().into_owned(),
            created_at: now,
            updated_at: now,
            kind: WorkspaceKind::Main,
            status: WorkspaceStatus::Active,
            source_branch: None,
            reuses_existing_branch: false,
            is_pinned: false,
            tag_ids: vec![],
            tag_names: vec![],
            section_id: None,
            parent_workspace_id: None,
            child_count: 0,
            archived_at: None,
        })
        .await
        .unwrap();
    // The command is no Agent, so nothing else would keep this tab.
    let launched = tab(
        "launched",
        json!({"spawnOnCreate": true, "initialCommand": "top"}),
    );
    let opened = tab("opened", json!({"terminalSessionId": "opened-session"}));
    let ended = tab("ended", json!({"terminalSessionId": "ended-session"}));
    for tab in [launched, opened, ended] {
        actor.runtime_store.upsert_workspace_tab(tab).await.unwrap();
    }
    publish_unreachable_worker(dir.path(), "launched", "launched");
    publish_unreachable_worker(dir.path(), "opened-session", "opened");

    actor.restore_terminals_at_startup().await;

    for id in ["launched", "opened", "ended"] {
        assert!(
            actor
                .runtime_store
                .find_workspace_tab(id)
                .await
                .unwrap()
                .is_some(),
            "{id} was removed"
        );
    }
    assert!(actor.sessions.is_empty(), "no shell may be started here");
}
