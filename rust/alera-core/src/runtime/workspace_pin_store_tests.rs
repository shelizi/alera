use chrono::Utc;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use sqlx::Row;

use super::super::{
    Project, ProjectKind, RuntimeStore, Workspace, WorkspaceKind, WorkspaceStatus, LOCAL_HOST_ID,
    RUNTIME_DATABASE_FILE_NAME,
};

async fn store() -> (tempfile::TempDir, RuntimeStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
    (dir, store)
}

fn project(id: &str) -> Project {
    let now = Utc::now();
    Project {
        id: id.to_string(),
        name: id.to_string(),
        repo_path: format!("/tmp/{id}"),
        created_at: now,
        updated_at: now,
        kind: ProjectKind::GitRepository,
    }
}

fn workspace(id: &str, project_id: &str) -> Workspace {
    let now = Utc::now();
    Workspace {
        id: id.to_string(),
        instance_id: format!("inst-{id}"),
        host_id: LOCAL_HOST_ID.to_string(),
        project_id: project_id.to_string(),
        name: id.to_string(),
        branch: Some("main".to_string()),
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
        parent_workspace_id: None,
        section_id: None,
        child_count: 0,
        archived_at: None,
    }
}

#[tokio::test]
async fn workspace_pin_roundtrip_is_idempotent_and_preserves_recency() {
    let (_dir, store) = store().await;
    store.upsert_project(project("p")).await.unwrap();
    let original = store.upsert_workspace(workspace("w", "p")).await.unwrap();

    let pinned = store.set_workspace_pinned("w", true).await.unwrap();
    let pinned_again = store.set_workspace_pinned("w", true).await.unwrap();
    let unpinned = store.set_workspace_pinned("w", false).await.unwrap();

    assert!(pinned.is_pinned);
    assert!(pinned_again.is_pinned);
    assert!(!unpinned.is_pinned);
    assert_eq!(pinned.updated_at, original.updated_at);
    assert_eq!(unpinned.updated_at, original.updated_at);
    assert!(store
        .set_workspace_pinned("missing", true)
        .await
        .unwrap_err()
        .to_string()
        .contains("workspace not found"));
}

#[tokio::test]
async fn workspace_archive_roundtrip_persists_timestamp() {
    let (_dir, store) = store().await;
    store.upsert_project(project("p")).await.unwrap();
    let original = store.upsert_workspace(workspace("w", "p")).await.unwrap();
    assert!(original.archived_at.is_none());

    let archived_at = Utc::now();
    let mut archived = original.clone();
    archived.archived_at = Some(archived_at);
    let stored = store.upsert_workspace(archived).await.unwrap();
    assert_eq!(
        stored.archived_at.map(|ts| ts.timestamp_millis()),
        Some(archived_at.timestamp_millis())
    );

    // Archived rows stay in the listing with `status` untouched so reconcile
    // keeps seeing the on-disk worktree instead of re-registering it.
    let listed = store.list_workspaces("p").await.unwrap();
    let listed_workspace = listed.iter().find(|w| w.id == "w").unwrap();
    assert!(listed_workspace.archived_at.is_some());
    assert_eq!(listed_workspace.status, WorkspaceStatus::Active);

    let mut restored = stored.clone();
    restored.archived_at = None;
    let restored = store.upsert_workspace(restored).await.unwrap();
    assert!(restored.archived_at.is_none());
}

#[tokio::test]
async fn direct_archive_toggle_keeps_tags_pinning_and_branch() {
    let (_dir, store) = store().await;
    store.upsert_project(project("p")).await.unwrap();
    store.upsert_workspace(workspace("w", "p")).await.unwrap();
    store.set_workspace_pinned("w", true).await.unwrap();
    let archived = store.set_workspace_archived("w", true).await.unwrap();
    assert!(archived.archived_at.is_some());
    assert!(archived.is_pinned);
    assert_eq!(archived.branch.as_deref(), Some("main"));
    let restored = store.set_workspace_archived("w", false).await.unwrap();
    assert!(restored.archived_at.is_none());
    assert!(restored.is_pinned);
    assert!(store.set_workspace_archived("missing", true).await.is_err());
}

