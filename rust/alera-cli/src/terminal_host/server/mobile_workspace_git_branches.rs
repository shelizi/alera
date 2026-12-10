use super::{
    known_mobile_git_read_roots, known_workspace_paths, open_mobile_git_read_root,
    open_mobile_git_repository, open_validated_mobile_workspace_root,
    require_string_key, spawn_blocking_workspace, workspace_for_mobile_file_request,
    workspace_for_mobile_git_read, HostError,
    HostResult, MobileWorkspaceFileOperation,
};
use alera_core::runtime::{RuntimeStore, Workspace, WorkspaceStatus};
use git2::{Branch, BranchType, ErrorCode, Oid, Repository, RepositoryState};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use super::mobile_workspace_git_ref_scan::CommitPeels;

#[cfg(test)]
#[path = "mobile_workspace_git_branch_registry_tests.rs"]
mod registry_tests;

const CAP: usize = 512;

fn git_error(_: git2::Error) -> HostError {
    HostError::state("Git branch operation failed; refresh the local branch list")
}

pub(super) fn valid_name(name: &str) -> HostResult<()> {
    if name.is_empty()
        || name.len() > 240
        || name.trim() != name
        || name.starts_with('-')
        || name.starts_with("refs/")
        || name == "HEAD"
        || name.chars().any(char::is_control)
        || !Branch::name_is_valid(name).map_err(git_error)?
    {
        return Err(HostError::format("Invalid local branch name"));
    }
    Ok(())
}

pub(super) fn exact_oid(raw: &str) -> HostResult<Oid> {
    if raw.len() != 40 || !raw.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err(HostError::format("Expected full Git commit OID"));
    }
    Oid::from_str(raw).map_err(git_error)
}

pub(super) fn current_head(repo: &Repository) -> HostResult<(String, Oid)> {
    let head = repo.head().map_err(git_error)?;
    let name = head
        .name()
        .map_err(git_error)?
        .strip_prefix("refs/heads/")
        .ok_or_else(|| HostError::state("Select a workspace with an attached branch"))?
        .to_owned();
    let oid = head.peel_to_commit().map_err(git_error)?.id();
    Ok((name, oid))
}

pub(super) fn checked_out_branches(repo: &Repository) -> HostResult<HashSet<String>> {
    fn record_head(repo: &Repository, names: &mut HashSet<String>) -> HostResult<()> {
        let head = repo.find_reference("HEAD").map_err(git_error)?;
        if let Some(target) = head.symbolic_target().map_err(git_error)? {
            let name = target
                .strip_prefix("refs/heads/")
                .ok_or_else(|| HostError::state("Worktree HEAD is not a local branch"))?;
            names.insert(name.to_owned());
        } else if repo.state() != RepositoryState::Clean {
            // A detached rebase can still own its original local branch.
            return Err(HostError::state(
                "Finish the Git operation in the linked worktree",
            ));
        }
        Ok(())
    }
    let mut names = HashSet::new();
    record_head(repo, &mut names)?;
    if repo.is_worktree() {
        let main = Repository::open(repo.commondir()).map_err(git_error)?;
        record_head(&main, &mut names)?;
    }
    let worktrees = repo.worktrees().map_err(git_error)?;
    for entry in worktrees.iter() {
        let name = entry
            .map_err(git_error)?
            .ok_or_else(|| HostError::state("Cannot identify linked worktree"))?;
        let worktree = repo.find_worktree(name).map_err(git_error)?;
        let linked = Repository::open_from_worktree(&worktree).map_err(git_error)?;
        record_head(&linked, &mut names)?;
    }
    Ok(names)
}

fn protected(name: &str, registered: &HashSet<String>, checked_out: &HashSet<String>) -> bool {
    registered.contains(name) || checked_out.contains(name) || matches!(name, "main" | "master")
}

// Reuse ancestry by exact commit OID within one authoritative catalog read.
// A shared walk can resolve many distinct tips in ordinary repositories.
// Never persist the answers across reads: shallow boundaries, grafts, replace
// refs and external ref/object changes must not inherit old merge facts.
const SHARED_WALK_THRESHOLD: usize = 8;
const SHARED_WALK_BUDGET: usize = 2048;

