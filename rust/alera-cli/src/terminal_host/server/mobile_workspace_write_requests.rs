//! Creating, renaming, moving, trashing and saving workspace files.

use super::*;

pub(super) async fn create_mobile_workspace_directory(
    runtime_store: &RuntimeStore,
    payload: &Value,
) -> HostResult<Value> {
    let workspace = workspace_for_mobile_file_request(runtime_store, payload).await?;
    let directory = payload
        .get("relativeDirectory")
        .and_then(Value::as_str)
        .ok_or_else(|| HostError::format("Relative directory must be a string"))?
        .to_owned();
    let name = require_string_key(payload, "name")?;
    if directory.len() > 4096 || name.len() > 255 {
        return Err(HostError::format(
            "Directory path or name exceeds the limit",
        ));
    }
    let roots = known_workspace_paths(runtime_store).await?;
    spawn_blocking_workspace("Create workspace directory", move || {
        let root = open_validated_mobile_workspace_root(&workspace.path, roots)?;
        let path =
            create_workspace_directory_from_root(&root, &directory, &name).map_err(|error| {
                if error.kind == WorkspaceFileErrorKind::Conflict {
                    HostError::conflict(
                        "mobile_workspace_directory_exists",
                        error.to_string(),
                        json!({"relativeDirectory": directory, "name": name}),
                    )
                } else {
                    workspace_file_error(error)
                }
            })?;
        Ok(json!({"relativePath": path}))
    })
    .await
}

pub(super) async fn create_mobile_workspace_text(
    runtime_store: &RuntimeStore,
    payload: &Value,
) -> HostResult<Value> {
    let workspace = workspace_for_mobile_file_request(runtime_store, payload).await?;
    let path = require_string_key(payload, "relativePath")?;
    let text = payload
        .get("text")
        .and_then(Value::as_str)
        .ok_or_else(|| HostError::format("New file text must be a string"))?
        .to_string();
    if text.len() > MAX_REMOTE_EDIT_BYTES {
        return Err(HostError::state(
            "New mobile text files are limited to 256 KiB",
        ));
    }
    let roots = known_workspace_paths(runtime_store).await?;
    spawn_blocking_workspace("Create workspace text file", move || {
        let root = open_validated_mobile_workspace_root(&workspace.path, roots)?;
        let result = create_workspace_text_from_root(&root, &path, &text).map_err(|error| {
            if error.kind == WorkspaceFileErrorKind::Conflict {
                HostError::conflict(
                    "mobile_workspace_file_exists",
                    error.to_string(),
                    json!({ "relativePath": path }),
                )
            } else {
                workspace_file_error(error)
            }
        })?;
        Ok(json!({
            "relativePath": path,
            "sha256": result.sha256,
            "sizeBytes": result.size_bytes,
        }))
    })
    .await
}

pub(super) async fn rename_mobile_workspace_text(
    runtime_store: &RuntimeStore,
    payload: &Value,
) -> HostResult<Value> {
    let workspace = workspace_for_mobile_file_request(runtime_store, payload).await?;
    let old_path = require_string_key(payload, "relativePath")?;
    let new_name = require_string_key(payload, "newName")?;
    let expected_sha256 = require_string_key(payload, "expectedSha256")?;
    let roots = known_workspace_paths(runtime_store).await?;
    spawn_blocking_workspace("Workspace text rename", move || {
        let root = open_validated_mobile_workspace_root(&workspace.path, roots)?;
        let updated_path =
            rename_workspace_text_from_root(&root, &old_path, &new_name, &expected_sha256)
                .map_err(|error| {
                    if error.kind == WorkspaceFileErrorKind::Conflict {
                        HostError::conflict(
                            "mobile_workspace_file_rename_conflict",
                            error.to_string(),
                            json!({ "relativePath": old_path, "newName": new_name }),
                        )
                    } else {
                        workspace_file_error(error)
                    }
                })?;
        Ok(json!({"relativePath": updated_path}))
    })
    .await
}

pub(super) async fn move_mobile_workspace_text(
    runtime_store: &RuntimeStore,
    payload: &Value,
) -> HostResult<Value> {
    let workspace = workspace_for_mobile_file_request(runtime_store, payload).await?;
    let path = require_string_key(payload, "relativePath")?;
    // The empty string intentionally represents the workspace root.
    let destination = payload
        .get("destinationDirectory")
        .and_then(Value::as_str)
        .ok_or_else(|| HostError::format("destinationDirectory must be a string"))?
        .to_string();
    let expected_sha256 = require_string_key(payload, "expectedSha256")?;
    let known_roots = known_workspace_paths(runtime_store).await?;
    spawn_blocking_workspace("Mobile workspace text move", move || {
        let root = open_validated_mobile_workspace_root(&workspace.path, known_roots)?;
        let moved = move_workspace_text_from_root(&root, &path, &destination, &expected_sha256)
            .map_err(|error| {
                if error.kind == WorkspaceFileErrorKind::Conflict {
                    HostError::conflict(
                        "mobile_workspace_file_move_conflict",
                        error.to_string(),
                        json!({"relativePath": path, "destinationDirectory": destination}),
                    )
                } else {
                    workspace_file_error(error)
                }
            })?;
        Ok(json!({"relativePath": moved}))
    })
    .await
}

