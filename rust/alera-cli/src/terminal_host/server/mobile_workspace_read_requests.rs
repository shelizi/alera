//! Directory listing and image and media previews.

use super::*;

pub(super) async fn list_mobile_workspace_directory(
    runtime_store: &RuntimeStore,
    payload: &Value,
) -> HostResult<Value> {
    let workspace = workspace_for_mobile_file_request(runtime_store, payload).await?;
    let directory = optional_string_key(payload, "relativePath").unwrap_or_default();
    let offset = payload
        .get("offset")
        .and_then(Value::as_u64)
        .and_then(|v| usize::try_from(v).ok())
        .unwrap_or(0);
    let limit = payload
        .get("limit")
        .and_then(Value::as_u64)
        .and_then(|v| usize::try_from(v).ok())
        .unwrap_or(100);
    let show_hidden = payload.get("showHidden") == Some(&Value::Bool(true));
    let view = match payload.get("view") {
        None => WorkspaceDirectoryView::default(),
        Some(raw) => serde_json::from_value::<WorkspaceDirectoryView>(raw.clone())
            .map_err(|_| HostError::state("Invalid directory view"))?,
    };
    view.validate().map_err(workspace_file_error)?;
    let roots = known_workspace_paths(runtime_store).await?;
    spawn_blocking_workspace("Workspace directory listing", move || {
        let root = open_validated_mobile_workspace_root(&workspace.path, roots)?;
        let page = list_workspace_directory_view_from_root(
            &root,
            &directory,
            offset,
            limit,
            show_hidden,
            &view,
        )
        .map_err(workspace_file_error)?;
        Ok(json!({
            "items": page.entries.iter().map(|entry| json!({
                "name": entry.name,
                "relativePath": entry.relative_path,
                "isDirectory": entry.is_directory,
                "sizeBytes": entry.size_bytes,
                "modifiedAtMs": entry.modified_at_ms,
            })).collect::<Vec<_>>(),
            "hasMore": page.has_more,
            "nextOffset": offset + page.entries.len(),
            "view": view,
        }))
    })
    .await
}

/// Bound the total Host decode workload across all paired devices. Busy
/// requests fail rather than creating an unbounded queue of image buffers.
pub(super) static IMAGE_PREVIEW_SLOTS: tokio::sync::Semaphore =
    tokio::sync::Semaphore::const_new(2);

pub(super) async fn read_mobile_workspace_image_preview(
    store: &RuntimeStore,
    payload: &Value,
) -> HostResult<Value> {
    let workspace = workspace_for_mobile_file_request(store, payload).await?;
    let path = require_string_key(payload, "relativePath")?;
    if !is_plain_preview_path(&path, payload, |c| c == '\\') {
        return Err(HostError::format("Invalid image preview path"));
    }
    let size = payload
        .get("sizeBytes")
        .and_then(Value::as_u64)
        .ok_or_else(|| HostError::format("Image size is required"))?;
    let modified = match payload.get("modifiedAtMs") {
        None | Some(Value::Null) => None,
        Some(value) => Some(
            value
                .as_u64()
                .ok_or_else(|| HostError::format("Invalid image modification time"))?,
        ),
    };
    let edge = payload
        .get("maxEdge")
        .and_then(Value::as_u64)
        .filter(|edge| matches!(edge, 192 | 768))
        .ok_or_else(|| HostError::format("Invalid preview dimensions"))? as u32;
    let roots = known_workspace_paths(store).await?;
    let permit = IMAGE_PREVIEW_SLOTS
        .try_acquire()
        .map_err(|_| HostError::state("Image preview busy"))?;
    spawn_blocking_workspace("Workspace image preview", move || {
        let _permit = permit;
        let root = open_validated_mobile_workspace_root(&workspace.path, roots.clone())?;
        mobile_workspace_directory_relocate::check_registered_boundaries(&root, &roots, &path, "")?;
        let result = alera_core::workspace_files::preview_workspace_image(
            &root, &path, size, modified, edge,
        )
        .map_err(workspace_file_error)?;
        Ok(json!({
            "workspaceId": workspace.id,
            "relativePath": path,
            "sizeBytes": size,
            "modifiedAtMs": result.modified_at_ms,
            "width": result.width,
            "height": result.height,
            "previewWidth": result.preview_width,
            "previewHeight": result.preview_height,
            "mimeType": result.mime_type,
            "previewMimeType": "image/png",
            "bytesBase64": STANDARD.encode(result.bytes),
        }))
    })
    .await
}

pub(super) async fn read_mobile_workspace_media_preview(
    store: &RuntimeStore,
    payload: &Value,
) -> HostResult<Value> {
    let workspace = workspace_for_mobile_file_request(store, payload).await?;
    let path = require_string_key(payload, "relativePath")?;
    if !is_plain_preview_path(&path, payload, |c| c.is_control() || c == '\\' || c == ':') {
        return Err(HostError::format("Invalid media preview path"));
    }
    let size = payload
        .get("sizeBytes")
        .and_then(Value::as_u64)
        .filter(|size| *size > 0 && *size <= alera_core::workspace_files::MAX_MEDIA_SOURCE_BYTES)
        .ok_or_else(|| HostError::format("Media preview size exceeds limit"))?;
    let modified = match payload.get("modifiedAtMs") {
        None | Some(Value::Null) => None,
        Some(value) => Some(
            value
                .as_u64()
                .ok_or_else(|| HostError::format("Invalid media modification time"))?,
        ),
    };
    let edge = payload
        .get("maxEdge")
        .and_then(Value::as_u64)
        .filter(|edge| matches!(edge, 0 | 192 | 384))
        .ok_or_else(|| HostError::format("Invalid media preview dimensions"))?
        as u32;
    let roots = known_workspace_paths(store).await?;
    let permit = IMAGE_PREVIEW_SLOTS
        .try_acquire()
        .map_err(|_| HostError::state("Media preview busy"))?;
    spawn_blocking_workspace("Workspace media preview", move || {
        let _permit = permit;
        let root = open_validated_mobile_workspace_root(&workspace.path, roots.clone())?;
        mobile_workspace_directory_relocate::check_registered_boundaries(&root, &roots, &path, "")?;
        let tools = alera_core::workspace_files::WorkspaceMediaTools::discover()
            .ok_or_else(|| HostError::state("Host FFmpeg/FFprobe media tools are unavailable"))?;
        let result = alera_core::workspace_files::preview_workspace_media(
            &tools, &root, &path, size, modified, edge,
        )
        .map_err(workspace_file_error)?;
        let thumbnail = result.frame.map(|frame| {
            json!({
                "previewWidth": frame.width,
                "previewHeight": frame.height,
                "previewMimeType": "image/png",
                "bytesBase64": STANDARD.encode(frame.bytes),
            })
        });
        Ok(json!({
            "workspaceId": workspace.id,
            "relativePath": path,
            "sizeBytes": size,
            "modifiedAtMs": result.modified_at_ms,
            "mimeType": result.mime_type,
            "durationMs": result.duration_ms,
            "width": result.width,
            "height": result.height,
            "videoCodec": result.video_codec,
            "audioCodec": result.audio_codec,
            "sampleRate": result.sample_rate,
            "channels": result.channels,
            "thumbnail": thumbnail,
        }))
    })
    .await
}

#[cfg(test)]
#[path = "mobile_workspace_read_requests_tests.rs"]
mod tests;
