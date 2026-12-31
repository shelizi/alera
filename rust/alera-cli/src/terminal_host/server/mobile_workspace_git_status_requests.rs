//! The list of uncommitted changes.

use super::*;

pub(super) const MAX_MOBILE_GIT_STATUS_ITEMS: usize = 200;
// A phone accepts no more than the constant above. A client with room for a
// longer list asks for it with `maxItems`.
pub(super) const MAX_REQUESTED_GIT_STATUS_ITEMS: u64 = 5000;

pub(super) fn mobile_git_status_limit(payload: &Value) -> HostResult<usize> {
    match payload.get("maxItems") {
        None => Ok(MAX_MOBILE_GIT_STATUS_ITEMS),
        Some(value) => value
            .as_u64()
            .filter(|limit| (1..=MAX_REQUESTED_GIT_STATUS_ITEMS).contains(limit))
            .and_then(|limit| usize::try_from(limit).ok())
            .ok_or_else(|| HostError::format("Invalid Git status limit.")),
    }
}

pub(super) async fn read_mobile_workspace_git_status(
    runtime_store: &RuntimeStore,
    payload: &Value,
) -> HostResult<Value> {
    let workspace = workspace_for_mobile_git_read(runtime_store, payload).await?;
    let known_roots = known_mobile_git_read_roots(runtime_store, &workspace.path).await?;
    let payload = payload.clone();
    let preview_scope = match payload.get("statusScope") {
        None => None,
        Some(Value::String(scope)) if scope == "index" || scope == "preview" => Some(scope.clone()),
        _ => return Err(HostError::format("Invalid Git status scope.")),
    };
    if preview_scope.is_some() && payload["listDeltaV1"] == true {
        return Err(HostError::format(
            "Git status preview does not support list deltas.",
        ));
    }
    let limit = mobile_git_status_limit(&payload)?;
    let default_limit = limit == MAX_MOBILE_GIT_STATUS_ITEMS;
    if !default_limit && (preview_scope.is_some() || payload["listDeltaV1"] == true) {
        return Err(HostError::format(
            "A Git status limit needs a complete read.",
        ));
    }
    // Only explicit initial reads may join a group. Fresh requests (including
    // manual refresh and mutation review) bypass the admission window.
    let batch_key =
        if preview_scope.is_none() && default_limit && payload["initialStatusBatchV1"] == true {
            Some(mobile_workspace_git_status_batch::Key::new(
                workspace.id.clone(),
                workspace.project_id.clone(),
                workspace.instance_id.clone(),
                workspace.path.clone(),
                known_roots.clone(),
            ))
        } else {
            None
        };
    let workspace_id = workspace.id.clone();
    let project_id = workspace.project_id.clone();
    let instance_id = workspace.instance_id.clone();
    let read = move || async move {
        spawn_blocking_workspace("Workspace Git status", move || {
            let root = open_mobile_git_read_root(&workspace.path, known_roots)?;
            let repo = open_mobile_git_repository(root.canonical_path())?;
            let scope = json!([
                "status",
                workspace.id,
                workspace.project_id,
                workspace.instance_id,
                root.canonical_path()
            ])
            .to_string();
            let key =
                mobile_workspace_git_status_preview::Key::new(root.canonical_path(), scope.clone());
            // Only the explicit presentation request may reuse a recent result.
            // Normal status requests always read the full repository.
            if preview_scope.as_deref() == Some("preview") {
                if let Some(mut result) = mobile_workspace_git_status_preview::lookup(&key) {
                    result["workspaceId"] = json!(workspace.id);
                    result["statusScope"] = json!("recent");
                    return Ok((result, scope));
                }
            }
            let scan_token = if preview_scope.is_none() && default_limit {
                mobile_workspace_git_status_preview::begin_scan()
            } else {
                None
            };
            let mut result = if preview_scope.is_some() {
                workspace_git_status_index_preview(&repo)?
            } else {
                workspace_git_status_with_limit(&repo, false, limit)?
            };
            result["detachedHead"] = json!(repo.head_detached().unwrap_or(false));
            result["checkoutSupported"] = json!(true);
            if preview_scope.is_some() {
                result["workspaceId"] = json!(workspace.id);
                result["statusScope"] = json!("index");
                return Ok((result, scope));
            }
            if default_limit {
                mobile_workspace_git_status_preview::remember(key, scan_token, &result);
            }
            Ok((result, scope))
        })
        .await
    };
    let (mut result, scope) = if let Some(key) = batch_key {
        mobile_workspace_git_status_batch::read(key, read).await?
    } else {
        read().await?
    };
    // Delta receipts are generated separately for each client and base.
    if payload["listDeltaV1"] == true {
        result["workspaceId"] = json!(workspace_id);
        result["projectId"] = json!(project_id);
        result["instanceId"] = json!(instance_id);
        return Ok(mobile_workspace_git_list_delta::response(
            scope,
            &payload,
            result,
            "relativePath",
        ));
    }
    Ok(result)
}