fn merged_tips(
    repo: &Repository,
    head: Oid,
    tips: &HashSet<Oid>,
    walk_budget: usize,
    mut descendant: impl FnMut(Oid) -> HostResult<bool>,
) -> HostResult<HashMap<Oid, bool>> {
    let mut merged = HashMap::with_capacity(tips.len());
    if tips.contains(&head) {
        merged.insert(head, true);
    }
    if tips.len() >= SHARED_WALK_THRESHOLD
        && super::mobile_workspace_git_history_cache::eligible(repo)
    {
        // A bounded optional walk. An incomplete walk proves only visited
        // positives; absent tips require the original graph query unless
        // the walk exhausted normally. Any walk error discards its results.
        let walked = (|| -> Result<(HashSet<Oid>, bool), git2::Error> {
            let mut walk = repo.revwalk()?;
            walk.push(head)?;
            let mut found = HashSet::new();
            for _ in 0..walk_budget {
                match walk.next() {
                    Some(Ok(oid)) => {
                        if tips.contains(&oid) {
                            found.insert(oid);
                        }
                        if found.len() == tips.len() {
                            return Ok((found, false));
                        }
                    }
                    Some(Err(error)) => return Err(error),
                    None => return Ok((found, true)),
                }
            }
            Ok((found, false))
        })();
        if let Ok((found, complete)) = walked {
            for &oid in tips {
                if found.contains(&oid) {
                    merged.insert(oid, true);
                } else if complete {
                    merged.insert(oid, false);
                }
            }
        }
    }
    for &oid in tips {
        if let std::collections::hash_map::Entry::Vacant(entry) = merged.entry(oid) {
            entry.insert(descendant(oid)?);
        }
    }
    Ok(merged)
}

fn catalog(repo: &Repository, registered: &HashSet<String>) -> HostResult<Value> {
    let (head_name, head_oid) = current_head(repo)?;
    let checked_out = checked_out_branches(repo)?;
    let mut tips = HashSet::new();
    let mut peels = CommitPeels::default();
    let mut items = Vec::new();
    let mut truncated = false;
    for item in repo.branches(Some(BranchType::Local)).map_err(git_error)? {
        let (branch, _) = item.map_err(git_error)?;
        if items.len() == CAP {
            truncated = true;
            break;
        }
        let name = branch
            .name()
            .map_err(git_error)?
            .ok_or_else(|| HostError::state("Branch name is not valid UTF-8"))?
            .to_owned();
        let oid = peels.peel(branch.get()).map_err(git_error)?;
        let blocked = protected(&name, registered, &checked_out);
        tips.insert(oid);
        let upstream = branch
            .upstream()
            .ok()
            .and_then(|upstream| upstream.name().ok().flatten().map(str::to_owned));
        items.push((oid,
            json!({"name": name, "oid": oid.to_string(), "protected": blocked, "upstream": upstream}),
        ));
    }
    let mut remote_items = Vec::new();
    let mut remote_truncated = false;
    for item in repo.branches(Some(BranchType::Remote)).map_err(git_error)? {
        let (branch, _) = item.map_err(git_error)?;
        // The symbolic remote HEAD is not a selectable tracking branch.
        if branch.get().symbolic_target().map_err(git_error)?.is_some() {
            continue;
        }
        let name = branch
            .name()
            .map_err(git_error)?
            .ok_or_else(|| HostError::state("Remote branch name is not valid UTF-8"))?;
        if !name.contains('/') || valid_name(name).is_err() {
            continue;
        }
        if remote_items.len() == CAP {
            remote_truncated = true;
            break;
        }
        let oid = peels.peel(branch.get()).map_err(git_error)?;
        tips.insert(oid);
        remote_items.push((
            oid,
            json!({
                "name": name, "oid": oid.to_string(), "remote": true,
                "protected": true
            }),
        ));
    }
    let merged = merged_tips(repo, head_oid, &tips, SHARED_WALK_BUDGET, |oid| {
        repo.graph_descendant_of(head_oid, oid).map_err(git_error)
    })?;
    let finish_rows = |rows: Vec<(Oid, Value)>| {
        let mut rows = rows
            .into_iter()
            .map(|(oid, mut row)| {
                row["merged"] = json!(merged[&oid]);
                row
            })
            .collect::<Vec<_>>();
        rows.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
        rows
    };
    let items = finish_rows(items);
    let remote_items = finish_rows(remote_items);
    Ok(json!({
        "branch": head_name,
        "headOid": head_oid.to_string(),
        "operationInProgress": repo.state() != RepositoryState::Clean,
        "items": items,
        "truncated": truncated,
        "remoteItems": remote_items,
        "remoteTruncated": remote_truncated
    }))
}

