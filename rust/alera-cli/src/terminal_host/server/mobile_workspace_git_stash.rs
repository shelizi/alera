use super::{
    HostError, HostResult, MobileWorkspaceFileOperation, known_workspace_paths,
    open_validated_mobile_workspace_root, require_string_key, spawn_blocking_workspace,
    workspace_for_mobile_file_request,
};
use alera_core::git::{
    git_stash_apply_args, git_stash_check_drop, git_stash_drop_exact, git_stash_preview,
    git_stash_save_tracked, git_stash_state,
};
use alera_core::runtime::{RuntimeStore, WorkspaceStatus};
use serde_json::{Value, json};

fn git_error(error: alera_core::git::GitError) -> HostError {
    if error.kind == alera_core::git::GitErrorKind::Conflict {
        HostError::state(error.context)
    } else {
        HostError::state("Git stash operation failed; refresh status and stash list")
    }
}

/// Apply by immutable OID. Only a confirmed successful apply may trigger
/// removal. A failed removal is a partial success, never an automatic retry.
async fn apply_selected_stash(
    root: &std::path::Path,
    branch: String,
    head: String,
    oid: String,
    pop: bool,
) -> HostResult<Option<bool>> {
    let plan_root = root.to_path_buf();
    let plan_oid = oid.clone();
    let plan_branch = branch.clone();
    let plan_head = head.clone();
    let args = spawn_blocking_workspace("Verify stash identity", move || {
        if pop {
            git_stash_check_drop(&plan_root, &plan_branch, &plan_head, &plan_oid)
                .map_err(git_error)?;
        }
        git_stash_apply_args(&plan_root, &plan_branch, &plan_head, &plan_oid).map_err(git_error)
    })
    .await?;
    super::mobile_workspace_git_sync::run(root, args, "Apply stash").await?;
    if !pop {
        return Ok(None);
    }
    let drop_root = root.to_path_buf();
    let confirmed = spawn_blocking_workspace("Remove applied stash", move || {
        git_stash_drop_exact(&drop_root, &branch, &head, &oid).map_err(git_error)
    })
    .await
    .is_ok();
    Ok(Some(confirmed))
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
    let mut removed_oid = None;
    let mut pop_drop_confirmed = None;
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
        } else if operation == MobileWorkspaceFileOperation::WorkspaceGitStashDrop {
            if payload.get("confirmed") != Some(&Value::Bool(true)) {
                return Err(HostError::format("Dropping a stash requires confirmation"));
            }
            let oid = require_string_key(payload, "stashOid")?;
            let drop_root = root.clone();
            let drop_oid = oid.clone();
            spawn_blocking_workspace("Drop selected stash", move || {
                git_stash_drop_exact(&drop_root, &branch, &head, &drop_oid).map_err(git_error)
            })
            .await?;
            removed_oid = Some(oid);
        } else {
            let oid = require_string_key(payload, "stashOid")?;
            let pop = operation == MobileWorkspaceFileOperation::WorkspaceGitStashPop;
            if pop && payload.get("confirmed") != Some(&Value::Bool(true)) {
                return Err(HostError::format("Popping a stash requires confirmation"));
            }
            pop_drop_confirmed =
                apply_selected_stash(&root, branch, head, oid.clone(), pop).await?;
            applied_oid = Some(oid.clone());
            if pop_drop_confirmed == Some(true) {
                removed_oid = Some(oid);
            }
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
    if let Some(oid) = removed_oid {
        response["removedOid"] = json!(oid);
    }
    if let Some(confirmed) = pop_drop_confirmed {
        response["dropConfirmed"] = json!(confirmed);
    }
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::Path};

    fn commit(repo: &git2::Repository, content: &str) -> String {
        let path = Path::new("a.txt");
        fs::write(repo.workdir().unwrap().join(path), content).unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(path).unwrap();
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let sig = git2::Signature::now("Test", "test@example.invalid").unwrap();
        let parent = repo.head().ok().and_then(|r| r.peel_to_commit().ok());
        let parents = parent.iter().collect::<Vec<_>>();
        repo.commit(Some("HEAD"), &sig, &sig, content, &tree, &parents)
            .unwrap()
            .to_string()
    }

    fn repository(root: &Path) -> git2::Repository {
        let repo = git2::Repository::init(root).unwrap();
        repo.set_head("refs/heads/main").unwrap();
        repo.config()
            .unwrap()
            .set_bool("core.autocrlf", false)
            .unwrap();
        repo
    }

    #[tokio::test]
    async fn mobile_stash_pop_removes_exact_entry_and_restores_index() {
        let dir = tempfile::tempdir().unwrap();
        let repo = repository(dir.path());
        let head = commit(&repo, "original\n");
        let path = dir.path().join("a.txt");
        fs::write(&path, "staged\n").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(Path::new("a.txt")).unwrap();
        index.write().unwrap();
        let staged = index.get_path(Path::new("a.txt"), 0).unwrap().id;
        fs::write(&path, "working\n").unwrap();
        fs::write(dir.path().join("untracked.txt"), "keep\n").unwrap();
        let selected = git_stash_save_tracked(dir.path(), "main", &head, "selected").unwrap();
        fs::write(&path, "other stash\n").unwrap();
        let other = git_stash_save_tracked(dir.path(), "main", &head, "other").unwrap();
        let confirmed = apply_selected_stash(dir.path(), "main".into(), head, selected, true)
            .await
            .unwrap();
        assert_eq!(confirmed, Some(true));
        assert_eq!(fs::read_to_string(&path).unwrap(), "working\n");
        assert_eq!(
            fs::read_to_string(dir.path().join("untracked.txt")).unwrap(),
            "keep\n"
        );
        index.read(true).unwrap();
        assert_eq!(index.get_path(Path::new("a.txt"), 0).unwrap().id, staged);
        let state = git_stash_state(dir.path()).unwrap();
        assert_eq!(state.items.len(), 1);
        assert_eq!(state.items[0].oid, other);
    }

    #[tokio::test]
    async fn mobile_stash_pop_conflict_keeps_original_stash() {
        let dir = tempfile::tempdir().unwrap();
        let repo = repository(dir.path());
        let base = commit(&repo, "original\n");
        fs::write(dir.path().join("a.txt"), "stash change\n").unwrap();
        let selected = git_stash_save_tracked(dir.path(), "main", &base, "conflict").unwrap();
        let head = commit(&repo, "committed competing change\n");
        let result =
            apply_selected_stash(dir.path(), "main".into(), head, selected.clone(), true).await;
        assert!(result.is_err());
        let state = git_stash_state(dir.path()).unwrap();
        assert!(state.items.iter().any(|item| item.oid == selected));
        let mut index = repo.index().unwrap();
        index.read(true).unwrap();
        assert!(index.has_conflicts());
    }
}
