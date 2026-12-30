use super::{
    HostError, HostResult, MobileWorkspaceFileOperation, known_workspace_paths,
    open_validated_mobile_workspace_root, require_string_key, spawn_blocking_workspace,
    workspace_file_error, workspace_for_mobile_file_request, mobile_workspace_content_index,
};
use alera_core::runtime::{RuntimeStore, WorkspaceStatus};
use alera_core::workspace_files::{
    RegularRenameReview, WorkspaceFileRoot, review_regular_file_rename, rename_regular_file_from_root,
    review_regular_file_source, review_regular_file_move, move_regular_file_from_root,
    review_regular_copy_source, review_regular_file_copy, copy_regular_file_from_root,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

fn token(root: &WorkspaceFileRoot, instance: &str, path: &str, purpose: &str, observed: &RegularRenameReview) -> String {
    let snapshot = json!([root.canonical_path().to_string_lossy(), instance, path, purpose,
        observed.destination, observed.sha256, observed.size_bytes,
        format!("{:?}", observed.modified), format!("{:?}", observed.created), observed.identity_hash]);
    hex::encode(Sha256::digest(snapshot.to_string().as_bytes()))
}

pub(super) async fn handle(store: &RuntimeStore, operation: MobileWorkspaceFileOperation, payload: &Value) -> HostResult<Value> {
    use MobileWorkspaceFileOperation::*;
    let workspace = workspace_for_mobile_file_request(store, payload).await?;
    if workspace.status != WorkspaceStatus::Active || workspace.archived_at.is_some() {
        return Err(HostError::state("Select an active workspace"));
    }
    let path = require_string_key(payload, "relativePath")?;
    let copying = matches!(operation, WorkspaceRegularCopySelect | WorkspaceRegularCopyReview | WorkspaceRegularCopy);
    let selecting = matches!(operation, WorkspaceRegularMoveSelect | WorkspaceRegularCopySelect);
    let moving = matches!(operation, WorkspaceRegularMoveReview | WorkspaceRegularMove);
    let applying = matches!(operation, WorkspaceRegularRename | WorkspaceRegularMove | WorkspaceRegularCopy);
    let directory = if !selecting && (moving || copying) {
        payload.get("destinationDirectory").and_then(Value::as_str)
            .ok_or_else(|| HostError::format("Missing destinationDirectory"))?.to_owned()
    } else { String::new() };
    let name = if selecting || moving { String::new() } else { require_string_key(payload, "newName")? };
    let source_token = if matches!(operation, WorkspaceRegularMoveReview | WorkspaceRegularCopyReview) {
        Some(require_string_key(payload, "sourceToken")?)
    } else { None };
    let expected = if applying {
        if payload.get("confirmed") != Some(&Value::Bool(true)) {
            return Err(HostError::format("File operation requires explicit confirmation"));
        }
        Some(require_string_key(payload, "expectedToken")?)
    } else { None };
    let roots = known_workspace_paths(store).await?;
    spawn_blocking_workspace("Reviewed regular file operation", move || {
        let root = open_validated_mobile_workspace_root(&workspace.path, roots)?;
        let source_purpose = if copying { "copy-source" } else { "move-source" };
        if selecting {
            let reviewed = if copying { review_regular_copy_source(&root, &path) }
                else { review_regular_file_source(&root, &path) }.map_err(workspace_file_error)?;
            let current = token(&root, &workspace.instance_id, &path, source_purpose, &reviewed);
            return Ok(json!({"workspaceId":workspace.id,"relativePath":path,
                "sizeBytes":reviewed.size_bytes,"sha256":reviewed.sha256,"token":current}));
        }
        let reviewed = if copying {
            review_regular_file_copy(&root, &path, &directory, &name)
        } else if moving {
            review_regular_file_move(&root, &path, &directory)
        } else {
            review_regular_file_rename(&root, &path, &name)
        }.map_err(workspace_file_error)?;
        if let Some(source_token) = source_token {
            let mut source = reviewed.clone();
            source.destination.clear();
            if token(&root, &workspace.instance_id, &path, source_purpose, &source) != source_token {
                return Err(HostError::state("Selected source changed; select the file again"));
            }
        }
        let purpose = if copying { "copy" } else if moving { "move" } else { "rename" };
        let current = token(&root, &workspace.instance_id, &path, purpose, &reviewed);
        if let Some(expected) = expected {
            if current != expected {
                return Err(HostError::state("Workspace or file changed; review again"));
            }
            let destination = if copying {
                copy_regular_file_from_root(&root, &path, &directory, &name, &reviewed)
            } else if moving {
                move_regular_file_from_root(&root, &path, &directory, &reviewed)
            } else {
                rename_regular_file_from_root(&root, &path, &name, &reviewed)
            }.map_err(workspace_file_error)?;
            if !copying {
                mobile_workspace_content_index::note_written_path(root.canonical_path(), &path);
            }
            mobile_workspace_content_index::note_written_path(root.canonical_path(), &destination);
            Ok(json!({"workspaceId":workspace.id,"relativePath":path,"destination":destination,
                "token":current,"renamed":!moving && !copying,"moved":moving,"copied":copying}))
        } else {
            Ok(json!({"workspaceId":workspace.id,"relativePath":path,"destination":reviewed.destination,
                "sizeBytes":reviewed.size_bytes,"token":current}))
        }
    }).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use alera_core::runtime::{Workspace, WorkspaceKind, LOCAL_HOST_ID};

    #[tokio::test]
    async fn preview_copy_source_digest_is_bound_to_review_and_no_clobber() {
        let directory = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(&directory.path().join("runtime")).await.unwrap();
        let root = directory.path().join("workspace");
        std::fs::create_dir_all(root.join("archive")).unwrap();
        let root = dunce::canonicalize(root).unwrap();
        git2::Repository::init(&root).unwrap();
        let source = root.join("note.txt");
        let target = root.join("archive/copy.txt");
        std::fs::write(&source, b"alpha").unwrap();
        let now = chrono::Utc::now();
        store.upsert_workspace(Workspace {
            id: "preview-copy".into(),
            instance_id: "preview-copy-instance".into(),
            host_id: LOCAL_HOST_ID.into(),
            project_id: "project".into(),
            name: "Preview copy".into(),
            branch: None,
            path: root.to_string_lossy().into_owned(),
            created_at: now,
            updated_at: now,
            kind: WorkspaceKind::Linked,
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
        }).await.unwrap();
        let selection_request = json!({
            "workspaceId": "preview-copy", "relativePath": "note.txt"
        });
        let review_request = |selected: &Value| json!({
            "workspaceId": "preview-copy", "relativePath": "note.txt",
            "destinationDirectory": "archive", "newName": "copy.txt",
            "sourceToken": selected["token"],
        });
        let apply_request = |reviewed: &Value| json!({
            "workspaceId": "preview-copy", "relativePath": "note.txt",
            "destinationDirectory": "archive", "newName": "copy.txt",
            "expectedToken": reviewed["token"], "confirmed": true,
        });
        let selected = handle(&store, MobileWorkspaceFileOperation::WorkspaceRegularCopySelect, &selection_request).await.unwrap();
        assert_eq!(selected["sha256"], hex::encode(Sha256::digest(b"alpha")));
        assert_eq!(selected["sizeBytes"], 5);
        std::fs::write(&source, b"bravo").unwrap();
        assert!(handle(&store, MobileWorkspaceFileOperation::WorkspaceRegularCopyReview, &review_request(&selected)).await.is_err());
        assert!(!target.exists());
        let selected = handle(&store, MobileWorkspaceFileOperation::WorkspaceRegularCopySelect, &selection_request).await.unwrap();
        assert_eq!(selected["sha256"], hex::encode(Sha256::digest(b"bravo")));
        let reviewed = handle(&store, MobileWorkspaceFileOperation::WorkspaceRegularCopyReview, &review_request(&selected)).await.unwrap();
        std::fs::write(&source, b"alpha").unwrap();
        assert!(handle(&store, MobileWorkspaceFileOperation::WorkspaceRegularCopy, &apply_request(&reviewed)).await.is_err());
        assert!(!target.exists());
        let selected = handle(&store, MobileWorkspaceFileOperation::WorkspaceRegularCopySelect, &selection_request).await.unwrap();
        let reviewed = handle(&store, MobileWorkspaceFileOperation::WorkspaceRegularCopyReview, &review_request(&selected)).await.unwrap();
        std::fs::write(&target, b"occupied").unwrap();
        assert!(handle(&store, MobileWorkspaceFileOperation::WorkspaceRegularCopy, &apply_request(&reviewed)).await.is_err());
        assert_eq!(std::fs::read(&target).unwrap(), b"occupied");
        std::fs::remove_file(&target).unwrap();
        let reviewed = handle(&store, MobileWorkspaceFileOperation::WorkspaceRegularCopyReview, &review_request(&selected)).await.unwrap();
        let receipt = handle(&store, MobileWorkspaceFileOperation::WorkspaceRegularCopy, &apply_request(&reviewed)).await.unwrap();
        assert_eq!(receipt["destination"], "archive/copy.txt");
        assert_eq!(receipt["copied"], true);
        assert_eq!(std::fs::read(&source).unwrap(), b"alpha");
        assert_eq!(std::fs::read(&target).unwrap(), b"alpha");
    }
}