#[tokio::test]
async fn auto_archive_only_idle_unpinned_linked_workspaces_without_tabs() {
    use super::super::WorkspaceTabRecord;
    let (_dir, store) = store().await;
    store.upsert_project(project("p")).await.unwrap();
    store.set_auto_archive_workspaces_after_days(7).await.unwrap();
    let now = Utc::now();
    let old = now - chrono::Duration::days(14);
    for id in ["idle", "pinned", "main", "active", "tabbed", "recent"] {
        let mut w = workspace(id, "p");
        w.created_at = old;
        w.updated_at = if id == "recent" { now } else { old };
        w.is_pinned = id == "pinned";
        if id == "main" { w.kind = WorkspaceKind::Main; }
        store.upsert_workspace(w).await.unwrap();
    }
    store.record_workspace_activity("active", now).await.unwrap();
    store.upsert_workspace_tab(WorkspaceTabRecord {
        id: "tab".into(), workspace_id: "tabbed".into(), kind: "terminal".into(),
        title: "Preserve".into(), payload: serde_json::json!({}), created_at: old, updated_at: old,
    }).await.unwrap();
    assert!(!store.archive_idle_workspace_if_safe("idle", 30, now).await.unwrap());
    assert!(!store.archive_idle_workspace_if_safe("idle", 0, now).await.unwrap());
    for id in ["pinned", "main", "active", "tabbed", "recent"] {
        assert!(!store.archive_idle_workspace_if_safe(id, 7, now).await.unwrap(), "{id}");
        assert!(store.find_workspace(id).await.unwrap().unwrap().archived_at.is_none());
    }
    assert!(store.archive_idle_workspace_if_safe("idle", 7, now).await.unwrap());
    assert!(!store.archive_idle_workspace_if_safe("idle", 7, now).await.unwrap());
    assert!(store.find_workspace_tab("tab").await.unwrap().is_some());
    let archived = store.find_workspace("idle").await.unwrap().unwrap();
    assert_eq!(archived.branch.as_deref(), Some("main"));
    assert_eq!(archived.status, WorkspaceStatus::Active);
    assert!(archived.archived_at.is_some());
}

#[tokio::test]
async fn workspace_pin_column_is_added_to_legacy_runtime_databases() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(RUNTIME_DATABASE_FILE_NAME);
    let pool = SqlitePoolOptions::new()
        .connect_with(
            SqliteConnectOptions::new()
                .filename(path)
                .create_if_missing(true),
        )
        .await
        .unwrap();
    sqlx::query(
        "CREATE TABLE workspaces (
            id TEXT PRIMARY KEY,
            instanceId TEXT NOT NULL,
            hostId TEXT NOT NULL,
            projectId TEXT NOT NULL,
            name TEXT NOT NULL,
            branch TEXT,
            path TEXT NOT NULL,
            createdAt TEXT NOT NULL,
            updatedAt TEXT NOT NULL,
            kind TEXT NOT NULL,
            status TEXT NOT NULL,
            sourceBranch TEXT,
            reusesExistingBranch INTEGER NOT NULL DEFAULT 0
        )",
    )
    .execute(&pool)
    .await
    .unwrap();
    pool.close().await;

    let store = RuntimeStore::open(dir.path()).await.unwrap();
    let columns = sqlx::query("PRAGMA table_info(workspaces)")
        .fetch_all(store.pool())
        .await
        .unwrap();

    assert!(columns.iter().any(|row| {
        row.try_get::<String, _>("name")
            .is_ok_and(|name| name == "isPinned")
    }));
    assert!(columns.iter().any(|row| {
        row.try_get::<String, _>("name")
            .is_ok_and(|name| name == "archivedAt")
    }));
}
