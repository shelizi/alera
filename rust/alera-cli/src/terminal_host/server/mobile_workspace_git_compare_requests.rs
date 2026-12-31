//! Comparing commits and the patches between them.

use super::*;

pub(super) const MAX_MOBILE_GIT_COMPARE_ITEMS: usize = 200;

pub(super) async fn read_mobile_workspace_git_comparison(
    runtime_store: &RuntimeStore,
    payload: &Value,
) -> HostResult<Value> {
    let workspace = workspace_for_mobile_git_read(runtime_store, payload).await?;
    let target_commit = require_string_key(payload, "targetCommit")?;
    let base_commit = optional_string_key(payload, "baseCommit");
    let include_branches = mobile_git_include_branches(payload)?;
    let selected_tag = mobile_git_selected_tag(payload)?;
    let roots = known_mobile_git_read_roots(runtime_store, &workspace.path).await?;
    spawn_blocking_workspace("Workspace Git commit comparison", move || {
        let root = open_mobile_git_read_root(&workspace.path, roots)?;
        workspace_git_compare_with_tag(
            root.canonical_path(),
            base_commit.as_deref(),
            &target_commit,
            include_branches,
            selected_tag.as_ref(),
        )
    })
    .await
}

pub(super) async fn read_mobile_workspace_git_revision_patch(
    runtime_store: &RuntimeStore,
    payload: &Value,
) -> HostResult<Value> {
    let workspace = workspace_for_mobile_git_read(runtime_store, payload).await?;
    let target_commit = require_string_key(payload, "targetCommit")?;
    let base_commit = optional_string_key(payload, "baseCommit");
    let relative_path = require_string_key(payload, "relativePath")?;
    let full_context = mobile_git_full_context(payload)?;
    let include_branches = mobile_git_include_branches(payload)?;
    let selected_tag = mobile_git_selected_tag(payload)?;
    let roots = known_mobile_git_read_roots(runtime_store, &workspace.path).await?;
    spawn_blocking_workspace("Workspace Git revision patch", move || {
        let root = open_mobile_git_read_root(&workspace.path, roots)?;
        workspace_git_revision_patch_with_tag(
            root.canonical_path(),
            base_commit.as_deref(),
            &target_commit,
            &relative_path,
            full_context,
            include_branches,
            selected_tag.as_ref(),
        )
    })
    .await
}

/// Never resolve a mobile-supplied branch name, tag or arbitrary Git object.
/// Only HEAD or explicitly opted-in registered repository branch tips can
/// authorize a complete commit SHA.
pub(super) fn checked_mobile_git_commit<'repo>(
    repo: &'repo Repository,
    raw_sha: &str,
    branch_tips: &[Oid],
) -> HostResult<git2::Commit<'repo>> {
    if raw_sha.len() != 40 || !raw_sha.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(HostError::format(
            "A full 40-character Git commit SHA is required.",
        ));
    }
    let oid =
        Oid::from_str(raw_sha).map_err(|_| HostError::format("Git commit SHA is invalid."))?;
    let head = repo
        .head()
        .and_then(|reference| reference.peel_to_commit())
        .map_err(|_| HostError::state("Workspace has no Git HEAD commit."))?;
    let in_head = head.id() == oid || repo.graph_descendant_of(head.id(), oid).unwrap_or(false);
    if !in_head && !mobile_workspace_git_commit_access::reachable_from_any(repo, branch_tips, oid) {
        return Err(HostError::state(
            "Commit is not reachable from the selected workspace HEAD or authorized branch tips.",
        ));
    }
    repo.find_commit(oid)
        .map_err(|_| HostError::state("Commit is unavailable in the selected workspace."))
}

#[cfg(test)]
pub(super) fn workspace_git_revision_patch(
    root: &Path,
    base_commit: Option<&str>,
    target_commit: &str,
    relative_path: &str,
) -> HostResult<Value> {
    workspace_git_revision_patch_with_context(
        root,
        base_commit,
        target_commit,
        relative_path,
        false,
    )
}

