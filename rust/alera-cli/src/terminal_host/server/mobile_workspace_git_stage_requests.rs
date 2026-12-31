//! Staging, unstaging and the reviewed commit.

use super::*;
use alera_core::git::{apply_index_changes, HeadIndexEntries, IndexChange};

pub(super) async fn update_mobile_workspace_git_stage(
    runtime_store: &RuntimeStore,
    payload: &Value,
) -> HostResult<Value> {
    let workspace = workspace_for_mobile_file_request(runtime_store, payload).await?;
    let path = require_string_key(payload, "relativePath")?;
    let stage = payload
        .get("stage")
        .and_then(Value::as_bool)
        .ok_or_else(|| HostError::format("Git staging action must be a boolean"))?;
    let roots = known_workspace_paths(runtime_store).await?;
    spawn_blocking_workspace("Workspace Git staging", move || {
        let root = open_validated_mobile_workspace_root(&workspace.path, roots)?;
        mutate_mobile_git_stage(root.canonical_path(), &path, stage)
    })
    .await
}

pub(super) async fn update_mobile_workspace_git_stage_batch(
    store: &RuntimeStore,
    payload: &Value,
) -> HostResult<Value> {
    let workspace = workspace_for_mobile_file_request(store, payload).await?;
    if workspace.status != alera_core::runtime::WorkspaceStatus::Active
        || workspace.archived_at.is_some()
    {
        return Err(HostError::state("Select an active workspace"));
    }
    let stage = payload
        .get("stage")
        .and_then(Value::as_bool)
        .ok_or_else(|| HostError::format("Missing staging action"))?;
    let raw = payload
        .get("relativePaths")
        .and_then(Value::as_array)
        .ok_or_else(|| HostError::format("Missing file selection"))?;
    if raw.is_empty() || raw.len() > MAX_MOBILE_GIT_STATUS_ITEMS {
        return Err(HostError::format("Select 1 to 200 visible changed files"));
    }
    let paths = raw
        .iter()
        .map(|value| {
            value
                .as_str()
                .filter(|path| !path.is_empty() && path.len() <= 4096)
                .map(str::to_owned)
                .ok_or_else(|| HostError::format("Invalid file selection"))
        })
        .collect::<HostResult<Vec<_>>>()?;
    let roots = known_workspace_paths(store).await?;
    spawn_blocking_workspace("Batch Git staging", move || {
        let root = open_validated_mobile_workspace_root(&workspace.path, roots)?;
        mutate_mobile_git_stage_batch(root.canonical_path(), &paths, stage)?;
        Ok(json!({"workspaceId":workspace.id,"relativePaths":paths,"staged":stage}))
    })
    .await
}

pub(super) fn mutate_mobile_git_stage(
    root: &Path,
    relative_path: &str,
    stage: bool,
) -> HostResult<Value> {
    mutate_mobile_git_stage_batch(root, &[relative_path.to_owned()], stage)?;
    Ok(json!({"relativePath":relative_path,"staged":stage}))
}

pub(super) fn mutate_mobile_git_stage_batch(
    root: &Path,
    paths: &[String],
    stage: bool,
) -> HostResult<()> {
    let repo = open_mobile_git_repository(root)?;
    let mut index = repo
        .index()
        .map_err(|error| HostError::state(format!("Git index failed: {error}")))?;
    index
        .read(true)
        .map_err(|_| HostError::state("Git index unavailable"))?;
    // Work in a single in-memory index and persist only after every file has
    // been validated. Compare the original index entries against a fresh read
    // before writing, to detect intervening external staging.
    let original = index
        .iter()
        .map(|entry| {
            (
                entry.path,
                entry.id,
                entry.mode,
                entry.flags,
                entry.flags_extended,
            )
        })
        .collect::<Vec<_>>();
    let observed_head = repo.head();
    let head = observed_head
        .as_ref()
        .ok()
        .map(|head| (head.name().ok().map(str::to_owned), head.target()));
    // Build the immutable HEAD index once, from the same observation that
    // the final HEAD/index guard checks. Stage never needs this baseline.
    let mut head_index = if stage || paths.is_empty() {
        None
    } else {
        mobile_git_head_index(observed_head)?
    };
    // Resolve the exact selected paths in one status pass before mutating the
    // in-memory index. The final fresh HEAD/index guard remains authoritative.
    let statuses = mobile_git_stage_statuses(&repo, paths)?;
    let changes = paths
        .iter()
        .zip(statuses)
        .map(|(relative_path, status)| {
            mobile_git_stage_change(root, &index, relative_path, stage, status)
        })
        .collect::<HostResult<Vec<_>>>()?;
    apply_mobile_git_changes(&mut index, &changes, head_index.as_mut(), stage)?;
    let fresh = open_mobile_git_repository(root)?;
    let mut current = fresh
        .index()
        .map_err(|_| HostError::state("Git index unavailable"))?;
    current
        .read(true)
        .map_err(|_| HostError::state("Git index unavailable"))?;
    let entries = current
        .iter()
        .map(|entry| {
            (
                entry.path,
                entry.id,
                entry.mode,
                entry.flags,
                entry.flags_extended,
            )
        })
        .collect::<Vec<_>>();
    if entries != original
        || fresh
            .head()
            .ok()
            .map(|head| (head.name().ok().map(str::to_owned), head.target()))
            != head
    {
        return Err(HostError::state(
            "HEAD or index changed; refresh before staging",
        ));
    }
    index
        .write()
        .map_err(|error| HostError::state(format!("Git index write failed: {error}")))?;
    Ok(())
}

