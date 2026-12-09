//! Reviewed local branch operations for an independent nested repository.
//! Never forwards to workspace-root branch routes or updates registry metadata.
use super::super::mobile_workspace_git_branches as branch_rules;
use super::*;
use git2::{BranchType, ErrorCode, FileMode, StatusOptions, build::CheckoutBuilder};

fn unavailable() -> HostError {
    HostError::state("Nested branch state changed or is unsupported. Refresh and review again.")
}
fn git_error(_: git2::Error) -> HostError {
    unavailable()
}

pub(super) fn branch_name(name: &str) -> HostResult<()> {
    branch_rules::valid_name(name)?;
    if !portable_path(name)
        || name.split('/').any(|part| {
            let stem = part.split('.').next().unwrap_or("").to_ascii_uppercase();
            part.ends_with('.')
                || part.ends_with(' ')
                || matches!(
                    stem.as_str(),
                    "CON"
                        | "PRN"
                        | "AUX"
                        | "NUL"
                        | "COM1"
                        | "COM2"
                        | "COM3"
                        | "COM4"
                        | "COM5"
                        | "COM6"
                        | "COM7"
                        | "COM8"
                        | "COM9"
                        | "LPT1"
                        | "LPT2"
                        | "LPT3"
                        | "LPT4"
                        | "LPT5"
                        | "LPT6"
                        | "LPT7"
                        | "LPT8"
                        | "LPT9"
                )
        })
    {
        return Err(HostError::format("Invalid nested local branch name."));
    }
    Ok(())
}

