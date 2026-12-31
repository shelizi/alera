//! Reviewed local branch operations for an independent nested repository.
//! Never forwards to workspace-root branch routes or updates registry metadata.
use super::super::mobile_workspace_git_branches as branch_rules;
use super::*;
use git2::{build::CheckoutBuilder, BranchType, ErrorCode, FileMode, StatusOptions};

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
    let statuses = repo
        .statuses(Some(&mut options))
        .map_err(git_error)?;
    if statuses
        .iter()
        .any(|entry| !alera_core::git::status_entry_is_ignored_junction(repo, &entry))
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

// Linked creation only publishes a new shared ref. HEAD and indexes stay intact.
fn linked_create_plan(
    root: &WorkspaceNestedGitRoot,
    repo: &Repository,
    payload: &Value,
) -> HostResult<Value> {
    write::linked::index_eligible(root, repo)?;
    let (branch, head) = inspection::observed_head(root, repo)?;
    if payload["action"] != "create"
        || payload["expectedBranch"] != json!(branch)
        || payload["expectedHeadOid"] != head.to_string()
    {
        return Err(unavailable());
    }
    let source = require_string_key(payload, "sourceBranch")?;
    let destination = require_string_key(payload, "newBranch")?;
    let oid = branch_rules::exact_oid(&require_string_key(payload, "sourceOid")?)?;
    let common = root.common_path();
    metadata_branch(&common, &source)?;
    metadata_branch(&common, &destination)?;
    metadata_path(&root.git_path(), "logs/HEAD")?;
    let catalog = local_branch_catalog(repo)?;
    let entries = catalog["items"].as_array().ok_or_else(unavailable)?;
    if catalog["truncated"] != false
        || !entries
            .iter()
            .any(|item| item["name"] == source && item["oid"] == oid.to_string())
    {
        return Err(unavailable());
    }
    let lower = destination.to_lowercase();
    if entries.iter().any(|item| {
        item["name"].as_str().is_none_or(|name| {
            let existing = name.to_lowercase();
            existing == lower
                || existing.starts_with(&format!("{lower}/"))
                || lower.starts_with(&format!("{existing}/"))
        })
    }) {
        return Err(HostError::state(
            "Local branch name already exists or overlaps an existing ref.",
        ));
    }
    let reference = repo
        .find_reference(&format!("refs/heads/{source}"))
        .map_err(git_error)?;
    if reference.symbolic_target().map_err(git_error)?.is_some() || reference.target() != Some(oid)
    {
        return Err(unavailable());
    }
    repo.find_commit(oid).map_err(git_error)?;
    match repo.find_reference(&format!("refs/heads/{destination}")) {
        Err(e) if e.code() == ErrorCode::NotFound => {}
        _ => return Err(unavailable()),
    }
    Ok(json!([catalog, stash::config_hash(repo)?]))
}