#[cfg(test)]
pub(super) fn workspace_git_status(root: &Path) -> HostResult<Value> {
    let repo = open_mobile_git_repository(root)?;
    workspace_git_status_in_repository(&repo, false)
}

pub(super) fn workspace_git_status_in_repository(
    repo: &Repository,
    exclude_submodules: bool,
) -> HostResult<Value> {
    workspace_git_status_with_limit(repo, exclude_submodules, MAX_MOBILE_GIT_STATUS_ITEMS)
}

pub(super) fn workspace_git_status_with_limit(
    repo: &Repository,
    exclude_submodules: bool,
    limit: usize,
) -> HostResult<Value> {
    let mut options = StatusOptions::new();
    options
        .include_untracked(true)
        .recurse_untracked_dirs(true)
        .exclude_submodules(exclude_submodules)
        .include_ignored(false)
        .include_unmodified(false);
    collect_mobile_git_status(repo, &mut options, limit)
}

// A preview reads only HEAD versus index. It must never represent the
// complete working tree or enter the full-list delta cache.
pub(super) fn workspace_git_status_index_preview(repo: &Repository) -> HostResult<Value> {
    let mut options = StatusOptions::new();
    options
        .show(git2::StatusShow::Index)
        .include_untracked(false)
        .recurse_untracked_dirs(false)
        .include_ignored(false)
        .include_unmodified(false);
    collect_mobile_git_status(repo, &mut options, MAX_MOBILE_GIT_STATUS_ITEMS)
}

pub(super) fn collect_mobile_git_status(
    repo: &Repository,
    options: &mut StatusOptions,
    limit: usize,
) -> HostResult<Value> {
    let statuses = repo
        .statuses(Some(options))
        .map_err(|error| HostError::state(format!("Git status failed: {error}")))?;
    let mut items = Vec::new();
    for entry in statuses.iter() {
        let Ok(path) = entry.path() else { continue };
        if is_protected_workspace_path(Path::new(path)) {
            continue;
        }
        let status = entry.status();
        if alera_core::git::is_ignored_junction(repo, path, status) {
            continue;
        }
        let label = if status.contains(Status::CONFLICTED) {
            "conflict"
        } else if status.intersects(Status::INDEX_DELETED | Status::WT_DELETED) {
            "deleted"
        } else if status.intersects(Status::INDEX_NEW | Status::WT_NEW) {
            "added"
        } else if status.intersects(Status::INDEX_RENAMED | Status::WT_RENAMED) {
            "renamed"
        } else {
            "modified"
        };
        let staged = status.intersects(
            Status::INDEX_NEW
                | Status::INDEX_MODIFIED
                | Status::INDEX_DELETED
                | Status::INDEX_RENAMED
                | Status::INDEX_TYPECHANGE,
        );
        let unstaged = status.intersects(
            Status::WT_NEW
                | Status::WT_MODIFIED
                | Status::WT_DELETED
                | Status::WT_RENAMED
                | Status::WT_TYPECHANGE
                | Status::CONFLICTED,
        );
        items.push(json!({
            "relativePath": path,
            "status": label,
            "staged": staged,
            "unstaged": unstaged,
            "untracked": status.contains(Status::WT_NEW),
        }));
        if items.len() > limit {
            break;
        }
    }
    let truncated = items.len() > limit;
    items.truncate(limit);
    Ok(json!({"items": items, "truncated": truncated}))
}

#[cfg(test)]
#[path = "mobile_workspace_git_status_requests_tests.rs"]
mod tests;