/// `None` before the first commit.
pub(super) fn mobile_git_head_index<'repo>(
    head: Result<git2::Reference<'repo>, git2::Error>,
) -> HostResult<Option<HeadIndexEntries<'repo>>> {
    let error = |error: git2::Error| HostError::state(format!("Git HEAD index failed: {error}"));
    let tree = match head {
        Ok(head) => Some(head.peel_to_tree().map_err(error)?),
        Err(err) if err.code() == git2::ErrorCode::UnbornBranch => None,
        Err(err) => return Err(error(err)),
    };
    tree.map(|tree| HeadIndexEntries::new(tree, false))
        .transpose()
        .map_err(error)
}

pub(super) fn apply_mobile_git_stage(
    root: &Path,
    repo: &Repository,
    index: &mut Index,
    relative_path: &str,
    stage: bool,
) -> HostResult<()> {
    let path = mobile_git_stage_path(relative_path)?;
    let status = repo
        .status_file(path)
        .map_err(|_| HostError::state("Git stage path is not a changed file."))?;
    let change = mobile_git_stage_change(root, index, relative_path, stage, status)?;
    let mut head_index = if stage {
        None
    } else {
        mobile_git_head_index(repo.head())?
    };
    apply_mobile_git_changes(index, &[change], head_index.as_mut(), stage)
}

pub(super) fn apply_mobile_git_changes(
    index: &mut Index,
    changes: &[IndexChange],
    head_index: Option<&mut HeadIndexEntries<'_>>,
    stage: bool,
) -> HostResult<()> {
    let action = if stage { "stage" } else { "unstage" };
    apply_index_changes(index, changes, head_index)
        .map_err(|error| HostError::state(format!("Git {action} failed: {error}")))
}

pub(super) fn mobile_git_stage_path(relative_path: &str) -> HostResult<&Path> {
    let path = Path::new(relative_path);
    if relative_path.contains('\0') || !is_workspace_relative_file(path) {
        return Err(HostError::state(
            "Git stage path must be one workspace-relative file.",
        ));
    }
    Ok(path)
}

