//! Shared project and workspace rows for mobile workspace tests.
//!
//! Callers share the ids, names and empty fields. The checkout path is the
//! only value that changes.

use std::path::Path;

use alera_core::runtime::{
    Project, ProjectKind, RuntimeStore, Workspace, WorkspaceKind, WorkspaceStatus, LOCAL_HOST_ID,
};

/// Inserts project `p` and main workspace `ws`, both rooted at `path`.
pub(super) async fn register_main_workspace(store: &RuntimeStore, path: &Path) {
    let now = chrono::Utc::now();
    let owned = path.to_string_lossy().into_owned();
    store
        .upsert_project(Project {
            id: "p".into(),
            name: "Project".into(),
            repo_path: owned.clone(),
            created_at: now,
            updated_at: now,
            kind: ProjectKind::GitRepository,
        })
        .await
        .unwrap();
    store
        .upsert_workspace(Workspace {
            id: "ws".into(),
            instance_id: "instance".into(),
            host_id: LOCAL_HOST_ID.into(),
            project_id: "p".into(),
            name: "Workspace".into(),
            branch: None,
            path: owned,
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
}
