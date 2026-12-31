//! Quick Open search and the errors of filename search.

use super::*;

pub(super) fn filename_cursor_error(
    error: mobile_workspace_filename_cursor::FilenameCursorError,
) -> HostError {
    use mobile_workspace_filename_cursor::FilenameCursorError;
    match error {
        FilenameCursorError::Workspace(error) => workspace_file_error(error),
        FilenameCursorError::State(message) => HostError::state(message),
    }
}

pub(super) async fn search_mobile_workspace_quick_open(payload: &Value) -> HostResult<Value> {
    let session_id = require_string_key(payload, "sessionId")?;
    let indexed_file_count = payload
        .get("indexedFileCount")
        .and_then(Value::as_u64)
        .and_then(|value| u32::try_from(value).ok())
        .unwrap_or(0);
    let query = optional_string_key(payload, "query").unwrap_or_default();
    let limit = payload
        .get("limit")
        .and_then(Value::as_u64)
        .and_then(|value| u32::try_from(value).ok())
        .unwrap_or(20)
        .min(100);
    spawn_blocking_workspace("Quick Open search", move || {
        search_workspace_quick_open_session(
            WorkspaceQuickOpenSession {
                id: session_id,
                indexed_file_count,
            },
            query,
            limit,
            false,
        )
        .map_err(workspace_file_error)
        .map(|matches| {
            json!({
                "items": matches.into_iter().map(|item| json!({
                    "relativePath": item.relative_path,
                    "score": item.score,
                })).collect::<Vec<_>>(),
            })
        })
    })
    .await
}
