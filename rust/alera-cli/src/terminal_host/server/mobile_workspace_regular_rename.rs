use super::{
    HostError, HostResult, MobileWorkspaceFileOperation, known_workspace_paths,
    open_validated_mobile_workspace_root, require_string_key, spawn_blocking_workspace,
    workspace_file_error, workspace_for_mobile_file_request, mobile_workspace_content_index,
};
use alera_core::runtime::{RuntimeStore, WorkspaceStatus};
use alera_core::workspace_files::{
    RegularRenameReview, WorkspaceFileRoot, review_regular_file_rename, rename_regular_file_from_root,
    review_regular_file_source, review_regular_file_move, move_regular_file_from_root,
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
    let selecting = operation == WorkspaceRegularMoveSelect;
    let moving = matches!(operation, WorkspaceRegularMoveReview | WorkspaceRegularMove);
    let applying = matches!(operation, WorkspaceRegularRename | WorkspaceRegularMove);
    let target = if selecting {
        String::new()
    } else if moving {
        payload.get("destinationDirectory").and_then(Value::as_str)
            .ok_or_else(|| HostError::format("Missing destinationDirectory"))?.to_owned()
    } else {
        require_string_key(payload, "newName")?
    };
    let source_token = if operation == WorkspaceRegularMoveReview {
        Some(require_string_key(payload, "sourceToken")?)
    } else { None };
    let expected = if applying {
        if payload.get("confirmed") != Some(&Value::Bool(true)) {
            return Err(HostError::format("File relocation requires explicit confirmation"));
        }
        Some(require_string_key(payload, "expectedToken")?)
    } else { None };
    let roots = known_workspace_paths(store).await?;
    spawn_blocking_workspace("Reviewed regular file relocation", move || {
        let root = open_validated_mobile_workspace_root(&workspace.path, roots)?;
        if selecting {
            let reviewed = review_regular_file_source(&root, &path).map_err(workspace_file_error)?;
            let current = token(&root, &workspace.instance_id, &path, "move-source", &reviewed);
            return Ok(json!({"workspaceId":workspace.id,"relativePath":path,
                "sizeBytes":reviewed.size_bytes,"token":current}));
        }
        let reviewed = if moving {
            review_regular_file_move(&root, &path, &target)
        } else {
            review_regular_file_rename(&root, &path, &target)
        }.map_err(workspace_file_error)?;
        if let Some(source_token) = source_token {
            // Bind the destination review to the originally selected source,
            // without hashing the entire file a second time at review.
            let mut source = reviewed.clone();
            source.destination.clear();
            if token(&root, &workspace.instance_id, &path, "move-source", &source) != source_token {
                return Err(HostError::state("Cut source changed; select the file again"));
            }
        }
        let current = token(&root, &workspace.instance_id, &path, if moving { "move" } else { "rename" }, &reviewed);
        if let Some(expected) = expected {
            if current != expected {
                return Err(HostError::state("Workspace or file changed; review relocation again"));
            }
            let destination = if moving {
                move_regular_file_from_root(&root, &path, &target, &reviewed)
            } else {
                rename_regular_file_from_root(&root, &path, &target, &reviewed)
            }.map_err(workspace_file_error)?;
            mobile_workspace_content_index::note_written_path(root.canonical_path(), &path);
            mobile_workspace_content_index::note_written_path(root.canonical_path(), &destination);
            Ok(json!({"workspaceId":workspace.id,"relativePath":path,"destination":destination,
                "token":current,"renamed":!moving,"moved":moving}))
        } else {
            Ok(json!({"workspaceId":workspace.id,"relativePath":path,"destination":reviewed.destination,
                "sizeBytes":reviewed.size_bytes,"token":current}))
        }
    }).await
}