fn mutate(repo: &Repository, registered: &HashSet<String>, payload: &Value) -> HostResult<Value> {
    if payload.get("confirmed") != Some(&Value::Bool(true)) {
        return Err(HostError::format("Review and confirm the branch operation"));
    }
    let action = require_string_key(payload, "action")?;
    if !matches!(action.as_str(), "create" | "rename" | "delete" | "track") {
        return Err(HostError::format("Unknown branch action"));
    }
    let tracking = action == "track";
    let name = require_string_key(payload, "sourceBranch")?;
    valid_name(&name)?;
    let expected_source = exact_oid(&require_string_key(payload, "sourceOid")?)?;
    let expected_head = exact_oid(&require_string_key(payload, "expectedHeadOid")?)?;
    let expected_branch = require_string_key(payload, "expectedBranch")?;
    let (head, head_oid) = current_head(repo)?;
    if head != expected_branch
        || head_oid != expected_head
        || repo.state() != RepositoryState::Clean
    {
        return Err(HostError::state(
            "Workspace HEAD or Git operation changed; refresh first",
        ));
    }
    let state = catalog(repo, registered)?;
    if state["truncated"] != false || (tracking && state["remoteTruncated"] != false) {
        return Err(HostError::state("Branch catalog is incomplete"));
    }
    if tracking
        && !state["remoteItems"].as_array().is_some_and(|items| {
            items
                .iter()
                .any(|item| item["name"] == name && item["oid"] == expected_source.to_string())
        })
    {
        return Err(HostError::state("Remote branch changed; refresh first"));
    }
    let mut source = repo
        .find_branch(
            &name,
            if tracking {
                BranchType::Remote
            } else {
                BranchType::Local
            },
        )
        .map_err(git_error)?;
    let commit = source.get().peel_to_commit().map_err(git_error)?;
    if commit.id() != expected_source {
        return Err(HostError::state("Selected branch moved; review it again"));
    }
    if (action == "create" || tracking)
        && state["items"]
            .as_array()
            .is_some_and(|items| items.len() >= CAP)
    {
        return Err(HostError::state("Branch catalog limit reached"));
    }
    if action != "create" && !tracking && protected(&name, registered, &checked_out_branches(repo)?)
    {
        return Err(HostError::state(
            "Current, registered, checked-out or protected branch cannot be changed",
        ));
    }
    let destination = if action == "create" || action == "rename" || tracking {
        let new_name = require_string_key(payload, "newBranch")?;
        valid_name(&new_name)?;
        if registered.contains(&new_name) || checked_out_branches(repo)?.contains(&new_name) {
            return Err(HostError::state("Branch name is reserved by a workspace"));
        }
        match repo.find_branch(&new_name, BranchType::Local) {
            Err(error) if error.code() == ErrorCode::NotFound => {}
            Ok(_) => return Err(HostError::state("Local branch already exists")),
            Err(error) => return Err(git_error(error)),
        }
        Some(new_name)
    } else {
        None
    };
    match action.as_str() {
        "create" => {
            repo.branch(destination.as_deref().unwrap(), &commit, false)
                .map_err(git_error)?;
        }
        "track" => {
            if source.get().symbolic_target().map_err(git_error)?.is_some() {
                return Err(HostError::state("Remote HEAD cannot be tracked"));
            }
            let mut created = repo
                .branch(destination.as_deref().unwrap(), &commit, false)
                .map_err(git_error)?;
            if created.set_upstream(Some(&name)).is_err() {
                if created.get().target() == Some(expected_source)
                    && !checked_out_branches(repo)?.contains(destination.as_deref().unwrap())
                {
                    let _ = created.delete();
                }
                return Err(HostError::state(
                    "Tracking setup not confirmed; refresh branches",
                ));
            }
        }
        "rename" => {
            // Preserve Git's upstream configuration and reflog via native
            // branch rename. The mobile write gate serializes mobile writes.
            // Desktop/external Git can still race a checked observation.
            source
                .rename(destination.as_deref().unwrap(), false)
                .map_err(git_error)?;
        }
        "delete" => {
            if expected_source != head_oid
                && !repo
                    .graph_descendant_of(head_oid, expected_source)
                    .map_err(git_error)?
            {
                return Err(HostError::state(
                    "Branch is not fully merged into the reviewed HEAD",
                ));
            }
            // libgit2's delete itself does not check ancestry: the guard above
            // is mandatory. Never accept force or arbitrary revision syntax.
            source.delete().map_err(git_error)?;
        }
        _ => return Err(HostError::format("Unknown branch action")),
    }
    let mut state = catalog(repo, registered)?;
    if state["branch"] != head || state["headOid"] != head_oid.to_string() {
        return Err(HostError::state(
            "HEAD changed; branch operation not confirmed",
        ));
    }
    let matches = |candidate: &str| {
        state["items"].as_array().is_some_and(|items| {
            items
                .iter()
                .any(|item| item["name"] == candidate && item["oid"] == expected_source.to_string())
        })
    };
    let source_present = state["items"]
        .as_array()
        .is_some_and(|items| items.iter().any(|item| item["name"] == name));
    let tracked = tracking
        && state["remoteTruncated"] == false
        && state["remoteItems"].as_array().is_some_and(|items| {
            items
                .iter()
                .any(|item| item["name"] == name && item["oid"] == expected_source.to_string())
        })
        && state["items"].as_array().is_some_and(|items| {
            items.iter().any(|item| {
                item["name"].as_str() == destination.as_deref()
                    && item["upstream"] == name
                    && item["oid"] == expected_source.to_string()
            })
        });
    if state["truncated"] != false
        || (action == "create" && !matches(&name))
        || (action != "create" && !tracking && source_present)
        || (tracking && !tracked)
        || destination.as_deref().is_some_and(|dest| !matches(dest))
    {
        return Err(HostError::state(
            "Branch change not confirmed; refresh the catalog",
        ));
    }
    state["action"] = json!(action);
    state["sourceBranch"] = json!(name);
    state["sourceOid"] = json!(expected_source.to_string());
    state["newBranch"] = json!(destination);
    Ok(state)
}

