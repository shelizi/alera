//! Read-only bounded commit previews and tree comparisons.
use super::{repo_in, MAX_PATCH};
use git2::{BranchType, DiffFormat, DiffOptions, Oid};
use std::path::Path;

fn bounded_patch(diff: &git2::Diff<'_>) -> Result<String, String> {
    let mut patch = String::new();
    diff.print(DiffFormat::Patch, |_, _, line| {
        if patch.len() < MAX_PATCH {
            if matches!(line.origin(), '+' | '-' | ' ') {
                patch.push(line.origin());
            }
            let raw = String::from_utf8_lossy(line.content());
            for ch in raw.chars() {
                if patch.len() + ch.len_utf8() > MAX_PATCH {
                    break;
                }
                patch.push(ch);
            }
        }
        true
    })
    .map_err(|e| e.to_string())?;
    if patch.len() == MAX_PATCH {
        patch.push_str("\n... patch preview limited");
    }
    Ok(patch)
}

/// Preview a commit's first-parent patch (merge commits show first-parent).
pub fn preview_commit(workspace: &Path, sha: &str) -> Result<String, String> {
    if sha.len() != 40 || !sha.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("Invalid full commit ID".into());
    }
    let repo = repo_in(workspace)?;
    let oid = Oid::from_str(sha).map_err(|e| e.to_string())?;
    let commit = repo.find_commit(oid).map_err(|e| e.to_string())?;
    let current = commit.tree().map_err(|e| e.to_string())?;
    let parent = if commit.parent_count() > 0 {
        Some(
            commit
                .parent(0)
                .map_err(|e| e.to_string())?
                .tree()
                .map_err(|e| e.to_string())?,
        )
    } else {
        None
    };
    let mut opts = git2::DiffOptions::new();
    opts.context_lines(3);
    let diff = repo
        .diff_tree_to_tree(parent.as_ref(), Some(&current), Some(&mut opts))
        .map_err(|e| e.to_string())?;
    let patch = bounded_patch(&diff)?;
    Ok(format!(
        "Commit {sha}\n{}\nAuthor: {}\nParents: {}\n\n{}",
        commit.summary().ok().flatten().unwrap_or("(no subject)"),
        commit.author().name().unwrap_or("Unknown"),
        commit.parent_count(),
        if patch.is_empty() {
            "(no first-parent text changes)"
        } else {
            &patch
        }
    ))
}

/// Compare the current local branch with another local branch. No files,
/// refs, Git index or worktree state are changed by this operation.
pub fn compare_local_branch(workspace: &Path, branch: &str) -> Result<String, String> {
    if branch.is_empty() || branch.len() > 255 || branch.contains(['\n', '\r', '\0']) {
        return Err("Enter a valid local branch to compare".into());
    }
    let repo = repo_in(workspace)?;
    let current = repo
        .head()
        .map_err(|e| e.to_string())?
        .peel_to_commit()
        .map_err(|e| e.to_string())?;
    let current_name = repo
        .head()
        .ok()
        .and_then(|h| h.shorthand().ok().map(str::to_owned))
        .unwrap_or_else(|| "HEAD".into());
    let other = repo
        .find_branch(branch, BranchType::Local)
        .map_err(|e| e.to_string())?
        .get()
        .peel_to_commit()
        .map_err(|e| e.to_string())?;
    let (ahead, behind) = repo
        .graph_ahead_behind(other.id(), current.id())
        .map_err(|e| e.to_string())?;
    let current_tree = current.tree().map_err(|e| e.to_string())?;
    let other_tree = other.tree().map_err(|e| e.to_string())?;
    let diff = repo
        .diff_tree_to_tree(Some(&current_tree), Some(&other_tree), None)
        .map_err(|e| e.to_string())?;
    let patch = bounded_patch(&diff)?;
    Ok(format!(
        "Compare {branch} vs {current_name}\n{branch}: {ahead} ahead / {behind} behind\n\n{}",
        if patch.is_empty() {
            "(trees are identical)"
        } else {
            &patch
        }
    ))
}

/// Read-only Host-authorized two-ref Git range comparison. Match Classic's
/// merge-base..head semantics; never touch worktree files or the index.
pub fn compare_git_refs(
    workspace: &Path,
    base_ref: &str,
    head_ref: &str,
    scope: Option<&str>,
) -> Result<String, String> {
    fn valid_ref(name: &str) -> bool {
        !name.is_empty()
            && name.len() <= 128
            && !name.starts_with('-')
            && !name.contains("..")
            && !name.contains("@{")
            && !name.ends_with(['.', '/'])
            && name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"/._-".contains(&c))
    }
    if !valid_ref(base_ref) || !valid_ref(head_ref) {
        return Err("Invalid Git comparison ref".into());
    }
    let repo = repo_in(workspace)?;
    let base = repo
        .revparse_single(base_ref)
        .and_then(|value| value.peel_to_commit())
        .map_err(|_| format!("Git base ref unavailable: {base_ref}"))?;
    let head = repo
        .revparse_single(head_ref)
        .and_then(|value| value.peel_to_commit())
        .map_err(|_| format!("Git head ref unavailable: {head_ref}"))?;
    let ancestor = repo
        .merge_base(base.id(), head.id())
        .map_err(|_| "Refs have no common merge base".to_string())?;
    let merge_tree = repo
        .find_commit(ancestor)
        .and_then(|commit| commit.tree())
        .map_err(|e| e.to_string())?;
    let head_tree = head.tree().map_err(|e| e.to_string())?;
    let mut options = DiffOptions::new();
    options.context_lines(3);
    if let Some(scope) = scope {
        use std::path::Component;
        let relative = Path::new(scope);
        if scope.is_empty()
            || scope.len() > 1024
            || !relative
                .components()
                .all(|part| matches!(part, Component::Normal(_)))
        {
            return Err("Invalid Git comparison subdirectory".into());
        }
        let repo_root = repo.workdir().ok_or("Git worktree path unavailable")?;
        let target = dunce::canonicalize(workspace.join(relative))
            .map_err(|_| "Git comparison scope unavailable".to_string())?;
        if !target.is_dir() || !target.starts_with(repo_root) {
            return Err("Git comparison scope outside worktree".into());
        }
        let in_repo = target
            .strip_prefix(repo_root)
            .map_err(|_| "Invalid Git scope".to_string())?;
        options.pathspec(in_repo);
    }
    let diff = repo
        .diff_tree_to_tree(Some(&merge_tree), Some(&head_tree), Some(&mut options))
        .map_err(|e| e.to_string())?;
    let patch = bounded_patch(&diff)?;
    let (ahead, behind) = repo
        .graph_ahead_behind(head.id(), base.id())
        .map_err(|e| e.to_string())?;
    Ok(format!("Compare {base_ref}..{head_ref}\nBase: {}\nHead: {}\nMerge base: {ancestor}\nHead: {ahead} ahead / {behind} behind\n\n{}",
        base.id(), head.id(), if patch.is_empty() { "(no changed files in this scope)" } else { &patch }))
}