pub(super) async fn trash_mobile_workspace_text(
    runtime_store: &RuntimeStore,
    runtime_dir: &Path,
    payload: &Value,
) -> HostResult<Value> {
    let workspace = workspace_for_mobile_file_request(runtime_store, payload).await?;
    let path = require_string_key(payload, "relativePath")?;
    let sha256 = require_string_key(payload, "expectedSha256")?;
    let roots = known_workspace_paths(runtime_store).await?;
    let runtime_dir = runtime_dir.to_path_buf();
    spawn_blocking_workspace("Move mobile file to trash", move || {
        let root = open_validated_mobile_workspace_root(&workspace.path, roots)?;
        let trash = open_workspace_text_trash(&runtime_dir, &workspace.id, &root)
            .map_err(workspace_file_error)?;
        let item =
            move_workspace_text_to_trash(&root, &trash, &path, &sha256).map_err(|error| {
                if error.kind == WorkspaceFileErrorKind::Conflict {
                    HostError::conflict(
                        "mobile_workspace_trash_conflict",
                        error.to_string(),
                        json!({ "relativePath": path }),
                    )
                } else {
                    workspace_file_error(error)
                }
            })?;
        serde_json::to_value(item)
            .map_err(|error| HostError::state(format!("Cannot serialize trash entry: {error}")))
    })
    .await
}

pub(super) async fn list_mobile_workspace_trash(
    runtime_store: &RuntimeStore,
    runtime_dir: &Path,
    payload: &Value,
) -> HostResult<Value> {
    let workspace = workspace_for_mobile_file_request(runtime_store, payload).await?;
    let roots = known_workspace_paths(runtime_store).await?;
    let runtime_dir = runtime_dir.to_path_buf();
    spawn_blocking_workspace("List mobile workspace trash", move || {
        let root = open_validated_mobile_workspace_root(&workspace.path, roots)?;
        let trash = open_workspace_text_trash(&runtime_dir, &workspace.id, &root)
            .map_err(workspace_file_error)?;
        let items = list_workspace_text_trash(&trash).map_err(workspace_file_error)?;
        Ok(json!({ "items": items, "limit": 64, "capacityBytes": 16 * 1024 * 1024 }))
    })
    .await
}

pub(super) async fn restore_mobile_workspace_trash(
    runtime_store: &RuntimeStore,
    runtime_dir: &Path,
    payload: &Value,
) -> HostResult<Value> {
    let workspace = workspace_for_mobile_file_request(runtime_store, payload).await?;
    let trash_id = require_string_key(payload, "trashId")?;
    let roots = known_workspace_paths(runtime_store).await?;
    let runtime_dir = runtime_dir.to_path_buf();
    spawn_blocking_workspace("Restore mobile workspace text", move || {
        let root = open_validated_mobile_workspace_root(&workspace.path, roots)?;
        let trash = open_workspace_text_trash(&runtime_dir, &workspace.id, &root)
            .map_err(workspace_file_error)?;
        let path =
            restore_workspace_text_from_trash(&root, &trash, &trash_id).map_err(|error| {
                if error.kind == WorkspaceFileErrorKind::Conflict {
                    HostError::conflict(
                        "mobile_workspace_trash_restore_conflict",
                        error.to_string(),
                        json!({ "trashId": trash_id }),
                    )
                } else {
                    workspace_file_error(error)
                }
            })?;
        Ok(json!({ "relativePath": path }))
    })
    .await
}

pub(super) async fn write_mobile_workspace_text(
    runtime_store: &RuntimeStore,
    payload: &Value,
) -> HostResult<Value> {
    let workspace = workspace_for_mobile_file_request(runtime_store, payload).await?;
    let path = require_string_key(payload, "relativePath")?;
    let expected_sha256 = require_string_key(payload, "expectedSha256")?;
    // Empty content is valid when clearing an existing text file.
    let new_text = payload
        .get("text")
        .and_then(Value::as_str)
        .ok_or_else(|| HostError::format("Text content must be a string"))?
        .to_string();
    if new_text.len() > MAX_REMOTE_EDIT_BYTES {
        return Err(HostError::state("Mobile edits are limited to 256 KiB"));
    }
    let roots = known_workspace_paths(runtime_store).await?;
    spawn_blocking_workspace("Workspace text save", move || {
        let root = open_validated_mobile_workspace_root(&workspace.path, roots)?;
        let written = write_workspace_text_from_root(&root, &path, &expected_sha256, &new_text)
            .map_err(|error| {
                if error.kind == WorkspaceFileErrorKind::Conflict {
                    HostError::conflict(
                        "mobile_workspace_file_changed",
                        error.to_string(),
                        json!({ "relativePath": path }),
                    )
                } else {
                    workspace_file_error(error)
                }
            })?;
        mobile_workspace_content_index::note_written_path(root.canonical_path(), &path);
        Ok(json!({
            "relativePath": path,
            "sha256": written.sha256,
            "sizeBytes": written.size_bytes,
        }))
    })
    .await
}
