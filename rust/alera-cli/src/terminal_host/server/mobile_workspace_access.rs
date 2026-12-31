//! Which workspace folders and paths a phone request may reach.

use super::*;

/// A Git request names one file below the workspace root, outside its metadata.
pub(super) fn is_workspace_relative_file(path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && path
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
        && !is_protected_workspace_path(path)
}

/// A preview path is already spelled plainly and brings no root of its own.
/// Each preview says which characters it refuses.
pub(super) fn is_plain_preview_path(
    path: &str,
    payload: &Value,
    refused: impl Fn(char) -> bool,
) -> bool {
    path.len() <= 4096
        && !path.chars().any(refused)
        && !path
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
        && !Path::new(path).is_absolute()
        && payload.get("cwd").is_none()
}

pub(super) fn open_mobile_git_repository(root: &Path) -> HostResult<Repository> {
    let repo = Repository::open(root)
        .map_err(|_| HostError::state("Workspace is not a Git repository."))?;
    let actual_root = repo
        .workdir()
        .and_then(|directory| dunce::canonicalize(directory).ok())
        .ok_or_else(|| HostError::state("Workspace Git worktree is unavailable."))?;
    if actual_root != root {
        return Err(HostError::state(
            "Git root does not match the selected workspace.",
        ));
    }
    Ok(repo)
}

pub(super) async fn workspace_for_mobile_file_request(
    runtime_store: &RuntimeStore,
    payload: &Value,
) -> HostResult<Workspace> {
    let workspace_id = require_string_key(payload, "workspaceId")?;
    runtime_store
        .find_workspace(&workspace_id)
        .await
        .map_err(|error| HostError::state(error.to_string()))?
        .ok_or_else(|| HostError::state(format!("Workspace not found: {workspace_id}")))
}

pub(super) async fn workspace_for_mobile_git_read(
    runtime_store: &RuntimeStore,
    payload: &Value,
) -> HostResult<GitReadWorkspace> {
    let workspace_id = require_string_key(payload, "workspaceId")?;
    runtime_store
        .find_git_read_workspace(&workspace_id)
        .await
        .map_err(|error| HostError::state(error.to_string()))?
        .ok_or_else(|| HostError::state(format!("Workspace not found: {workspace_id}")))
}

pub(super) async fn mobile_workspace_file_root(
    runtime_store: &RuntimeStore,
    payload: &Value,
    workspace: &Workspace,
) -> HostResult<String> {
    let candidate = optional_string_key(payload, "cwd").unwrap_or_else(|| workspace.path.clone());
    let roots = known_workspace_paths(runtime_store).await?;
    let display_candidate = candidate.clone();
    spawn_blocking_workspace("Workspace root validation", move || {
        let candidate_root = dunce::canonicalize(&candidate).map_err(|error| {
            HostError::state(format!("Codex working directory is unavailable: {error}"))
        })?;
        let roots = roots
            .iter()
            .filter_map(|path| dunce::canonicalize(path).ok())
            .collect();
        if !candidate_root.is_dir() {
            return Err(HostError::state(format!(
                "Codex working directory is not a directory: {}",
                candidate_root.display()
            )));
        }
        validated_mobile_workspace_root(&candidate_root, roots).map_err(|error| {
            HostError::state(format!(
                "Codex working directory is unavailable: {} ({error})",
                Path::new(&display_candidate).display()
            ))
        })
    })
    .await
}

pub(super) async fn known_workspace_paths(runtime_store: &RuntimeStore) -> HostResult<Vec<String>> {
    Ok(runtime_store
        .list_all_workspaces()
        .await
        .map_err(|error| HostError::state(error.to_string()))?
        .into_iter()
        .map(|workspace| workspace.path)
        .collect())
}

// Only for a read confined to the exact registered workspace root. Nested
// repositories, cross-workspace operations and writes need the full registry.
pub(super) async fn known_mobile_git_read_roots(
    runtime_store: &RuntimeStore,
    candidate: &str,
) -> HostResult<Vec<String>> {
    runtime_store
        .git_status_root_candidates(candidate)
        .await
        .map_err(|error| HostError::state(error.to_string()))
}