// Catalog associations are hints from the active project registry. The open
// request independently proves the branch, destination and common Git dir.
fn append_workspace_targets<'a>(
    result: &mut Value,
    workspaces: impl Iterator<Item = (&'a str, &'a str, &'a str)>,
) {
    // Build the registry join once. Duplicate active registrations stay
    // ambiguous rather than choosing whichever workspace appeared first.
    let mut by_branch = HashMap::<&str, Option<(&str, &str)>>::new();
    for (branch, id, name) in workspaces {
        by_branch.entry(branch).and_modify(|item| *item = None).or_insert(Some((id, name)));
    }
    if let Some(rows) = result["items"].as_array_mut() {
        for row in rows {
            let Some(name) = row["name"].as_str() else {
                continue;
            };
            if let Some(Some((id, name))) = by_branch.get(name) {
                row["workspaceId"] = json!(id);
                row["workspaceName"] = json!(name);
            }
        }
    }
}

pub(super) fn verify_destination(
    source: &Repository,
    destination: &Repository,
    branch: &str,
    oid: Oid,
) -> HostResult<()> {
    let a = dunce::canonicalize(source.commondir())
        .map_err(|_| HostError::state("Source Git directory unavailable"))?;
    let b = dunce::canonicalize(destination.commondir())
        .map_err(|_| HostError::state("Destination Git directory unavailable"))?;
    let (name, head) = current_head(destination)?;
    let selected = source
        .find_branch(branch, BranchType::Local)
        .map_err(git_error)?
        .get()
        .peel_to_commit()
        .map_err(git_error)?
        .id();
    if a != b || selected != oid || name != branch || head != oid {
        return Err(HostError::state(
            "Destination worktree changed; refresh the branch list",
        ));
    }
    Ok(())
}

async fn read_catalog(store: &RuntimeStore, payload: &Value) -> HostResult<Value> {
    let workspace = workspace_for_mobile_git_read(store, payload).await?;
    if workspace.status != WorkspaceStatus::Active || workspace.archived {
        return Err(HostError::state("Select an active workspace"));
    }
    let workspaces = store.list_git_read_workspaces(&workspace.project_id)
        .await.map_err(|_| HostError::state("Workspace registry unavailable"))?;
    let registered = workspaces.iter()
        .flat_map(|item| [item.branch.clone(), item.source_branch.clone()])
        .flatten().collect::<HashSet<_>>();
    let roots = known_mobile_git_read_roots(store, &workspace.path).await?;
    // Preserve the second observation of the selected identity; catalog
    // association hints never authorize a subsequent write or open.
    let current = store.find_git_read_workspace(&workspace.id)
        .await.map_err(|_| HostError::state("Workspace registry unavailable"))?
        .ok_or_else(|| HostError::state("Workspace removed"))?;
    if current.path != workspace.path
        || current.project_id != workspace.project_id
        || current.instance_id != workspace.instance_id
        || current.branch != workspace.branch
        || current.archived
        || current.status != WorkspaceStatus::Active
    {
        return Err(HostError::state("Workspace changed; refresh first"));
    }
    let payload = payload.clone();
    spawn_blocking_workspace("Local branch catalog", move || {
        let root = open_mobile_git_read_root(&workspace.path, roots)?;
        let repo = open_mobile_git_repository(root.canonical_path())?;
        let (head, _) = current_head(&repo)?;
        if workspace.branch.as_deref() != Some(head.as_str()) {
            return Err(HostError::state("Registered branch differs from Git HEAD; refresh workspace"));
        }
        let mut result = catalog(&repo, &registered)?;
        result["workspaceId"] = json!(workspace.id);
        result["projectId"] = json!(workspace.project_id);
        result["instanceId"] = json!(workspace.instance_id);
        result["remoteActions"] = json!(true);
        append_workspace_targets(&mut result, workspaces.iter()
            .filter(|item| item.status == WorkspaceStatus::Active && !item.archived)
            .filter_map(|item| Some((item.branch.as_deref()?, item.id.as_str(), item.name.as_str()))));
        let scope = json!(["branches",workspace.id,workspace.project_id,workspace.instance_id,root.canonical_path()]).to_string();
        Ok(super::mobile_workspace_git_list_delta::response(scope, &payload, result, "name"))
    }).await
}

