//! Patches of uncommitted changes.

use super::*;

pub(super) const MAX_MOBILE_GIT_DIFF_BYTES: usize = 512 * 1024;

// A non-truncated textual patch can never fit this many context lines and
// still omit more source: each context line costs at least its patch prefix.
// Do not accept an arbitrary context size from the phone.
pub(super) const MOBILE_GIT_FULL_CONTEXT_LINES: u32 = MAX_MOBILE_GIT_DIFF_BYTES as u32;

pub(super) fn mobile_git_full_context(payload: &Value) -> HostResult<bool> {
    match payload.get("fullContext") {
        None => Ok(false),
        Some(Value::Bool(value)) => Ok(*value),
        _ => Err(HostError::format("fullContext must be a boolean.")),
    }
}

pub(super) fn mobile_git_diff_options(relative_path: &str, full_context: bool) -> DiffOptions {
    let mut options = DiffOptions::new();
    options.pathspec(relative_path).disable_pathspec_match(true);
    if full_context {
        options.context_lines(MOBILE_GIT_FULL_CONTEXT_LINES);
    }
    options
}

// The full-context request is still scoped to a single exact changed path.
// A directory/pathspec must not expand into other files' contents.
pub(super) fn validate_mobile_full_context_deltas(
    diff: &git2::Diff<'_>,
    path: &Path,
    full_context: bool,
) -> HostResult<()> {
    if full_context
        && diff.deltas().any(|delta| {
            delta.old_file().path() != Some(path) && delta.new_file().path() != Some(path)
        })
    {
        return Err(HostError::state(
            "Full-file context requires one exact file path.",
        ));
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum MobileGitDiffArea {
    Staged,
    Unstaged,
    Untracked,
}

impl MobileGitDiffArea {
    pub(super) fn from_payload(payload: &Value) -> HostResult<Option<Self>> {
        match payload.get("area") {
            None => Ok(None),
            Some(Value::String(area)) if area == "staged" => Ok(Some(Self::Staged)),
            Some(Value::String(area)) if area == "unstaged" => Ok(Some(Self::Unstaged)),
            Some(Value::String(area)) if area == "untracked" => Ok(Some(Self::Untracked)),
            _ => Err(HostError::format("Invalid Git diff area.")),
        }
    }

    pub(super) fn wire_name(self) -> &'static str {
        match self {
            Self::Staged => "staged",
            Self::Unstaged => "unstaged",
            Self::Untracked => "untracked",
        }
    }
}

pub(super) async fn read_mobile_workspace_diff(
    runtime_store: &RuntimeStore,
    payload: &Value,
) -> HostResult<Value> {
    let workspace = workspace_for_mobile_git_read(runtime_store, payload).await?;
    let requested_path = require_string_key(payload, "relativePath")?;
    let full_context = mobile_git_full_context(payload)?;
    let area = MobileGitDiffArea::from_payload(payload)?;
    let snapshot = mobile_workspace_git_diff_snapshot::Request::from_payload(payload)?;
    let known_roots = known_mobile_git_read_roots(runtime_store, &workspace.path).await?;
    spawn_blocking_workspace("Workspace Git diff", move || {
        let root = open_mobile_git_read_root(&workspace.path, known_roots)?;
        let result = workspace_git_patch_scoped(root.canonical_path(), &requested_path, full_context, area)?;
        snapshot.response(json!({"workspaceId":workspace.id,"projectId":workspace.project_id,
            "instanceId":workspace.instance_id}), root.canonical_path(), result)
    })
    .await
}

#[cfg(test)]
pub(super) fn workspace_git_patch(root: &Path, relative_path: &str) -> HostResult<Value> {
    workspace_git_patch_with_context(root, relative_path, false)
}

#[cfg(test)]
pub(super) fn workspace_git_patch_with_context(
    root: &Path,
    relative_path: &str,
    full_context: bool,
) -> HostResult<Value> {
    workspace_git_patch_scoped(root, relative_path, full_context, None)
}

pub(super) fn workspace_git_patch_scoped(
    root: &Path,
    relative_path: &str,
    full_context: bool,
    area: Option<MobileGitDiffArea>,
) -> HostResult<Value> {
    let path = Path::new(relative_path);
    if path.as_os_str().is_empty()
        || path
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
        || is_protected_workspace_path(path)
    {
        return Err(HostError::state("Workspace Git diff path is invalid."));
    }
    let requested = root.join(path);
    if requested.exists() {
        let canonical = dunce::canonicalize(&requested)
            .map_err(|_| HostError::state("Workspace Git diff path is unavailable."))?;
        if !canonical.starts_with(root) {
            return Err(HostError::state(
                "Workspace Git diff cannot leave the workspace.",
            ));
        }
    }
    let repo = Repository::open(root)
        .map_err(|_| HostError::state("Workspace is not a Git repository."))?;
    let actual_root = repo
        .workdir()
        .and_then(|directory| dunce::canonicalize(directory).ok())
        .ok_or_else(|| HostError::state("Workspace Git worktree is unavailable."))?;
    if actual_root != root {
        return Err(HostError::state(
            "Workspace Git root is not the selected workspace.",
        ));
    }
    workspace_git_patch_in_repository(&repo, relative_path, full_context, area)
}

pub(super) fn workspace_git_patch_in_repository(
    repo: &Repository,
    relative_path: &str,
    full_context: bool,
    area: Option<MobileGitDiffArea>,
) -> HostResult<Value> {
    let path = Path::new(relative_path);
    let mut options = mobile_git_diff_options(relative_path, full_context);
    // Preserve the original HEAD-to-worktree request for older phones.
    let tree = match area {
        None | Some(MobileGitDiffArea::Staged) => match repo.head() {
            Ok(head) => Some(head.peel_to_tree().map_err(|_| {
                HostError::state("Workspace has no Git HEAD to compare.")
            })?),
            Err(error) if area == Some(MobileGitDiffArea::Staged)
                && error.code() == git2::ErrorCode::UnbornBranch => None,
            Err(_) => return Err(HostError::state("Workspace has no Git HEAD to compare.")),
        },
        _ => None,
    };
    let diff = match area {
        None => repo.diff_tree_to_workdir_with_index(tree.as_ref(), Some(&mut options)),
        Some(MobileGitDiffArea::Staged) => {
            repo.diff_tree_to_index(tree.as_ref(), None, Some(&mut options))
        }
        Some(MobileGitDiffArea::Unstaged) => {
            repo.diff_index_to_workdir(None, Some(&mut options))
        }
        Some(MobileGitDiffArea::Untracked) => {
            options.include_untracked(true).show_untracked_content(true);
            repo.diff_index_to_workdir(None, Some(&mut options))
        }
    }
    .map_err(|error| HostError::state(format!("Git diff failed: {error}")))?;
    validate_mobile_full_context_deltas(&diff, path, full_context || area.is_some())?;
    let (patch, truncated) = mobile_workspace_git_patch_budget::print(&diff, MAX_MOBILE_GIT_DIFF_BYTES, |delta| {
        area != Some(MobileGitDiffArea::Untracked) || delta.status() == git2::Delta::Untracked
    })
    .map_err(|error| HostError::state(format!("Git diff failed: {error}")))?;
    let mut response = json!({
        "relativePath": relative_path,
        "patch": String::from_utf8_lossy(&patch),
        "truncated": truncated,
        "fullContext": full_context,
    });
    if let Some(area) = area {
        response["area"] = json!(area.wire_name());
    }
    Ok(response)
}

#[cfg(test)]
#[path = "mobile_workspace_git_diff_requests_tests.rs"]
mod tests;
