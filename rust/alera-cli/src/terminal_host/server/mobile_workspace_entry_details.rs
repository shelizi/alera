//! Read-only workspace entry metadata. No arbitrary cwd or shell execution.
use super::{
    HostError, HostResult, known_workspace_paths, mobile_workspace_directory_relocate,
    open_validated_mobile_workspace_root, require_string_key, spawn_blocking_workspace,
    workspace_file_error, workspace_for_mobile_file_request,
};
use alera_core::runtime::{RuntimeStore, WorkspaceStatus};
use alera_core::workspace_files::inspect_workspace_entry_details;
use serde_json::{Value, json};

static FOLDER_DETAILS_GATE: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub(super) async fn handle(store: &RuntimeStore, payload: &Value) -> HostResult<Value> {
    if payload.get("cwd").is_some() {
        return Err(HostError::format(
            "Entry details require a registered workspace",
        ));
    }
    let workspace = workspace_for_mobile_file_request(store, payload).await?;
    if workspace.status != WorkspaceStatus::Active || workspace.archived_at.is_some() {
        return Err(HostError::state("Select an active workspace"));
    }
    let path = require_string_key(payload, "relativePath")?;
    if path.is_empty()
        || path.len() > 4096
        || path.split('/').any(|part| {
            part.is_empty()
                || part == "."
                || part == ".."
                || part
                    .chars()
                    .any(|c| c.is_control() || matches!(c, '\\' | ':'))
        })
    {
        return Err(HostError::format("Invalid entry details path"));
    }
    let directory = payload
        .get("isDirectory")
        .and_then(Value::as_bool)
        .ok_or_else(|| HostError::format("Missing isDirectory"))?;
    let hidden = payload
        .get("includeHidden")
        .and_then(Value::as_bool)
        .ok_or_else(|| HostError::format("Missing includeHidden"))?;
    let contents = payload
        .get("calculateContents")
        .and_then(Value::as_bool)
        .ok_or_else(|| HostError::format("Missing calculateContents"))?;
    if contents && !directory {
        return Err(HostError::format("Only folders have contents"));
    }
    let roots = known_workspace_paths(store).await?;
    spawn_blocking_workspace("Workspace entry details", move || {
        let _guard = if contents {
            Some(
                FOLDER_DETAILS_GATE
                    .try_lock()
                    .map_err(|_| HostError::state("Another folder size calculation is running"))?,
            )
        } else {
            None
        };
        let root = open_validated_mobile_workspace_root(&workspace.path, roots.clone())?;
        mobile_workspace_directory_relocate::check_registered_boundaries(&root, &roots, &path, "")?;
        let details = inspect_workspace_entry_details(&root, &path, directory, hidden, contents)
            .map_err(workspace_file_error)?;
        Ok(json!({"workspaceId":workspace.id,"details":details}))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use alera_core::runtime::{LOCAL_HOST_ID, Project, ProjectKind, Workspace, WorkspaceKind};
    #[tokio::test]
    async fn registered_entry_details_are_scoped_read_only_and_calculated_on_demand() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("workspace");
        std::fs::create_dir_all(root.join("data/empty")).unwrap();
        std::fs::write(root.join("data/file.bin"), [0, 255, 128]).unwrap();
        std::fs::write(root.join("data/.hidden"), b"hidden").unwrap();
        let store = RuntimeStore::open_for_test(&dir.path().join("runtime"))
            .await
            .unwrap();
        let now = chrono::Utc::now();
        store
            .upsert_project(Project {
                id: "p".into(),
                name: "Project".into(),
                repo_path: root.to_string_lossy().into_owned(),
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
                path: root.to_string_lossy().into_owned(),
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

        let mut payload = json!({"workspaceId":"ws","relativePath":"data","isDirectory":true,
            "includeHidden":false,"calculateContents":false});
        let lazy = handle(&store, &payload).await.unwrap();
        assert_eq!(lazy["workspaceId"], "ws");
        assert_eq!(lazy["details"]["relativePath"], "data");
        assert!(lazy["details"]["contents"].is_null());
        assert_eq!(
            std::path::Path::new(lazy["details"]["absolutePath"].as_str().unwrap()),
            dunce::canonicalize(root.join("data")).unwrap()
        );
        payload["calculateContents"] = json!(true);
        let full = handle(&store, &payload).await.unwrap();
        assert_eq!(full["details"]["contents"]["totalBytes"], 3);
        assert_eq!(full["details"]["contents"]["files"], 1);
        assert_eq!(full["details"]["contents"]["folders"], 1);
        assert_eq!(full["details"]["contents"]["excludedEntries"], 1);
        assert!(full["details"]["contents"]["limit"].is_null());
        let mut bad = payload.clone();
        bad["relativePath"] = json!("../runtime");
        assert!(handle(&store, &bad).await.is_err());
        bad = payload.clone();
        bad["cwd"] = json!(root.to_string_lossy());
        assert!(handle(&store, &bad).await.is_err());
        bad = payload.clone();
        bad["workspaceId"] = json!("unknown");
        assert!(handle(&store, &bad).await.is_err());
        bad = payload.clone();
        bad["isDirectory"] = json!(false);
        assert!(handle(&store, &bad).await.is_err());
        let child = store.find_workspace("ws").await.unwrap().unwrap();
        store
            .upsert_workspace(Workspace {
                id: "child".into(),
                instance_id: "child-instance".into(),
                path: root.join("data/empty").to_string_lossy().into_owned(),
                name: "Nested".into(),
                ..child
            })
            .await
            .unwrap();
        assert!(handle(&store, &payload).await.is_err());
        assert_eq!(
            std::fs::read(root.join("data/file.bin")).unwrap(),
            [0, 255, 128]
        );
    }
}