async fn handle_linked_create(
    owner: u64,
    store: &RuntimeStore,
    applying: bool,
    payload: &Value,
) -> HostResult<Value> {
    let mut keys = vec![
        "workspaceId",
        "gitRoot",
        "action",
        "expectedBranch",
        "expectedHeadOid",
        "sourceBranch",
        "sourceOid",
        "newBranch",
        "inspectionToken",
    ];
    if applying {
        keys.extend(["expectedToken", "confirmed"]);
    }
    if !write::keys_exact(payload, &keys)
        || payload["action"] != "create"
        || (applying && payload["confirmed"] != true)
    {
        return Err(unavailable());
    }
    let workspace = workspace_for_mobile_file_request(store, payload).await?;
    let relative = require_string_key(payload, "gitRoot")?;
    if workspace.status != WorkspaceStatus::Active
        || workspace.archived_at.is_some()
        || !portable_path(&relative)
    {
        return Err(unavailable());
    }
    let roots = known_workspace_paths(store).await?;
    let store = store.clone();
    let payload = payload.clone();
    let runtime = tokio::runtime::Handle::current();
    spawn_blocking_workspace("Reviewed linked branch creation", move || {
        let _gate = SCOPE_GATE.try_lock().map_err(|_| unavailable())?;
        let workspace_root = open_validated_mobile_workspace_root(&workspace.path, roots.clone())?;
        mobile_workspace_directory_relocate::check_registered_boundaries(
            &workspace_root,
            &roots,
            &relative,
            "",
        )?;
        let root = open_workspace_nested_git_inspection_root(&workspace_root, &relative)
            .map_err(workspace_file_error)?;
        if root.kind() == WorkspaceNestedGitKind::Independent {
            return Err(unavailable());
        }
        let observed = inspection::open(&root, &workspace_root, &roots)?;
        let inspect = inspection::token(&workspace, &root, &relative, &observed)?;
        if payload["inspectionToken"] != inspect {
            return Err(unavailable());
        }
        let plan = linked_create_plan(&root, &observed.repo, &payload)?;
        let info = observed.info.clone();
        let mut receipt = payload.clone();
        receipt
            .as_object_mut()
            .ok_or_else(unavailable)?
            .remove("expectedToken");
        receipt
            .as_object_mut()
            .ok_or_else(unavailable)?
            .remove("confirmed");
        let review = write::token(
            owner,
            &workspace,
            &root,
            &relative,
            "linkedBranchCreate",
            &json!([receipt, plan]),
        )?;
        let reopen = || -> HostResult<inspection::Inspection> {
            let current = runtime
                .block_on(store.find_workspace(&workspace.id))
                .map_err(|_| unavailable())?
                .ok_or_else(unavailable)?;
            if current.instance_id != workspace.instance_id
                || current.path != workspace.path
                || current.project_id != workspace.project_id
                || current.status != WorkspaceStatus::Active
                || current.archived_at.is_some()
            {
                return Err(unavailable());
            }
            let current_roots = runtime.block_on(known_workspace_paths(&store))?;
            if current_roots.len() != roots.len()
                || current_roots.iter().any(|p| !roots.contains(p))
            {
                return Err(unavailable());
            }
            let current_workspace =
                open_validated_mobile_workspace_root(&current.path, current_roots.clone())?;
            mobile_workspace_directory_relocate::check_registered_boundaries(
                &current_workspace,
                &current_roots,
                &relative,
                "",
            )?;
            let fresh = open_workspace_nested_git_inspection_root(&current_workspace, &relative)
                .map_err(workspace_file_error)?;
            if !root.same_identity(&fresh).map_err(workspace_file_error)? {
                return Err(unavailable());
            }
            let checked = inspection::open(&fresh, &current_workspace, &current_roots)?;
            if checked.info != info
                || inspection::token(&workspace, &root, &relative, &checked)? != inspect
            {
                return Err(unavailable());
            }
            Ok(checked)
        };
        let fresh = reopen()?;
        if linked_create_plan(&root, &fresh.repo, &payload)? != plan {
            return Err(unavailable());
        }
        if applying {
            write::check_token(&payload, &review)?;
            let source = format!(
                "refs/heads/{}",
                require_string_key(&payload, "sourceBranch")?
            );
            let destination = format!("refs/heads/{}", require_string_key(&payload, "newBranch")?);
            let oid = branch_rules::exact_oid(&require_string_key(&payload, "sourceOid")?)?;
            let mut refs = std::collections::BTreeSet::from([
                "HEAD".to_owned(),
                source.clone(),
                destination.clone(),
            ]);
            if let Some(branch) = payload["expectedBranch"].as_str() {
                refs.insert(format!("refs/heads/{branch}"));
            }
            let mut transaction = fresh.repo.transaction().map_err(git_error)?;
            for reference in refs {
                transaction.lock_ref(&reference).map_err(git_error)?;
            }
            let checked = reopen()?;
            if linked_create_plan(&root, &checked.repo, &payload)? != plan {
                return Err(unavailable());
            }
            let signature = fresh.repo.signature().map_err(|_| {
                HostError::state("Configure Git user.name and user.email before creating a branch.")
            })?;
            transaction
                .set_target(
                    &destination,
                    oid,
                    Some(&signature),
                    "branch: mobile reviewed linked branch creation",
                )
                .map_err(git_error)?;
            transaction.commit().map_err(git_error)?;
            let after = reopen()?;
            if after
                .repo
                .find_reference(&destination)
                .map_err(git_error)?
                .target()
                != Some(oid)
                || after
                    .repo
                    .find_reference(&source)
                    .map_err(git_error)?
                    .target()
                    != Some(oid)
            {
                return Err(HostError::state("Linked branch creation result unconfirmed; refresh."));
            }
        }
        receipt["reviewToken"] = json!(review);
        receipt["applied"] = json!(applying);
        receipt["resultBranch"] = payload["expectedBranch"].clone();
        receipt["resultHeadOid"] = payload["expectedHeadOid"].clone();
        Ok(receipt)
    })
    .await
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
    if payload.get("inspectionToken").is_some() {
        if payload["action"] == "checkout" {
            return write::linked::branch_checkout::handle(owner, store, applying, payload).await;
        }
        if matches!(payload["action"].as_str(), Some("rename" | "delete")) {
            return write::linked::branch_edit::handle(owner, store, applying, payload).await;
        }
        return handle_linked_create(owner, store, applying, payload).await;
    }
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
