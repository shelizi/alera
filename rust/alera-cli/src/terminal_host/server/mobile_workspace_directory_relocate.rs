use super::{
    HostError, HostResult, MobileWorkspaceFileOperation, known_workspace_paths,
    open_validated_mobile_workspace_root, require_string_key, spawn_blocking_workspace,
    workspace_file_error, workspace_for_mobile_file_request, mobile_workspace_content_index,
};
use alera_core::runtime::{RuntimeStore, WorkspaceStatus};
use alera_core::workspace_files::{
    DirectoryRelocationReview, WorkspaceFileRoot, review_directory_relocation_source,
    review_directory_relocation, relocate_directory_from_root,
    DirectoryCopyReview, review_directory_copy_source, review_directory_copy, copy_directory_from_root,
    open_workspace_native_trash, review_native_trash_source, move_workspace_native_to_trash_with_cross_volume,
    list_workspace_native_trash, restore_workspace_native_from_trash_with_cross_volume, MAX_NATIVE_TRASH_RECORDS, MAX_NATIVE_TRASH_BYTES,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::Path;

fn token(root: &WorkspaceFileRoot, instance: &str, path: &str, reviewed: &DirectoryRelocationReview) -> String {
    let snapshot = json!([root.canonical_path().to_string_lossy(), instance, path, "directory-relocation",
        reviewed.destination, reviewed.entries, reviewed.tree_sha256, reviewed.identity_hash]);
    hex::encode(Sha256::digest(snapshot.to_string().as_bytes()))
}

fn path_key(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    #[cfg(windows)]
    let text = text.to_lowercase();
    text.trim_end_matches('/').to_owned()
}

fn contains(parent: &str, child: &str) -> bool {
    parent == child || child.strip_prefix(parent).is_some_and(|suffix| suffix.starts_with('/'))
}

pub(super) fn check_registered_boundaries(root: &WorkspaceFileRoot, roots: &[String], path: &str, destination: &str) -> HostResult<()> {
    let root_key = path_key(root.canonical_path());
    let source = path_key(&root.canonical_path().join(path));
    let target = path_key(&root.canonical_path().join(destination));
    for candidate in roots {
        let Ok(canonical) = dunce::canonicalize(candidate) else { continue };
        let nested = path_key(&canonical);
        if nested == root_key || !contains(&root_key, &nested) {
            continue;
        }
        if contains(&nested, &source) || contains(&source, &nested) ||
            (!destination.is_empty() && (contains(&nested, &target) || contains(&target, &nested))) {
            return Err(HostError::state("Directory overlaps another registered workspace"));
        }
    }
    Ok(())
}

pub(super) async fn handle(store: &RuntimeStore, operation: MobileWorkspaceFileOperation, payload: &Value) -> HostResult<Value> {
    use MobileWorkspaceFileOperation::*;
    if !cfg!(any(windows, target_os = "linux")) {
        return Err(HostError::state("Directory relocation is not supported on this Host"));
    }
    let workspace = workspace_for_mobile_file_request(store, payload).await?;
    if workspace.status != WorkspaceStatus::Active || workspace.archived_at.is_some() {
        return Err(HostError::state("Select an active workspace"));
    }
    let path = require_string_key(payload, "relativePath")?;
    let selecting = operation == WorkspaceDirectoryRelocateSelect;
    let applying = operation == WorkspaceDirectoryRelocate;
    let directory = if selecting { String::new() } else {
        payload.get("destinationDirectory").and_then(Value::as_str)
            .ok_or_else(|| HostError::format("Missing destinationDirectory"))?.to_owned()
    };
    let name = if selecting { String::new() } else { require_string_key(payload, "newName")? };
    let source_token = if operation == WorkspaceDirectoryRelocateReview {
        Some(require_string_key(payload, "sourceToken")?)
    } else { None };
    let expected = if applying {
        if payload.get("confirmed") != Some(&Value::Bool(true)) {
            return Err(HostError::format("Directory relocation requires explicit confirmation"));
        }
        Some(require_string_key(payload, "expectedToken")?)
    } else { None };
    let roots = known_workspace_paths(store).await?;
    spawn_blocking_workspace("Reviewed directory relocation", move || {
        let root = open_validated_mobile_workspace_root(&workspace.path, roots.clone())?;
        // Validate the requested path first; then check registered boundaries
        // including non-Git nested workspaces, before allowing any mutation.
        let reviewed = if selecting {
            review_directory_relocation_source(&root, &path)
        } else {
            review_directory_relocation(&root, &path, &directory, &name)
        }.map_err(workspace_file_error)?;
        check_registered_boundaries(&root, &roots, &path, &reviewed.destination)?;
        if let Some(source_token) = source_token {
            let mut source = reviewed.clone();
            source.destination.clear();
            if token(&root, &workspace.instance_id, &path, &source) != source_token {
                return Err(HostError::state("Selected directory changed; select it again"));
            }
        }
        let current = token(&root, &workspace.instance_id, &path, &reviewed);
        if let Some(expected) = expected {
            if current != expected {
                return Err(HostError::state("Workspace or directory changed; review again"));
            }
            let destination = relocate_directory_from_root(&root, &path, &directory, &name, &reviewed)
                .map_err(workspace_file_error)?;
            mobile_workspace_content_index::note_change(root.canonical_path(), None);
            Ok(json!({"workspaceId":workspace.id,"relativePath":path,"destination":destination,
                "token":current,"relocated":true}))
        } else {
            Ok(json!({"workspaceId":workspace.id,"relativePath":path,"destination":reviewed.destination,
                "entryCount":reviewed.entries,"token":current}))
        }
    }).await
}

fn copy_token(root: &WorkspaceFileRoot, instance: &str, path: &str, reviewed: &DirectoryCopyReview) -> String {
    let snapshot = json!([root.canonical_path().to_string_lossy(), instance, path, "directory-copy",
        reviewed.destination, reviewed.entries, reviewed.total_bytes, reviewed.content_sha256,
        reviewed.source_sha256, reviewed.identity_hash]);
    hex::encode(Sha256::digest(snapshot.to_string().as_bytes()))
}

pub(super) async fn handle_copy(store: &RuntimeStore, operation: MobileWorkspaceFileOperation, payload: &Value) -> HostResult<Value> {
    use MobileWorkspaceFileOperation::*;
    if !cfg!(any(windows, target_os = "linux")) {
        return Err(HostError::state("Directory copy is not supported on this Host"));
    }
    let workspace = workspace_for_mobile_file_request(store, payload).await?;
    if workspace.status != WorkspaceStatus::Active || workspace.archived_at.is_some() {
        return Err(HostError::state("Select an active workspace"));
    }
    let path = require_string_key(payload, "relativePath")?;
    let selecting = operation == WorkspaceDirectoryCopySelect;
    let applying = operation == WorkspaceDirectoryCopy;
    let directory = if selecting { String::new() } else {
        payload.get("destinationDirectory").and_then(Value::as_str)
            .ok_or_else(|| HostError::format("Missing destinationDirectory"))?.to_owned()
    };
    let name = if selecting { String::new() } else { require_string_key(payload, "newName")? };
    let source_token = if operation == WorkspaceDirectoryCopyReview {
        Some(require_string_key(payload, "sourceToken")?)
    } else { None };
    let expected = if applying {
        if payload.get("confirmed") != Some(&Value::Bool(true)) {
            return Err(HostError::format("Directory copy requires explicit confirmation"));
        }
        Some(require_string_key(payload, "expectedToken")?)
    } else { None };
    let roots = known_workspace_paths(store).await?;
    spawn_blocking_workspace("Reviewed directory copy", move || {
        let root = open_validated_mobile_workspace_root(&workspace.path, roots.clone())?;
        // Check boundaries before reading any recursive file contents. The
        // core validates all path components and no-follow traversal as well.
        check_registered_boundaries(&root, &roots, &path, "")?;
        let reviewed = if selecting {
            review_directory_copy_source(&root, &path)
        } else {
            review_directory_copy(&root, &path, &directory, &name)
        }.map_err(workspace_file_error)?;
        check_registered_boundaries(&root, &roots, &path, &reviewed.destination)?;
        if let Some(source_token) = source_token {
            let mut source = reviewed.clone();
            source.destination.clear();
            if copy_token(&root, &workspace.instance_id, &path, &source) != source_token {
                return Err(HostError::state("Selected directory changed; select it again"));
            }
        }
        let current = copy_token(&root, &workspace.instance_id, &path, &reviewed);
        if let Some(expected) = expected {
            if current != expected {
                return Err(HostError::state("Workspace or directory changed; review again"));
            }
            let result = copy_directory_from_root(&root, &path, &directory, &name, &reviewed);
            // Even a lost or uncertain receipt may leave a published tree.
            mobile_workspace_content_index::note_change(root.canonical_path(), None);
            let destination = result.map_err(workspace_file_error)?;
            Ok(json!({"workspaceId":workspace.id,"relativePath":path,"destination":destination,
                "token":current,"copied":true}))
        } else {
            Ok(json!({"workspaceId":workspace.id,"relativePath":path,"destination":reviewed.destination,
                "entryCount":reviewed.entries,"totalBytes":reviewed.total_bytes,"token":current}))
        }
    }).await
}

pub(super) async fn handle_trash(store: &RuntimeStore, runtime_dir: &Path, operation: MobileWorkspaceFileOperation, payload: &Value) -> HostResult<Value> {
    use MobileWorkspaceFileOperation::*;
    if !cfg!(any(windows, target_os = "linux")) {
        return Err(HostError::state("Native recovery is not supported on this Host"));
    }
    let workspace = workspace_for_mobile_file_request(store, payload).await?;
    if workspace.status != WorkspaceStatus::Active || workspace.archived_at.is_some() {
        return Err(HostError::state("Select an active workspace"));
    }
    let path = if operation == WorkspaceNativeTrashList {
        String::new()
    } else { require_string_key(payload, "relativePath")? };
    let restore_id = if operation == WorkspaceNativeTrashRestore {
        Some(require_string_key(payload, "trashId")?)
    } else { None };
    let allow_cross_volume = match payload.get("allowCrossVolume") {
        None | Some(Value::Bool(false)) => false,
        Some(Value::Bool(true)) if cfg!(windows) => true,
        Some(Value::Bool(true)) => return Err(HostError::state("Cross-volume recovery is not supported on this Host")),
        _ => return Err(HostError::format("Invalid allowCrossVolume flag")),
    };
    let restore_sha = if restore_id.is_some() {
        Some(require_string_key(payload, "sha256")?)
    } else { None };
    let expected = if operation == WorkspaceNativeTrashMove {
        Some(require_string_key(payload, "expectedToken")?)
    } else { None };
    if matches!(operation, WorkspaceNativeTrashMove | WorkspaceNativeTrashRestore) &&
        payload.get("confirmed") != Some(&Value::Bool(true)) {
        return Err(HostError::format("Recovery mutation requires explicit confirmation"));
    }
    let is_directory = if matches!(operation, WorkspaceNativeTrashReview | WorkspaceNativeTrashMove) {
        payload.get("isDirectory").and_then(Value::as_bool)
            .ok_or_else(|| HostError::format("Missing isDirectory"))?
    } else { false };
    let roots = known_workspace_paths(store).await?;
    let runtime_dir = runtime_dir.to_path_buf();
    spawn_blocking_workspace("Reviewed native workspace recovery", move || {
        let root = open_validated_mobile_workspace_root(&workspace.path, roots.clone())?;
        let trash = open_workspace_native_trash(&runtime_dir, &workspace.id, &workspace.instance_id, &root)
            .map_err(workspace_file_error)?;
        if operation == WorkspaceNativeTrashList {
            let items = list_workspace_native_trash(&trash).map_err(workspace_file_error)?;
            return Ok(json!({"items":items,"limit":MAX_NATIVE_TRASH_RECORDS,"capacityBytes":MAX_NATIVE_TRASH_BYTES}));
        }
        check_registered_boundaries(&root, &roots, &path, "")?;
        if let (Some(id), Some(sha)) = (restore_id, restore_sha) {
            let result = restore_workspace_native_from_trash_with_cross_volume(&root, &trash, &id, &path, &sha, allow_cross_volume);
            mobile_workspace_content_index::note_change(root.canonical_path(), None);
            let restored = result.map_err(workspace_file_error)?;
            return Ok(json!({"workspaceId":workspace.id,"trashId":id,"relativePath":restored,"sha256":sha,"restored":true}));
        }
        let reviewed = review_native_trash_source(&root, &path, is_directory).map_err(workspace_file_error)?;
        let snapshot = json!([root.canonical_path().to_string_lossy(),workspace.instance_id,path,"native-recovery",reviewed]);
        let current = hex::encode(Sha256::digest(snapshot.to_string().as_bytes()));
        if let Some(expected) = expected {
            if current != expected {
                return Err(HostError::state("Workspace or source changed; review again"));
            }
            let result = move_workspace_native_to_trash_with_cross_volume(&root, &trash, &path, &reviewed, allow_cross_volume);
            mobile_workspace_content_index::note_change(root.canonical_path(), None);
            let item = result.map_err(workspace_file_error)?;
            Ok(json!({"workspaceId":workspace.id,"relativePath":path,"token":current,"trashed":true,"item":item}))
        } else {
            Ok(json!({"workspaceId":workspace.id,"relativePath":path,"isDirectory":reviewed.is_directory,
                "entryCount":reviewed.entry_count,"sizeBytes":reviewed.size_bytes,"sha256":reviewed.sha256,"token":current}))
        }
    }).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use alera_core::workspace_files::open_workspace_file_root;

    #[test]
    fn registered_workspace_boundaries_reject_ancestor_or_nested_targets() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("src/registered")).unwrap();
        std::fs::create_dir_all(dir.path().join("other/registered")).unwrap();
        let root = open_workspace_file_root(&dir.path().to_string_lossy()).unwrap();
        let roots = vec![dir.path().to_string_lossy().into_owned(),
            dir.path().join("src/registered").to_string_lossy().into_owned(),
            dir.path().join("other/registered").to_string_lossy().into_owned()];
        assert!(check_registered_boundaries(&root, &roots, "src", "target").is_err());
        assert!(check_registered_boundaries(&root, &roots, "src/registered/child", "target").is_err());
        assert!(check_registered_boundaries(&root, &roots, "safe", "other/registered/child").is_err());
        assert!(check_registered_boundaries(&root, &roots, "safe", "other").is_err());
        assert!(check_registered_boundaries(&root, &roots, "safe", "other/unrelated").is_ok());
    }
}