pub(super) fn mobile_git_stage_statuses(
    repo: &Repository,
    paths: &[String],
) -> HostResult<Vec<Status>> {
    // Preserve the single-file path and avoid constructing a status list for
    // the common one-row operation.
    let not_changed = || HostError::state("Git stage path is not a changed file.");
    if paths.len() <= 1 {
        return paths
            .iter()
            .map(|raw| {
                let path = mobile_git_stage_path(raw)?;
                repo.status_file(path).map_err(|_| not_changed())
            })
            .collect();
    }
    let mut requested = std::collections::HashSet::with_capacity(paths.len());
    let mut exact = Vec::with_capacity(paths.len());
    let mut options = StatusOptions::new();
    options
        .include_untracked(true)
        .recurse_untracked_dirs(true)
        .include_ignored(false)
        .include_unmodified(false)
        .disable_pathspec_match(true);
    for raw in paths {
        let path = mobile_git_stage_path(raw)?;
        // libgit2 pathspecs are repository-relative with forward slashes.
        let name = path
            .components()
            .map(|part| part.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/");
        if !requested.insert(name.clone()) {
            return Err(HostError::format("Duplicate staged file selection"));
        }
        options.pathspec(name.as_str());
        exact.push(name);
    }
    let statuses = repo
        .statuses(Some(&mut options))
        .map_err(|error| HostError::state(format!("Git status failed: {error}")))?;
    let mut observed = std::collections::HashMap::with_capacity(exact.len());
    for entry in statuses.iter() {
        let Ok(path) = entry.path() else { continue };
        // A literal directory or prefix must never authorize its children.
        if requested.contains(path) && observed.insert(path.to_owned(), entry.status()).is_some() {
            return Err(not_changed());
        }
    }
    exact
        .iter()
        .map(|path| observed.get(path.as_str()).copied().ok_or_else(not_changed))
        .collect()
}

/// The checks of one path. Nothing is changed until the whole selection passed.
pub(super) fn mobile_git_stage_change(
    root: &Path,
    index: &Index,
    relative_path: &str,
    stage: bool,
    status: Status,
) -> HostResult<IndexChange> {
    let path = mobile_git_stage_path(relative_path)?;
    if status.contains(Status::CONFLICTED)
        || status.intersects(Status::INDEX_RENAMED | Status::WT_RENAMED)
    {
        return Err(HostError::state(
            "Conflicted or renamed paths need desktop Git review first.",
        ));
    }
    if stage {
        let has_worktree_changes = status.intersects(
            Status::WT_NEW | Status::WT_MODIFIED | Status::WT_DELETED | Status::WT_TYPECHANGE,
        );
        if !has_worktree_changes {
            return Err(HostError::state("There are no new file changes to stage."));
        }
        if status.contains(Status::WT_DELETED) {
            if index.get_path(path, 0).is_none() {
                return Err(HostError::state("Cannot stage a deleted untracked file."));
            }
            Ok(IndexChange::Remove(path.to_path_buf()))
        } else {
            // Use the same no-follow file verification as the file browser.
            // Do not let an untrusted mobile path add a symlink or directory.
            let handle =
                open_workspace_file_root(&root.to_string_lossy()).map_err(workspace_file_error)?;
            read_workspace_file_range_from_root(&handle, relative_path, 0, 1)
                .map_err(workspace_file_error)?;
            Ok(IndexChange::Add(path.to_path_buf()))
        }
    } else {
        if !status.intersects(
            Status::INDEX_NEW
                | Status::INDEX_MODIFIED
                | Status::INDEX_DELETED
                | Status::INDEX_TYPECHANGE,
        ) {
            return Err(HostError::state("There are no staged changes to unstage."));
        }
        Ok(IndexChange::RestoreHead(path.to_path_buf()))
    }
}

pub(super) async fn mobile_reviewed_git_commit(
    store: &RuntimeStore,
    operation: MobileWorkspaceFileOperation,
    payload: &Value,
) -> HostResult<Value> {
    let workspace = workspace_for_mobile_file_request(store, payload).await?;
    if workspace.status != alera_core::runtime::WorkspaceStatus::Active
        || workspace.archived_at.is_some()
    {
        return Err(HostError::state(
            "Select an active workspace before committing.",
        ));
    }
    let roots = known_workspace_paths(store).await?;
    let path = workspace.path.clone();
    let root = spawn_blocking_workspace("Commit workspace validation", move || {
        let root = open_validated_mobile_workspace_root(&path, roots)?;
        open_mobile_git_repository(root.canonical_path())?;
        Ok(root.canonical_path().to_path_buf())
    })
    .await?;
    let workspace_id = workspace.id;
    if operation == MobileWorkspaceFileOperation::WorkspaceGitCommitPreview {
        return spawn_blocking_workspace("Staged commit preview", move || {
            let preview = alera_core::git::staged_commit_snapshot(&root)
                .map_err(|error| HostError::state(error.to_string()))?;
            Ok(json!({"workspaceId": workspace_id, "branch":preview.branch,
                "headOid":preview.head_oid,"indexTreeOid":preview.index_tree_oid,
                "stagedFiles":preview.staged_files,"paths":preview.paths}))
        })
        .await;
    }
    let branch = require_string_key(payload, "expectedBranch")?;
    let head = require_string_key(payload, "expectedHeadOid")?;
    let index = require_string_key(payload, "expectedIndexTreeOid")?;
    if branch.is_empty()
        || branch.len() > 255
        || [&head, &index]
            .iter()
            .any(|id| id.len() != 40 || !id.bytes().all(|byte| byte.is_ascii_hexdigit()))
    {
        return Err(HostError::format(
            "An exact reviewed branch, HEAD and index tree are required.",
        ));
    }
    if operation == MobileWorkspaceFileOperation::WorkspaceGitCommitPatch {
        let path = require_string_key(payload, "relativePath")?;
        return spawn_blocking_workspace("Reviewed staged file patch", move || {
            let mut result = workspace_reviewed_staged_patch(&root, &branch, &head, &index, &path)?;
            result["workspaceId"] = json!(workspace_id);
            Ok(result)
        })
        .await;
    }
    if operation == MobileWorkspaceFileOperation::WorkspaceGitCommitMessage {
        let settings = store
            .effective_ai_assist_settings()
            .await
            .map_err(|_| HostError::state("AI Assist settings unavailable"))?;
        // Reuse Native's isolated Codex/Claude read-only runner. A retained
        // control stream keeps the generation alive until its bounded timeout.
        let (controller, keepalive) = tokio::io::duplex(1);
        let mut result = crate::ai_commit_commands::generate_reviewed_commit_message(
            settings, &root, &branch, &head, &index, controller,
        )
        .await
        .map_err(|error| HostError::state(error.to_string()))?;
        drop(keepalive);
        result["workspaceId"] = json!(workspace_id);
        return Ok(result);
    }
    let message = require_string_key(payload, "message")?;
    spawn_blocking_workspace("Reviewed Git commit", move || {
        let oid = alera_core::git::commit_reviewed_staged(&root, &branch, &head, &index, &message)
            .map_err(|error| HostError::state(error.to_string()))?;
        Ok(
            json!({"workspaceId":workspace_id,"branch":branch,"parentOid":head,
            "indexTreeOid":index,"commitOid":oid}),
        )
    })
    .await
}

pub(super) fn workspace_reviewed_staged_patch(
    root: &Path,
    branch: &str,
    head: &str,
    index: &str,
    relative_path: &str,
) -> HostResult<Value> {
    let path = Path::new(relative_path);
    if !is_workspace_relative_file(path) {
        return Err(HostError::state(
            "Staged patch requires one workspace-relative file.",
        ));
    }
    let observed = alera_core::git::staged_commit_snapshot(root)
        .map_err(|error| HostError::state(error.to_string()))?;
    if observed.branch != branch || observed.head_oid != head || observed.index_tree_oid != index {
        return Err(HostError::state(
            "Staged changes or HEAD changed. Refresh the review.",
        ));
    }
    let repo = open_mobile_git_repository(root)?;
    let base = repo
        .find_commit(Oid::from_str(head).map_err(|_| HostError::format("Invalid HEAD"))?)
        .and_then(|commit| commit.tree())
        .map_err(|_| HostError::state("Reviewed HEAD unavailable"))?;
    let target = repo
        .find_tree(Oid::from_str(index).map_err(|_| HostError::format("Invalid index tree"))?)
        .map_err(|_| HostError::state("Reviewed index tree unavailable"))?;
    let mut options = mobile_git_diff_options(relative_path, false);
    let diff = repo
        .diff_tree_to_tree(Some(&base), Some(&target), Some(&mut options))
        .map_err(|error| HostError::state(format!("Staged diff failed: {error}")))?;
    validate_mobile_full_context_deltas(&diff, path, true)?;
    if diff.deltas().len() == 0 {
        return Err(HostError::state(
            "File has no changes in the reviewed staged tree.",
        ));
    }
    let (bytes, truncated) =
        mobile_workspace_git_patch_budget::print(&diff, MAX_MOBILE_GIT_DIFF_BYTES, |_| true)
            .map_err(|error| HostError::state(format!("Staged patch failed: {error}")))?;
    Ok(
        json!({"branch":branch,"headOid":head,"indexTreeOid":index,"relativePath":relative_path,
        "patch":String::from_utf8_lossy(&bytes),"truncated":truncated}),
    )
}

#[cfg(test)]
#[path = "mobile_workspace_git_stage_requests_tests.rs"]
mod tests;