/// Resolve a regular file under the same pinned workspace boundary as Explorer properties.
pub(in crate::terminal_host::server) async fn validate_mobile_desktop_file(
    store: &RuntimeStore,
    workspace_id: &str,
    relative_path: &str,
    include_hidden: bool,
) -> HostResult<Workspace> {
    let workspace =
        workspace_for_mobile_file_request(store, &json!({"workspaceId":workspace_id})).await?;
    if workspace.status != alera_core::runtime::WorkspaceStatus::Active
        || workspace.archived_at.is_some()
    {
        return Err(HostError::state("Select an active workspace"));
    }
    let roots = known_workspace_paths(store).await?;
    let path = relative_path.to_owned();
    let root_path = workspace.path.clone();
    spawn_blocking_workspace("Desktop navigation file validation", move || {
        let root = open_validated_mobile_workspace_root(&root_path, roots.clone())?;
        mobile_workspace_directory_relocate::check_registered_boundaries(&root, &roots, &path, "")?;
        alera_core::workspace_files::inspect_workspace_entry_details(
            &root,
            &path,
            false,
            include_hidden,
            false,
        )
        .map_err(workspace_file_error)?;
        Ok(())
    })
    .await?;
    Ok(workspace)
}

pub(super) async fn spawn_blocking_workspace<T: Send + 'static>(
    operation: &'static str,
    task: impl FnOnce() -> HostResult<T> + Send + 'static,
) -> HostResult<T> {
    tokio::task::spawn_blocking(task)
        .await
        .map_err(|error| HostError::state(format!("{operation} failed: {error}")))?
}

pub(super) fn absolute_workspace_file_target(
    requested: &str,
    roots: Vec<String>,
) -> HostResult<(WorkspaceFileRoot, String)> {
    let candidate = dunce::canonicalize(requested)
        .map_err(|_| HostError::state("Workspace file is unavailable."))?;
    let root = roots
        .into_iter()
        .filter_map(|root| open_workspace_file_root(&root).ok())
        .filter(|root| candidate.starts_with(root.canonical_path()))
        .max_by_key(|root| root.canonical_path().components().count())
        .ok_or_else(|| HostError::state("Workspace file is outside known workspaces."))?;
    let relative = candidate
        .strip_prefix(root.canonical_path())
        .ok()
        .and_then(|path| path.to_str())
        .filter(|path| !path.is_empty())
        .ok_or_else(|| HostError::state("Workspace file path is invalid."))?;
    let relative = relative.to_string();
    #[cfg(windows)]
    let relative = relative.replace('\\', "/");
    Ok((root, relative))
}

// The exact registered root is already the deepest possible authorization
// boundary. Opening it verifies its directory handle against the canonical
// path; no unrelated registered directory can make that boundary narrower.
// Keep the original containment/protected-path validation for aliases or
// descendants, and do not cache directory handles or authorization.
pub(super) fn open_mobile_git_read_root(
    candidate: &str,
    roots: Vec<String>,
) -> HostResult<WorkspaceFileRoot> {
    if roots.iter().any(|root| root == candidate) {
        return open_workspace_file_root(candidate).map_err(workspace_file_error);
    }
    open_validated_mobile_workspace_root(candidate, roots)
}

pub(super) fn open_validated_mobile_workspace_root(
    candidate: &str,
    roots: Vec<String>,
) -> HostResult<WorkspaceFileRoot> {
    let candidate_root = open_workspace_file_root(candidate).map_err(workspace_file_error)?;
    let known_roots = roots
        .into_iter()
        .filter_map(|root| open_workspace_file_root(&root).ok())
        .map(|root| root.canonical_path().to_path_buf())
        .collect();
    validated_mobile_workspace_root(candidate_root.canonical_path(), known_roots).map_err(
        |error| {
            HostError::state(format!(
                "Codex working directory is unavailable: {} ({error})",
                Path::new(candidate).display()
            ))
        },
    )?;
    Ok(candidate_root)
}

pub(super) fn validated_mobile_workspace_root(
    candidate: &Path,
    roots: Vec<PathBuf>,
) -> HostResult<String> {
    let root = roots
        .into_iter()
        .filter(|root| candidate.starts_with(root))
        .max_by_key(|root| root.components().count())
        .ok_or_else(|| HostError::state("outside known workspaces"))?;
    let relative = candidate
        .strip_prefix(&root)
        .map_err(|_| HostError::state("outside known workspaces"))?;
    if is_protected_workspace_path(relative) {
        return Err(HostError::state("protected workspace metadata"));
    }
    Ok(candidate.to_string_lossy().into_owned())
}

pub(super) fn workspace_file_error(
    error: alera_core::workspace_files::WorkspaceFileError,
) -> HostError {
    HostError::state(error.to_string())
}

#[cfg(all(test, unix))]
#[path = "mobile_workspace_file_requests_platform_tests.rs"]
mod platform_tests;

#[cfg(test)]
#[path = "mobile_workspace_path_check_tests.rs"]
mod path_check_tests;
#[cfg(test)]
#[path = "mobile_workspace_access_tests.rs"]
mod tests;