// Never write through a redirected loose ref or reflog path. Missing
// components are allowed for a packed ref or the new destination.
pub(super) fn metadata_path(git: &Path, relative: &str) -> HostResult<()> {
    let mut path = git.to_owned();
    for part in relative.split('/') {
        path.push(part);
        match std::fs::symlink_metadata(&path) {
            Ok(meta) => {
                if meta.file_type().is_symlink()
                    || dunce::canonicalize(&path).ok().as_ref() != Some(&path)
                {
                    return Err(unavailable());
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => break,
            Err(_) => return Err(unavailable()),
        }
    }
    Ok(())
}

pub(super) fn metadata_branch(git: &Path, name: &str) -> HostResult<()> {
    branch_name(name)?;
    metadata_path(git, &format!("refs/heads/{name}"))?;
    metadata_path(git, &format!("logs/refs/heads/{name}"))
}

pub(super) fn independent(root: &WorkspaceNestedGitRoot, repo: &Repository) -> HostResult<()> {
    let git = root.canonical_path().join(".git");
    if repo
        .workdir()
        .and_then(|path| dunce::canonicalize(path).ok())
        .as_deref()
        != Some(root.canonical_path())
        || dunce::canonicalize(repo.commondir()).ok().as_ref() != Some(&git)
        || !repo.worktrees().map_err(git_error)?.is_empty()
    {
        return Err(HostError::state(
            "Nested branch management requires a standalone repository without linked worktrees.",
        ));
    }
    metadata_path(&git, "logs/HEAD")?;
    Ok(())
}

pub(super) fn clean_checkout(repo: &Repository) -> HostResult<()> {
    let mut index = repo.index().map_err(git_error)?;
    index.read(true).map_err(git_error)?;
    // Hidden worktree modifications cannot be proven clean.
    if index.has_conflicts()
        || index.iter().any(|entry| {
            !matches!(entry.mode, 0o100644 | 0o100755)
                || (entry.flags & 0xb000) != 0
                || (entry.flags_extended & 0x6000) != 0
        })
    {
        return Err(HostError::state(
            "Special or conflicted index entries require desktop checkout.",
        ));
    }
    let mut options = StatusOptions::new();
    options
        .include_untracked(true)
        .recurse_untracked_dirs(true)
        .include_ignored(false);
    if !repo
        .statuses(Some(&mut options))
        .map_err(git_error)?
        .is_empty()
    {
        return Err(HostError::state(
            "Commit or remove pending changes before switching nested branches.",
        ));
    }
    Ok(())
}

pub(super) fn checkout_preflight(
    root: &WorkspaceNestedGitRoot,
    repo: &Repository,
    target: &git2::Commit<'_>,
    check_boundary: &impl Fn(&str) -> HostResult<()>,
) -> HostResult<()> {
    clean_checkout(repo)?;
    let old = repo
        .head()
        .and_then(|h| h.peel_to_tree())
        .map_err(git_error)?;
    let new = target.tree().map_err(git_error)?;
    let diff = repo
        .diff_tree_to_tree(Some(&old), Some(&new), None)
        .map_err(git_error)?;
    if diff.deltas().len() > 4096 {
        return Err(HostError::state(
            "Review large nested checkouts on desktop.",
        ));
    }
    for delta in diff.deltas() {
        for file in [delta.old_file(), delta.new_file()] {
            if !matches!(
                file.mode(),
                FileMode::Unreadable | FileMode::Blob | FileMode::BlobExecutable
            ) {
                return Err(HostError::state(
                    "Symlink, submodule or special checkout paths require desktop review.",
                ));
            }
            let path = file
                .path()
                .and_then(Path::to_str)
                .ok_or_else(unavailable)?
                .replace('\\', "/");
            if !portable_path(&path) {
                return Err(unavailable());
            }
            check_boundary(&path)?;
            root.validate_regular_path(&path)
                .map_err(workspace_file_error)?;
        }
    }
    let mut check = CheckoutBuilder::new();
    // libgit2 can write its index in the cleanup path even for DRY_RUN.
    // Reviews must be read-only and also work under an existing index lock.
    check
        .safe()
        .dry_run()
        .overwrite_ignored(false)
        .update_index(false);
    repo.checkout_tree(target.as_object(), Some(&mut check))
        .map_err(git_error)
}

#[derive(Debug, PartialEq, Eq)]
struct Plan {
    action: String,
    head: String,
    head_oid: Oid,
    source: String,
    source_oid: Oid,
    destination: Option<String>,
}

impl Plan {
    fn json(&self) -> Value {
        json!({
            "action":self.action, "expectedBranch":self.head,
            "expectedHeadOid":self.head_oid.to_string(),
            "sourceBranch":self.source, "sourceOid":self.source_oid.to_string(),
            "newBranch":self.destination
        })
    }
    fn expected_head(&self) -> (&str, Oid) {
        if self.action == "checkout" {
            (&self.source, self.source_oid)
        } else {
            (&self.head, self.head_oid)
        }
    }
}

fn prepare(
    root: &WorkspaceNestedGitRoot,
    repo: &Repository,
    payload: &Value,
    check_boundary: &impl Fn(&str) -> HostResult<()>,
) -> HostResult<Plan> {
    independent(root, repo)?;
    let action = require_string_key(payload, "action")?;
    if !matches!(action.as_str(), "create" | "checkout" | "rename" | "delete") {
        return Err(HostError::format("Unknown nested branch action."));
    }
    let (head, head_raw) = write::head_identity(repo)?;
    let head_oid = branch_rules::exact_oid(&head_raw)?;
    if payload["expectedBranch"].as_str() != Some(head.as_str())
        || branch_rules::exact_oid(&require_string_key(payload, "expectedHeadOid")?)? != head_oid
    {
        return Err(unavailable());
    }
    let source = require_string_key(payload, "sourceBranch")?;
    let source_oid = branch_rules::exact_oid(&require_string_key(payload, "sourceOid")?)?;
    let git = root.canonical_path().join(".git");
    metadata_branch(&git, &head)?;
    metadata_branch(&git, &source)?;
    let branch = repo
        .find_branch(&source, BranchType::Local)
        .map_err(git_error)?;
    if branch.get().target() != Some(source_oid) {
        return Err(unavailable());
    }
    let commit = repo.find_commit(source_oid).map_err(git_error)?;
    let destination = if matches!(action.as_str(), "create" | "rename") {
        let name = require_string_key(payload, "newBranch")?;
        metadata_branch(&git, &name)?;
        match repo.find_branch(&name, BranchType::Local) {
            Err(error) if error.code() == ErrorCode::NotFound => {}
            _ => {
                return Err(HostError::state(
                    "Local branch already exists or cannot be verified.",
                ));
            }
        }
        Some(name)
    } else {
        if !payload["newBranch"].is_null() {
            return Err(HostError::format("Unexpected new branch name."));
        }
        None
    };
    if matches!(action.as_str(), "rename" | "delete")
        && (source == head || matches!(source.as_str(), "main" | "master"))
    {
        return Err(HostError::state(
            "Current and protected branches cannot be renamed or deleted.",
        ));
    }
    if action == "delete"
        && source_oid != head_oid
        && !repo
            .graph_descendant_of(head_oid, source_oid)
            .map_err(git_error)?
    {
        return Err(HostError::state(
            "Branch is not fully merged into the current HEAD.",
        ));
    }
    if action == "checkout" {
        if source == head {
            return Err(HostError::state("Branch is already checked out."));
        }
        checkout_preflight(root, repo, &commit, check_boundary)?;
    }
    Ok(Plan {
        action,
        head,
        head_oid,
        source,
        source_oid,
        destination,
    })
}

fn apply(repo: &Repository, plan: &Plan) -> HostResult<()> {
    let mut branch = repo
        .find_branch(&plan.source, BranchType::Local)
        .map_err(git_error)?;
    if branch.get().target() != Some(plan.source_oid)
        || write::head_identity(repo)? != (plan.head.clone(), plan.head_oid.to_string())
    {
        return Err(unavailable());
    }
    match plan.action.as_str() {
        "create" => {
            let commit = repo.find_commit(plan.source_oid).map_err(git_error)?;
            repo.branch(
                plan.destination.as_deref().ok_or_else(unavailable)?,
                &commit,
                false,
            )
            .map_err(git_error)?;
        }
        "rename" => {
            branch
                .rename(plan.destination.as_deref().ok_or_else(unavailable)?, false)
                .map_err(git_error)?;
        }
        "delete" => {
            if plan.source_oid != plan.head_oid
                && !repo
                    .graph_descendant_of(plan.head_oid, plan.source_oid)
                    .map_err(git_error)?
            {
                return Err(unavailable());
            }
            branch.delete().map_err(git_error)?;
        }
        "checkout" => {
            clean_checkout(repo)?;
            let commit = repo.find_commit(plan.source_oid).map_err(git_error)?;
            let mut options = CheckoutBuilder::new();
            options.safe().overwrite_ignored(false);
            // Keep old HEAD as the baseline until the safe checkout succeeds.
            repo.checkout_tree(commit.as_object(), Some(&mut options))
                .map_err(git_error)?;
            if repo
                .find_branch(&plan.source, BranchType::Local)
                .map_err(git_error)?
                .get()
                .target()
                != Some(plan.source_oid)
            {
                return Err(unavailable());
            }
            repo.set_head(&format!("refs/heads/{}", plan.source))
                .map_err(git_error)?;
        }
        _ => return Err(unavailable()),
    }
    Ok(())
}

fn verify_applied(repo: &Repository, plan: &Plan) -> HostResult<()> {
    let (branch, oid) = plan.expected_head();
    if write::head_identity(repo)? != (branch.to_owned(), oid.to_string()) {
        return Err(unavailable());
    }
    if let Some(dest) = plan.destination.as_deref() {
        if repo
            .find_branch(dest, BranchType::Local)
            .map_err(git_error)?
            .get()
            .target()
            != Some(plan.source_oid)
        {
            return Err(unavailable());
        }
    }
    match plan.action.as_str() {
        "rename" | "delete" => match repo.find_branch(&plan.source, BranchType::Local) {
            Err(e) if e.code() == ErrorCode::NotFound => {}
            _ => return Err(unavailable()),
        },
        _ => {
            if repo
                .find_branch(&plan.source, BranchType::Local)
                .map_err(git_error)?
                .get()
                .target()
                != Some(plan.source_oid)
            {
                return Err(unavailable());
            }
        }
    }
    if plan.action == "checkout" {
        clean_checkout(repo)?;
    }
    Ok(())
}

pub(in super::super) async fn handle(
    owner: u64,
    store: &RuntimeStore,
    operation: MobileWorkspaceFileOperation,
    payload: &Value,
) -> HostResult<Value> {
    use MobileWorkspaceFileOperation::*;
    let applying = match operation {
        WorkspaceGitScopeBranchApply => true,
        WorkspaceGitScopeBranchReview => false,
        _ => return Err(HostError::format("Unknown nested branch operation.")),
    };
    let mut keys = vec![
        "workspaceId",
        "gitRoot",
        "action",
        "expectedBranch",
        "expectedHeadOid",
        "sourceBranch",
        "sourceOid",
        "newBranch",
    ];
    if applying {
        keys.extend(["expectedToken", "confirmed"]);
    }
    if !write::keys_exact(payload, &keys) || (applying && payload["confirmed"] != true) {
        return Err(HostError::format(
            "Review and confirm the exact nested branch operation.",
        ));
    }
    let workspace = workspace_for_mobile_file_request(store, payload).await?;
    if workspace.status != WorkspaceStatus::Active || workspace.archived_at.is_some() {
        return Err(unavailable());
    }
    let relative = require_string_key(payload, "gitRoot")?;
    if !portable_path(&relative) {
        return Err(HostError::format("Invalid nested Git root."));
    }
    let roots = known_workspace_paths(store).await?;
    let payload = payload.clone();
    spawn_blocking_workspace("Reviewed nested branch operation", move || {
        let _guard = SCOPE_GATE.try_lock().map_err(|_| unavailable())?;
        let workspace_root = open_validated_mobile_workspace_root(&workspace.path, roots.clone())?;
        mobile_workspace_directory_relocate::check_registered_boundaries(
            &workspace_root,
            &roots,
            &relative,
            "",
        )?;
        let root = open_workspace_nested_git_root(&workspace_root, &relative)
            .map_err(workspace_file_error)?;
        let repo = verify_repository(&root)?;
        let boundary = |path: &str| {
            mobile_workspace_directory_relocate::check_registered_boundaries(
                &workspace_root,
                &roots,
                &format!("{relative}/{path}"),
                "",
            )
        };
        let plan = prepare(&root, &repo, &payload, &boundary)?;
        let mut result = plan.json();
        let expected = write::token(owner, &workspace, &root, &relative, "branch", &result)?;
        let fresh = write::ensure_same_root(&workspace_root, &root, &relative)?;
        if prepare(&root, &fresh, &payload, &boundary)? != plan {
            return Err(unavailable());
        }
        if applying {
            write::check_token(&payload, &expected)?;
            apply(&fresh, &plan)?;
            let observed = write::ensure_same_root(&workspace_root, &root, &relative)?;
            independent(&root, &observed)?;
            verify_applied(&observed, &plan)?;
        }
        let (result_branch, result_oid) = if applying {
            plan.expected_head()
        } else {
            (&plan.head[..], plan.head_oid)
        };
        result["workspaceId"] = json!(workspace.id);
        result["gitRoot"] = json!(relative);
        result["reviewToken"] = json!(expected);
        result["applied"] = json!(applying);
        result["resultBranch"] = json!(result_branch);
        result["resultHeadOid"] = json!(result_oid.to_string());
        Ok(result)
    })
    .await
}