pub(super) async fn handle(
    store: &RuntimeStore,
    operation: MobileWorkspaceFileOperation,
    payload: &Value,
) -> HostResult<Value> {
    if operation == MobileWorkspaceFileOperation::WorkspaceGitBranchList {
        return read_catalog(store, payload).await;
    }
    let workspace = workspace_for_mobile_file_request(store, payload).await?;
    if workspace.status != WorkspaceStatus::Active || workspace.archived_at.is_some() {
        return Err(HostError::state("Select an active workspace"));
    }
    let write = operation == MobileWorkspaceFileOperation::WorkspaceGitBranchMutate;
    let open = operation == MobileWorkspaceFileOperation::WorkspaceGitBranchWorkspace;
    if (write || open)
        && (payload.get("expectedProjectId").and_then(Value::as_str)
            != Some(workspace.project_id.as_str())
            || payload.get("expectedInstanceId").and_then(Value::as_str)
                != Some(workspace.instance_id.as_str()))
    {
        return Err(HostError::state("Workspace identity changed"));
    }
    let workspaces = store
        .list_workspaces(&workspace.project_id)
        .await
        .map_err(|_| HostError::state("Workspace registry unavailable"))?;
    let registered = workspaces
        .iter()
        .flat_map(|item| [item.branch.clone(), item.source_branch.clone()])
        .flatten()
        .collect::<HashSet<_>>();
    let roots = known_workspace_paths(store).await?;
    let current = store
        .find_workspace(&workspace.id)
        .await
        .map_err(|_| HostError::state("Workspace registry unavailable"))?
        .ok_or_else(|| HostError::state("Workspace removed"))?;
    if current.path != workspace.path
        || current.project_id != workspace.project_id
        || current.instance_id != workspace.instance_id
        || current.branch != workspace.branch
        || current.archived_at.is_some()
        || current.status != WorkspaceStatus::Active
    {
        return Err(HostError::state("Workspace changed; refresh first"));
    }
    let destination = if open {
        let id = require_string_key(payload, "destinationWorkspaceId")?;
        let name = require_string_key(payload, "sourceBranch")?;
        valid_name(&name)?;
        let mut candidates = workspaces.iter().filter(|item| {
            item.status == WorkspaceStatus::Active
                && item.archived_at.is_none()
                && item.branch.as_deref() == Some(name.as_str())
        });
        let dest = candidates
            .next()
            .filter(|item| item.id == id && item.id != workspace.id)
            .ok_or_else(|| HostError::state("Matching active worktree is unavailable"))?;
        if candidates.next().is_some() {
            return Err(HostError::state(
                "Multiple registered worktrees match this branch",
            ));
        }
        Some(dest.clone())
    } else {
        None
    };
    let payload = payload.clone();
    let result = spawn_blocking_workspace("Local branch management", move || {
        let root = open_validated_mobile_workspace_root(&workspace.path, roots.clone())?;
        let repo = open_mobile_git_repository(root.canonical_path())?;
        let (head, head_oid) = current_head(&repo)?;
        if workspace.branch.as_deref() != Some(head.as_str()) {
            return Err(HostError::state(
                "Registered branch differs from Git HEAD; refresh workspace",
            ));
        }
        if let Some(dest) = destination {
            let name = require_string_key(&payload, "sourceBranch")?;
            let oid = exact_oid(&require_string_key(&payload, "sourceOid")?)?;
            if require_string_key(&payload, "expectedBranch")? != head ||
                exact_oid(&require_string_key(&payload, "expectedHeadOid")?)? != head_oid {
                return Err(HostError::state("Source workspace changed; refresh the branch list"));
            }
            let destination_root = open_validated_mobile_workspace_root(&dest.path, roots)?;
            let destination_repo = open_mobile_git_repository(destination_root.canonical_path())?;
            verify_destination(&repo, &destination_repo, &name, oid)?;
            return Ok(json!({"sourceWorkspaceId":workspace.id,"sourceOid":oid.to_string(),"workspace":dest}));
        }
        let mut result = if write {
            mutate(&repo, &registered, &payload)?
        } else {
            catalog(&repo, &registered)?
        };
        result["workspaceId"] = json!(workspace.id);
        result["projectId"] = json!(workspace.project_id);
        result["instanceId"] = json!(workspace.instance_id);
        result["remoteActions"] = json!(true);
        append_workspace_targets(&mut result, workspaces.iter()
            .filter(|item| item.status == WorkspaceStatus::Active && item.archived_at.is_none())
            .filter_map(|item| Some((item.branch.as_deref()?, item.id.as_str(), item.name.as_str()))));
        if !write {
            let scope = json!(["branches",workspace.id,workspace.project_id,workspace.instance_id,root.canonical_path()]).to_string();
            return Ok(super::mobile_workspace_git_list_delta::response(scope, &payload, result, "name"));
        }
        Ok(result)
    }).await?;
    if open {
        let expected: Workspace = serde_json::from_value(result["workspace"].clone())
            .map_err(|_| HostError::state("Invalid workspace receipt"))?;
        let fresh = store
            .find_workspace(&expected.id)
            .await
            .map_err(|_| HostError::state("Workspace registry unavailable"))?
            .ok_or_else(|| HostError::state("Destination workspace removed"))?;
        if fresh.instance_id != expected.instance_id
            || fresh.project_id != expected.project_id
            || fresh.path != expected.path
            || fresh.branch != expected.branch
            || fresh.status != WorkspaceStatus::Active
            || fresh.archived_at.is_some()
        {
            return Err(HostError::state(
                "Destination workspace changed; refresh branches",
            ));
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::Path};

    fn commit(repo: &Repository, text: &str) -> Oid {
        let path = Path::new("file.txt");
        fs::write(repo.workdir().unwrap().join(path), text).unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(path).unwrap();
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let sig = git2::Signature::now("Test", "test@example.invalid").unwrap();
        let parent = repo.head().ok().and_then(|r| r.peel_to_commit().ok());
        repo.commit(
            Some("HEAD"),
            &sig,
            &sig,
            text,
            &tree,
            &parent.iter().collect::<Vec<_>>(),
        )
        .unwrap()
    }

    fn fixture(root: &Path) -> (Repository, Oid) {
        let repo = Repository::init(root).unwrap();
        repo.set_head("refs/heads/main").unwrap();
        let oid = commit(&repo, "initial\n");
        (repo, oid)
    }

    fn request(action: &str, source: &str, oid: Oid, head: Oid, dest: Option<&str>) -> Value {
        json!({"confirmed": true, "action": action, "sourceBranch": source,
            "sourceOid": oid.to_string(), "expectedBranch": "main",
            "expectedHeadOid": head.to_string(), "newBranch": dest})
    }

    #[test]
    fn mobile_local_branches_create_rename_delete_preserve_worktree() {
        let dir = tempfile::tempdir().unwrap();
        let (repo, head) = fixture(dir.path());
        fs::write(dir.path().join("file.txt"), "unsaved").unwrap();
        let registered = HashSet::from(["main".to_owned()]);
        mutate(
            &repo,
            &registered,
            &request("create", "main", head, head, Some("feature/one")),
        )
        .unwrap();
        assert_eq!(
            repo.find_branch("feature/one", BranchType::Local)
                .unwrap()
                .get()
                .target(),
            Some(head)
        );
        mutate(
            &repo,
            &registered,
            &request("rename", "feature/one", head, head, Some("feature/two")),
        )
        .unwrap();
        assert!(repo.find_branch("feature/one", BranchType::Local).is_err());
        mutate(
            &repo,
            &registered,
            &request("delete", "feature/two", head, head, None),
        )
        .unwrap();
        assert!(repo.find_branch("feature/two", BranchType::Local).is_err());
        assert_eq!(current_head(&repo).unwrap(), ("main".to_owned(), head));
        assert_eq!(
            fs::read_to_string(dir.path().join("file.txt")).unwrap(),
            "unsaved"
        );
    }

    #[test]
    fn mobile_branch_catalog_shared_walk_matches_individual_git_queries() {
        let dir = tempfile::tempdir().unwrap();
        let (repo, base) = fixture(dir.path());
        let mut tips = HashSet::from([base]);
        let mut head = base;
        for i in 0..16 {
            let oid = commit(&repo, &format!("commit {i}"));
            head = oid;
            tips.insert(oid);
            repo.branch(
                &format!("topic/{i:02}"),
                &repo.find_commit(oid).unwrap(),
                false,
            )
            .unwrap();
            repo.reference(
                &format!("refs/remotes/origin/topic/{i:02}"),
                oid,
                false,
                "fixture",
            )
            .unwrap();
        }
        let parent = repo.find_commit(base).unwrap();
        let tree = parent.tree().unwrap();
        let sig = git2::Signature::now("Test", "test@example.invalid").unwrap();
        let divergent = repo
            .commit(None, &sig, &sig, "divergent", &tree, &[&parent])
            .unwrap();
        tips.insert(divergent);
        repo.branch("divergent", &repo.find_commit(divergent).unwrap(), false)
            .unwrap();
        let baseline = |head: Oid| {
            tips.iter()
                .map(|&oid| {
                    (
                        oid,
                        oid == head || repo.graph_descendant_of(head, oid).unwrap(),
                    )
                })
                .collect::<HashMap<_, _>>()
        };
        let expected = baseline(head);
        let mut calls = 0;
        let result = merged_tips(&repo, head, &tips, SHARED_WALK_BUDGET, |oid| {
            calls += 1;
            repo.graph_descendant_of(head, oid).map_err(git_error)
        })
        .unwrap();
        assert_eq!(result, expected);
        assert_eq!(
            calls, 0,
            "one complete shared walk resolves all distinct tips"
        );
        let catalog = catalog(&repo, &HashSet::new()).unwrap();
        let rows = catalog["items"]
            .as_array()
            .unwrap()
            .iter()
            .chain(catalog["remoteItems"].as_array().unwrap())
            .collect::<Vec<_>>();
        for row in &rows {
            let oid = Oid::from_str(row["oid"].as_str().unwrap()).unwrap();
            assert_eq!(row["merged"], expected[&oid]);
        }
        eprintln!("Branch catalog fixture: {} refs, {} distinct tips, {} individual ancestry queries after one shared walk",
            rows.len(), tips.len(), calls);
        // Bounded/incomplete walk must not label unvisited ancestors as unmerged.
        let mut fallback = 0;
        let partial = merged_tips(&repo, head, &tips, 2, |oid| {
            fallback += 1;
            repo.graph_descendant_of(head, oid).map_err(git_error)
        })
        .unwrap();
        assert_eq!(partial, expected);
        assert!(fallback > 0);
        assert!(fallback < tips.len());
        // A moved HEAD changes facts even when the ref inventory is identical.
        let rewound = merged_tips(&repo, base, &tips, SHARED_WALK_BUDGET, |oid| {
            repo.graph_descendant_of(base, oid).map_err(git_error)
        })
        .unwrap();
        assert_eq!(rewound, baseline(base));
        assert!(!rewound[&head]);
        // Replacement refs are ineligible for the optional shared walk.
        repo.reference(&format!("refs/replace/{divergent}"), base, false, "fixture")
            .unwrap();
        assert!(!super::super::mobile_workspace_git_history_cache::eligible(
            &repo
        ));
        let mut fallback = 0;
        let replaced = merged_tips(&repo, head, &tips, SHARED_WALK_BUDGET, |oid| {
            fallback += 1;
            repo.graph_descendant_of(head, oid).map_err(git_error)
        })
        .unwrap();
        assert_eq!(replaced, baseline(head));
        assert_eq!(fallback, tips.len() - 1);
    }

    #[test]
    fn mobile_local_branches_reject_stale_unmerged_registered_and_linked() {
        let dir = tempfile::tempdir().unwrap();
        let (repo, head) = fixture(&dir.path().join("repo"));
        let base = repo.find_commit(head).unwrap();
        repo.branch("held", &base, false).unwrap();
        repo.branch("registered", &base, false).unwrap();
        let linked = dir.path().join("linked");
        let reference = repo.find_reference("refs/heads/held").unwrap();
        let mut options = git2::WorktreeAddOptions::new();
        options.reference(Some(&reference));
        repo.worktree("held", &linked, Some(&options)).unwrap();
        let registered = HashSet::from(["registered".to_owned()]);
        assert!(mutate(
            &repo,
            &registered,
            &request("rename", "held", head, head, Some("other"))
        )
        .is_err());
        assert!(mutate(
            &repo,
            &registered,
            &request("delete", "registered", head, head, None)
        )
        .is_err());
        assert!(mutate(
            &repo,
            &registered,
            &request("create", "main", head, head, Some("-invalid"))
        )
        .is_err());
        let new = commit(&repo, "second\n");
        assert!(mutate(
            &repo,
            &registered,
            &request("create", "main", head, new, Some("stale"))
        )
        .is_err());
        repo.branch("unmerged", &repo.find_commit(new).unwrap(), false)
            .unwrap();
        repo.reference("refs/heads/main", head, true, "test rewind")
            .unwrap();
        assert!(mutate(
            &repo,
            &registered,
            &request("delete", "unmerged", new, head, None)
        )
        .is_err());
        assert!(repo.find_branch("unmerged", BranchType::Local).is_ok());
        assert!(repo.find_branch("held", BranchType::Local).is_ok());
    }

    #[test]
    fn mobile_branch_destination_requires_same_repository_and_exact_checkout() {
        let dir = tempfile::tempdir().unwrap();
        let (repo, head) = fixture(&dir.path().join("repo"));
        let base = repo.find_commit(head).unwrap();
        repo.branch("feature/open", &base, false).unwrap();
        let linked = dir.path().join("linked");
        let reference = repo.find_reference("refs/heads/feature/open").unwrap();
        let mut options = git2::WorktreeAddOptions::new();
        options.reference(Some(&reference));
        repo.worktree("open", &linked, Some(&options)).unwrap();
        let destination = Repository::open(&linked).unwrap();
        verify_destination(&repo, &destination, "feature/open", head).unwrap();
        assert!(verify_destination(&repo, &destination, "main", head).is_err());
        let (foreign, _) = fixture(&dir.path().join("foreign"));
        assert!(verify_destination(&repo, &foreign, "feature/open", head).is_err());
        let moved = commit(&destination, "changed destination\n");
        assert_ne!(moved, head);
        assert!(verify_destination(&repo, &destination, "feature/open", head).is_err());
        verify_destination(&repo, &destination, "feature/open", moved).unwrap();
        assert_eq!(current_head(&repo).unwrap(), ("main".to_owned(), head));
    }

    #[test]
    fn mobile_remote_tracking_preserves_checkout_and_rejects_symbolic_or_stale_refs() {
        let dir = tempfile::tempdir().unwrap();
        let (repo, head) = fixture(dir.path());
        repo.remote("origin", "https://example.invalid/repo.git")
            .unwrap();
        repo.reference("refs/remotes/origin/topic", head, false, "fixture")
            .unwrap();
        repo.reference_symbolic(
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/topic",
            false,
            "fixture",
        )
        .unwrap();
        let registered = HashSet::from(["main".to_owned()]);
        let state = catalog(&repo, &registered).unwrap();
        let items = state["remoteItems"].as_array().unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["name"], "origin/topic");
        assert_eq!(items[0]["remote"], true);
        assert!(mutate(
            &repo,
            &registered,
            &request("track", "origin/HEAD", head, head, Some("bad"))
        )
        .is_err());
        assert!(mutate(
            &repo,
            &registered,
            &request("track", "origin/topic", Oid::ZERO_SHA1, head, Some("stale"))
        )
        .is_err());
        fs::write(dir.path().join("file.txt"), "unsaved").unwrap();
        let receipt = mutate(
            &repo,
            &registered,
            &request("track", "origin/topic", head, head, Some("topic")),
        )
        .unwrap();
        assert_eq!(receipt["action"], "track");
        let branch = repo.find_branch("topic", BranchType::Local).unwrap();
        assert_eq!(branch.get().target(), Some(head));
        assert_eq!(
            branch.upstream().unwrap().name().unwrap(),
            Some("origin/topic")
        );
        assert_eq!(current_head(&repo).unwrap(), ("main".to_owned(), head));
        assert_eq!(
            fs::read_to_string(dir.path().join("file.txt")).unwrap(),
            "unsaved"
        );
        assert!(mutate(
            &repo,
            &registered,
            &request("track", "origin/topic", head, head, Some("topic"))
        )
        .is_err());
        assert!(repo.find_branch("bad", BranchType::Local).is_err());
        assert!(repo.find_branch("stale", BranchType::Local).is_err());
    }
}
