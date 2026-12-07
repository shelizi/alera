use super::{
    HostError, HostResult, MobileWorkspaceFileOperation, known_workspace_paths,
    open_validated_mobile_workspace_root, require_string_key, spawn_blocking_workspace,
    workspace_file_error, workspace_for_mobile_file_request, mobile_workspace_content_index,
};
use alera_core::runtime::{RuntimeStore, WorkspaceStatus};
use alera_core::workspace_files::{
    RegularRenameReview, WorkspaceFileRoot, review_regular_file_rename, rename_regular_file_from_root,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

fn token(root: &WorkspaceFileRoot, instance: &str, path: &str, observed: &RegularRenameReview) -> String {
    let snapshot = json!([root.canonical_path().to_string_lossy(), instance, path,
        observed.destination, observed.sha256, observed.size_bytes,
        format!("{:?}", observed.modified), format!("{:?}", observed.created)]);
    hex::encode(Sha256::digest(snapshot.to_string().as_bytes()))
}

pub(super) async fn handle(store: &RuntimeStore, operation: MobileWorkspaceFileOperation, payload: &Value) -> HostResult<Value> {
    let workspace = workspace_for_mobile_file_request(store, payload).await?;
    if workspace.status != WorkspaceStatus::Active || workspace.archived_at.is_some() {
        return Err(HostError::state("Select an active workspace"));
    }
    let path = require_string_key(payload, "relativePath")?;
    let name = require_string_key(payload, "newName")?;
    let expected = if operation == MobileWorkspaceFileOperation::WorkspaceRegularRename {
        if payload.get("confirmed") != Some(&Value::Bool(true)) {
            return Err(HostError::format("Rename requires explicit confirmation"));
        }
        Some(require_string_key(payload, "expectedToken")?)
    } else { None };
    let roots = known_workspace_paths(store).await?;
    spawn_blocking_workspace("Reviewed regular file rename", move || {
        let root = open_validated_mobile_workspace_root(&workspace.path, roots)?;
        let reviewed = review_regular_file_rename(&root, &path, &name).map_err(workspace_file_error)?;
        let current = token(&root, &workspace.instance_id, &path, &reviewed);
        if let Some(expected) = expected {
            if current != expected {
                return Err(HostError::state("Workspace or file changed; review rename again"));
            }
            let destination = rename_regular_file_from_root(&root, &path, &name, &reviewed)
                .map_err(workspace_file_error)?;
            mobile_workspace_content_index::note_written_path(root.canonical_path(), &path);
            mobile_workspace_content_index::note_written_path(root.canonical_path(), &destination);
            Ok(json!({"workspaceId":workspace.id,"relativePath":path,"destination":destination,
                "token":current,"renamed":true}))
        } else {
            Ok(json!({"workspaceId":workspace.id,"relativePath":path,"destination":reviewed.destination,
                "sizeBytes":reviewed.size_bytes,"token":current}))
        }
    }).await
}