#[cfg(test)]
pub(super) fn workspace_git_revision_patch_with_context(
    root: &Path,
    base_commit: Option<&str>,
    target_commit: &str,
    relative_path: &str,
    full_context: bool,
) -> HostResult<Value> {
    workspace_git_revision_patch_scoped(
        root,
        base_commit,
        target_commit,
        relative_path,
        full_context,
        false,
    )
}

#[cfg(test)]
pub(super) fn workspace_git_revision_patch_scoped(
    root: &Path,
    base_commit: Option<&str>,
    target_commit: &str,
    relative_path: &str,
    full_context: bool,
    include_branches: bool,
) -> HostResult<Value> {
    workspace_git_revision_patch_with_tag(
        root,
        base_commit,
        target_commit,
        relative_path,
        full_context,
        include_branches,
        None,
    )
}

pub(super) fn workspace_git_revision_patch_with_tag(
    root: &Path,
    base_commit: Option<&str>,
    target_commit: &str,
    relative_path: &str,
    full_context: bool,
    include_branches: bool,
    selected_tag: Option<&MobileGitSelectedTag>,
) -> HostResult<Value> {
    let path = Path::new(relative_path);
    if !is_workspace_relative_file(path) {
        return Err(HostError::state("Git revision patch path is invalid."));
    }
    let repo = open_mobile_git_repository(root)?;
    let mut branch_tips = mobile_git_authorized_branch_tips(&repo, include_branches)?;
    if let Some(tag) = selected_tag {
        branch_tips.push(resolve_mobile_git_tag(&repo, tag)?);
    }
    let target = checked_mobile_git_commit(&repo, target_commit, &branch_tips)?;
    let base = base_commit
        .map(|sha| checked_mobile_git_commit(&repo, sha, &branch_tips))
        .transpose()?;
    workspace_git_revision_patch_for_commits(
        &repo,
        base,
        target,
        base_commit,
        relative_path,
        full_context,
        include_branches,
        selected_tag,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn workspace_git_revision_patch_for_commits(
    repo: &Repository,
    base: Option<git2::Commit<'_>>,
    target: git2::Commit<'_>,
    base_commit: Option<&str>,
    relative_path: &str,
    full_context: bool,
    include_branches: bool,
    selected_tag: Option<&MobileGitSelectedTag>,
) -> HostResult<Value> {
    let path = Path::new(relative_path);
    let base_tree = base
        .as_ref()
        .map(|commit| commit.tree())
        .transpose()
        .map_err(|error| HostError::state(format!("Git revision patch failed: {error}")))?;
    let target_tree = target
        .tree()
        .map_err(|error| HostError::state(format!("Git revision patch failed: {error}")))?;
    let mut options = mobile_git_diff_options(relative_path, full_context);
    let diff = repo
        .diff_tree_to_tree(base_tree.as_ref(), Some(&target_tree), Some(&mut options))
        .map_err(|error| HostError::state(format!("Git revision patch failed: {error}")))?;
    validate_mobile_full_context_deltas(&diff, path, full_context)?;
    if !diff
        .deltas()
        .any(|delta| delta.old_file().path() == Some(path) || delta.new_file().path() == Some(path))
    {
        return Err(HostError::state(
            "File has no changes between selected commits.",
        ));
    }
    let (patch, truncated) =
        mobile_workspace_git_patch_budget::print(&diff, MAX_MOBILE_GIT_DIFF_BYTES, |delta| {
            delta.old_file().path() == Some(path) || delta.new_file().path() == Some(path)
        })
        .map_err(|error| HostError::state(format!("Git revision patch failed: {error}")))?;
    Ok(json!({
        "baseCommit": base_commit,
        "targetCommit": target.id().to_string(),
        "relativePath": relative_path,
        "patch": String::from_utf8_lossy(&patch),
        "truncated": truncated,
        "fullContext": full_context,
        "includeBranches": include_branches,
        "selectedTag": selected_tag,
    }))
}

pub(super) fn mobile_git_authorized_branch_tips(
    repo: &Repository,
    include_branches: bool,
) -> HostResult<Vec<Oid>> {
    if !include_branches {
        return Ok(Vec::new());
    }
    let mut tips = mobile_git_branch_refs(repo)?
        .into_iter()
        .map(|reference| reference.oid)
        .collect::<Vec<_>>();
    tips.sort_unstable();
    tips.dedup();
    Ok(tips)
}

#[cfg(test)]
pub(super) fn workspace_git_compare(
    root: &Path,
    base_commit: Option<&str>,
    target_commit: &str,
) -> HostResult<Value> {
    workspace_git_compare_scoped(root, base_commit, target_commit, false)
}

#[cfg(test)]
pub(super) fn workspace_git_compare_scoped(
    root: &Path,
    base_commit: Option<&str>,
    target_commit: &str,
    include_branches: bool,
) -> HostResult<Value> {
    workspace_git_compare_with_tag(root, base_commit, target_commit, include_branches, None)
}
pub(super) fn workspace_git_compare_with_tag(
    root: &Path,
    base_commit: Option<&str>,
    target_commit: &str,
    include_branches: bool,
    selected_tag: Option<&MobileGitSelectedTag>,
) -> HostResult<Value> {
    let repo = open_mobile_git_repository(root)?;
    let mut branch_tips = mobile_git_authorized_branch_tips(&repo, include_branches)?;
    if let Some(tag) = selected_tag {
        branch_tips.push(resolve_mobile_git_tag(&repo, tag)?);
    }
    let target = checked_mobile_git_commit(&repo, target_commit, &branch_tips)?;
    let base = base_commit
        .map(|sha| checked_mobile_git_commit(&repo, sha, &branch_tips))
        .transpose()?;
    workspace_git_compare_for_commits(
        &repo,
        base,
        target,
        base_commit,
        include_branches,
        selected_tag,
    )
}

pub(super) fn workspace_git_compare_for_commits(
    repo: &Repository,
    base: Option<git2::Commit<'_>>,
    target: git2::Commit<'_>,
    base_commit: Option<&str>,
    include_branches: bool,
    selected_tag: Option<&MobileGitSelectedTag>,
) -> HostResult<Value> {
    let base_tree = base
        .as_ref()
        .map(|commit| commit.tree())
        .transpose()
        .map_err(|error| HostError::state(format!("Git comparison failed: {error}")))?;
    let target_tree = target
        .tree()
        .map_err(|error| HostError::state(format!("Git comparison failed: {error}")))?;
    let diff = repo
        .diff_tree_to_tree(base_tree.as_ref(), Some(&target_tree), None)
        .map_err(|error| HostError::state(format!("Git comparison failed: {error}")))?;
    let mut items = Vec::new();
    for delta in diff.deltas() {
        let old_path = delta.old_file().path().and_then(Path::to_str);
        let new_path = delta.new_file().path().and_then(Path::to_str);
        let Some(relative_path) = new_path.or(old_path) else {
            continue;
        };
        if is_protected_workspace_path(Path::new(relative_path)) {
            continue;
        }
        let status = match delta.status() {
            Delta::Added => "added",
            Delta::Deleted => "deleted",
            Delta::Renamed => "renamed",
            Delta::Copied => "copied",
            Delta::Typechange => "typechange",
            _ => "modified",
        };
        items.push(json!({
            "relativePath": relative_path,
            "oldPath": old_path,
            "newPath": new_path,
            "status": status,
        }));
        if items.len() > MAX_MOBILE_GIT_COMPARE_ITEMS {
            break;
        }
    }
    let truncated = items.len() > MAX_MOBILE_GIT_COMPARE_ITEMS;
    items.truncate(MAX_MOBILE_GIT_COMPARE_ITEMS);
    Ok(json!({
        "baseCommit": base_commit,
        "targetCommit": target.id().to_string(),
        "items": items,
        "truncated": truncated,
        "includeBranches": include_branches,
        "selectedTag": selected_tag,
    }))
}

#[cfg(test)]
#[path = "mobile_workspace_git_compare_requests_tests.rs"]
mod tests;
