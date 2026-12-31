//! File and prompt attachment bytes sent to the phone in ranges.

use super::*;

pub(super) async fn read_mobile_workspace_file(
    runtime_store: &RuntimeStore,
    payload: &Value,
) -> HostResult<Value> {
    let workspace = workspace_for_mobile_file_request(runtime_store, payload).await?;
    let requested_path = require_string_key(payload, "relativePath")?;
    let candidate_root =
        optional_string_key(payload, "cwd").unwrap_or_else(|| workspace.path.clone());
    let known_roots = known_workspace_paths(runtime_store).await?;
    let offset = payload.get("offset").and_then(Value::as_u64).unwrap_or(0);
    let length = payload
        .get("length")
        .and_then(Value::as_u64)
        .unwrap_or(alera_core::workspace_files::MAX_REMOTE_READ_BYTES);
    spawn_blocking_workspace("Workspace file read", move || {
        let (root, relative_path) = if Path::new(&requested_path).is_absolute() {
            absolute_workspace_file_target(&requested_path, known_roots)?
        } else {
            (
                open_validated_mobile_workspace_root(&candidate_root, known_roots)?,
                requested_path,
            )
        };
        let range = read_workspace_file_range_from_root(&root, &relative_path, offset, length)
            .map_err(workspace_file_error)?;
        Ok(workspace_range_response(relative_path, range))
    })
    .await
}

pub(super) async fn read_mobile_prompt_attachment(
    runtime_dir: PathBuf,
    payload: &Value,
) -> HostResult<Value> {
    let requested_path = require_string_key(payload, "path")?;
    let offset = payload.get("offset").and_then(Value::as_u64).unwrap_or(0);
    let length = payload
        .get("length")
        .and_then(Value::as_u64)
        .unwrap_or(alera_core::workspace_files::MAX_REMOTE_READ_BYTES);
    spawn_blocking_workspace("Prompt attachment read", move || {
        let canonical_path = dunce::canonicalize(&requested_path)
            .map_err(|_| HostError::state("Prompt attachment is unavailable."))?;
        let root = prompt_attachment_root(&runtime_dir, &canonical_path)?;
        let root =
            open_workspace_file_root(&root.to_string_lossy()).map_err(workspace_file_error)?;
        let relative_path = canonical_path
            .strip_prefix(root.canonical_path())
            .ok()
            .and_then(|path| path.to_str())
            .filter(|path| !path.is_empty())
            .ok_or_else(|| HostError::state("Prompt attachment path is invalid."))?
            .to_string();
        let range = read_workspace_file_range_from_root(&root, &relative_path, offset, length)
            .map_err(workspace_file_error)?;
        Ok(workspace_range_response(relative_path, range))
    })
    .await
}

pub(super) fn workspace_range_response(
    relative_path: String,
    range: alera_core::workspace_files::WorkspaceFileRange,
) -> Value {
    json!({
        "relativePath": relative_path,
        "offset": range.offset,
        "nextOffset": range.next_offset,
        "totalBytes": range.total_bytes,
        "mimeType": range.mime_type,
        "isText": range.is_text,
        "dataBase64": STANDARD.encode(range.bytes),
    })
}

#[cfg(test)]
#[path = "mobile_workspace_transfer_requests_tests.rs"]
mod tests;
