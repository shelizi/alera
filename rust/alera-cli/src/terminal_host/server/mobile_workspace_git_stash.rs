use super::{
    known_workspace_paths, open_validated_mobile_workspace_root, require_string_key,
    spawn_blocking_workspace, workspace_for_mobile_file_request, HostError, HostResult,
    MobileWorkspaceFileOperation,
};
use alera_core::git::{git_stash_apply_args, git_stash_preview, git_stash_save_tracked, git_stash_state};
use alera_core::runtime::{RuntimeStore, WorkspaceStatus};
use serde_json::{json, Value};

fn git_error(error: alera_core::git::GitError) -> HostError {
    if error.kind == alera_core::git::GitErrorKind::Conflict {
        HostError::state(error.context)
    } else {
        HostError::state("Git stash operation failed; refresh status and stash list")
    }
}

pub(super) async fn handle(
    store: &RuntimeStore,
    operation: MobileWorkspaceFileOperation,
    payload: &Value,
) -> HostResult<Value> {
    let workspace = workspace_for_mobile_file_request(store, payload).await?;
    if workspace.status != WorkspaceStatus::Active || workspace.archived_at.is_some() {
        return Err(HostError::state("Select an active workspace"));
    }
    let roots = known_workspace_paths(store).await?;
    let path = workspace.path.clone();
    let root = spawn_blocking_workspace("Stash workspace validation", move || {
        let root = open_validated_mobile_workspace_root(&path, roots)?;
        super::open_mobile_git_repository(root.canonical_path())?;
        Ok(root.canonical_path().to_path_buf())
    })
    .await?;
    if operation == MobileWorkspaceFileOperation::WorkspaceGitStashPreview {
        let oid = require_string_key(payload, "stashOid")?;
        let preview = spawn_blocking_workspace("Preview stash snapshots", move || {
            git_stash_preview(&root, &oid).map_err(git_error)
        })
        .await?;
        let mut response = serde_json::to_value(preview)
            .map_err(|_| HostError::state("Stash preview unavailable"))?;
        response["workspaceId"] = json!(workspace.id);
        return Ok(response);
    }
    let mut saved_oid = None;
    let mut applied_oid = None;
    if operation != MobileWorkspaceFileOperation::WorkspaceGitStashList {
        let branch = require_string_key(payload, "expectedBranch")?;
        let head = require_string_key(payload, "expectedHeadOid")?;
        let current = store
            .find_workspace(&workspace.id)
            .await
            .map_err(|_| HostError::state("Workspace unavailable"))?
            .ok_or_else(|| HostError::state("Workspace was removed"))?;
        if current.path != workspace.path
            || current.project_id != workspace.project_id
            || current.archived_at.is_some()
            || current.status != WorkspaceStatus::Active
        {
            return Err(HostError::state("Workspace changed; refresh first"));
        }
        if operation == MobileWorkspaceFileOperation::WorkspaceGitStashSave {
            let message = payload
                .get("message")
                .and_then(Value::as_str)
                .ok_or_else(|| HostError::format("Stash description must be text"))?
                .to_owned();
            let root = root.clone();
            saved_oid = Some(
                spawn_blocking_workspace("Save tracked stash", move || {
                    git_stash_save_tracked(&root, &branch, &head, &message).map_err(git_error)
                })
                .await?,
            );
        } else {
            let oid = require_string_key(payload, "stashOid")?;
            let plan_root = root.clone();
            let plan_oid = oid.clone();
            let args = spawn_blocking_workspace("Verify stash identity", move || {
                git_stash_apply_args(&plan_root, &branch, &head, &plan_oid).map_err(git_error)
            })
            .await?;
            super::mobile_workspace_git_sync::run(&root, args, "Apply stash").await?;
            applied_oid = Some(oid);
        }
    }
    let state = spawn_blocking_workspace("List stashes", move || {
        git_stash_state(&root).map_err(git_error)
    })
    .await?;
    let mut response =
        serde_json::to_value(state).map_err(|_| HostError::state("Stash state unavailable"))?;
    response["workspaceId"] = json!(workspace.id);
    if let Some(oid) = saved_oid {
        response["savedOid"] = json!(oid);
    }
    if let Some(oid) = applied_oid {
        response["appliedOid"] = json!(oid);
    }
    Ok(response)
}
