//! Reviewed rename/delete of unoccupied local refs in an attached linked
//! worktree. Never changes any HEAD, index, working file or branch config.
use super::branch_checkout::{occupied, peers, PeerLock};
use super::*;
use std::collections::BTreeSet;

fn denied() -> HostError {
    state("Linked branch edit changed or is unsafe. Refresh and review again.")
}

fn protected(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "head" | "main" | "master"
    )
}

fn direct(repo: &Repository, name: &str) -> HostResult<Option<Oid>> {
    match repo.find_reference(name) {
        Ok(reference) if reference.symbolic_target().map_err(|_| denied())?.is_none() => {
            reference.target().map(Some).ok_or_else(denied)
        }
        Err(error) if error.code() == git2::ErrorCode::NotFound => Ok(None),
        _ => Err(denied()),
    }
}

// Refuse branch-specific configuration instead of silently losing upstream,
// descriptions or a custom push policy. Worktree-specific and conditional
// config can hide dependencies in a different checkout.
fn config_guard(repo: &Repository, names: &[&str]) -> HostResult<String> {
    let config = repo.config().map_err(|_| denied())?;
    match config.get_bool("extensions.worktreeConfig") {
        Ok(true) => return Err(denied()),
        Ok(false) => {}
        Err(e) if e.code() == git2::ErrorCode::NotFound => {}
        Err(_) => return Err(denied()),
    }
    let mut entries = config.entries(None).map_err(|_| denied())?;
    let prefixes = names
        .iter()
        .map(|name| format!("branch.{name}.").to_lowercase())
        .collect::<Vec<_>>();
    let refs = names
        .iter()
        .map(|name| format!("refs/heads/{name}").to_lowercase())
        .collect::<Vec<_>>();
    let mut count = 0;
    while let Some(entry) = entries.next() {
        count += 1;
        if count > 4096 {
            return Err(denied());
        }
        let entry = entry.map_err(|_| denied())?;
        let name = entry.name().map_err(|_| denied())?.to_lowercase();
        if name.starts_with("includeif.") || prefixes.iter().any(|prefix| name.starts_with(prefix))
        {
            return Err(state(
                "Branch configuration or conditional includes require desktop review.",
            ));
        }
        if entry.has_value() {
            let value = entry.value().map_err(|_| denied())?.to_lowercase();
            // Also reject references in another branch's upstream/remote config.
            if refs.iter().any(|reference| value.contains(reference)) {
                return Err(state(
                    "A Git configuration entry refers to this branch. Use desktop Git.",
                ));
            }
        }
    }
    configuration(repo, false)
}

fn no_alias(repo: &Repository, names: &[&str]) -> HostResult<()> {
    let refs = names
        .iter()
        .map(|name| format!("refs/heads/{name}").to_lowercase())
        .collect::<Vec<_>>();
    for (i, reference) in repo.references().map_err(|_| denied())?.enumerate() {
        if i >= 16384 {
            return Err(denied());
        }
        let reference = reference.map_err(|_| denied())?;
        if let Some(target) = reference.symbolic_target().map_err(|_| denied())? {
            if refs.contains(&target.to_lowercase()) {
                return Err(state(
                    "A symbolic ref refers to this branch. Use desktop Git.",
                ));
            }
        }
    }
    Ok(())
}

fn log_bytes(root: &WorkspaceNestedGitRoot, name: &str) -> HostResult<Option<Vec<u8>>> {
    branches::metadata_branch(&root.common_path(), name)?;
    let path = root.common_path().join("logs/refs/heads").join(name);
    match std::fs::symlink_metadata(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(denied()),
        Ok(_) => {
            checked_file(&path, 2 * 1024 * 1024)?;
            let mut bytes = Vec::new();
            std::fs::File::open(path)
                .map_err(|_| denied())?
                .take(2 * 1024 * 1024 + 1)
                .read_to_end(&mut bytes)
                .map_err(|_| denied())?;
            if bytes.len() > 2 * 1024 * 1024 {
                return Err(denied());
            }
            Ok(Some(bytes))
        }
    }
}

fn log_digest(root: &WorkspaceNestedGitRoot, name: &str) -> HostResult<Option<String>> {
    Ok(log_bytes(root, name)?.map(|bytes| hex::encode(Sha256::digest(bytes))))
}

const RENAME_MESSAGE: &str = "branch: mobile reviewed rename";

// Copy the exact original bytes only over the freshly created log, under
// standard reflog locks. The source ref remains intact throughout.
fn preserve_log(root: &WorkspaceNestedGitRoot, plan: &Plan) -> HostResult<()> {
    let Some(expected) = plan.source_log.as_deref() else {
        return Ok(());
    };
    let name = plan.destination.as_deref().ok_or_else(denied)?;
    let source = root
        .common_path()
        .join("logs/refs/heads")
        .join(&plan.source);
    let destination = root.common_path().join("logs/refs/heads").join(name);
    let _source_lock = PeerLock::acquire_file(&source, 2 * 1024 * 1024)?;
    let destination_lock = PeerLock::acquire_file(&destination, 2 * 1024 * 1024)?;
    let bytes = log_bytes(root, &plan.source)?.ok_or_else(denied)?;
    if hex::encode(Sha256::digest(&bytes)) != expected {
        return Err(denied());
    }
    let fresh = log_bytes(root, name)?.ok_or_else(denied)?;
    if fresh == bytes {
        return Ok(());
    }
    let prefix = format!("{} {} ", Oid::ZERO_SHA1, plan.oid);
    let suffix = format!("\t{RENAME_MESSAGE}\n");
    if fresh.iter().filter(|byte| **byte == b'\n').count() != 1
        || !fresh.starts_with(prefix.as_bytes())
        || !fresh.ends_with(suffix.as_bytes())
    {
        return Err(state(
            "Destination reflog changed; both refs retained. Refresh.",
        ));
    }
    destination_lock.publish(&destination, &bytes)?;
    if log_digest(root, name)?.as_deref() != Some(expected) {
        return Err(denied());
    }
    Ok(())
}

#[derive(Debug, PartialEq, Eq)]
struct Plan {
    action: String,
    branch: String,
    head: Oid,
    source: String,
    oid: Oid,
    destination: Option<String>,
    catalog: Value,
    config: String,
    peers: Vec<(PathBuf, String)>,
    source_log: Option<String>,
}

fn prepare(root: &WorkspaceNestedGitRoot, repo: &Repository, payload: &Value) -> HostResult<Plan> {
    if root.kind() != WorkspaceNestedGitKind::LinkedWorktree {
        return Err(denied());
    }
    index_eligible(root, repo)?;
    let (branch, head) = inspection::observed_head(root, repo)?;
    let branch = branch.ok_or_else(denied)?;
    let action = require_string_key(payload, "action")?;
    let source = require_string_key(payload, "sourceBranch")?;
    let oid = history::oid(&require_string_key(payload, "sourceOid")?)?;
    if !matches!(action.as_str(), "rename" | "delete")
        || payload["expectedBranch"] != branch
        || payload["expectedHeadOid"] != head.to_string()
        || source.to_lowercase() == branch.to_lowercase()
        || protected(&source)
    {
        return Err(denied());
    }
    let common = root.common_path();
    branches::metadata_branch(&common, &branch)?;
    branches::metadata_branch(&common, &source)?;
    let peer_heads = peers(root)?;
    if occupied(&peer_heads, &branch) || occupied(&peer_heads, &source) {
        return Err(state("Branch is checked out in another worktree."));
    }
    let catalog = local_branch_catalog(repo)?;
    let items = catalog["items"].as_array().ok_or_else(denied)?;
    if catalog["truncated"] != false
        || !items.iter().any(|item| {
            item["name"] == source && item["oid"] == oid.to_string() && item["current"] == false
        })
        || items
            .iter()
            .filter(|item| {
                item["name"]
                    .as_str()
                    .is_some_and(|name| name.to_lowercase() == source.to_lowercase())
            })
            .count()
            != 1
        || direct(repo, &format!("refs/heads/{source}"))? != Some(oid)
    {
        return Err(denied());
    }
    repo.find_commit(oid).map_err(|_| denied())?;
    let destination = if action == "rename" {
        if items.len() >= 512 {
            return Err(denied());
        }
        let name = require_string_key(payload, "newBranch")?;
        branches::metadata_branch(&common, &name)?;
        let lower = name.to_lowercase();
        if protected(&name)
            || items.iter().any(|item| {
                item["name"].as_str().is_none_or(|actual| {
                    let actual = actual.to_lowercase();
                    actual == lower
                        || actual.starts_with(&format!("{lower}/"))
                        || lower.starts_with(&format!("{actual}/"))
                })
            })
            || occupied(&peer_heads, &name)
            || direct(repo, &format!("refs/heads/{name}"))?.is_some()
            || log_digest(root, &name)?.is_some()
        {
            return Err(state(
                "Destination branch or reflog already exists or overlaps another ref.",
            ));
        }
        Some(name)
    } else {
        if !payload["newBranch"].is_null()
            || (oid != head && !repo.graph_descendant_of(head, oid).map_err(|_| denied())?)
        {
            return Err(state("Branch is not fully merged into current HEAD."));
        }
        None
    };
    let mut names = vec![source.as_str()];
    if let Some(name) = destination.as_deref() {
        names.push(name);
    }
    let config = config_guard(repo, &names)?;
    no_alias(repo, &names)?;
    let source_log = log_digest(root, &source)?;
    Ok(Plan {
        action,
        branch,
        head,
        source,
        oid,
        destination,
        catalog,
        config,
        peers: peer_heads,
        source_log,
    })
}

fn expected_catalog(
    plan: &Plan,
    keep_source: bool,
    include_destination: bool,
) -> HostResult<Value> {
    let mut result = plan.catalog.clone();
    let items = result["items"].as_array_mut().ok_or_else(denied)?;
    if !keep_source {
        items.retain(|item| item["name"] != plan.source);
    }
    if include_destination {
        let name = plan.destination.as_deref().ok_or_else(denied)?;
        items.push(json!({"name":name,"oid":plan.oid.to_string(),"current":false}));
    }
    items.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    Ok(result)
}

fn validate_phase(
    root: &WorkspaceNestedGitRoot,
    repo: &Repository,
    plan: &Plan,
    keep_source: bool,
    include_destination: bool,
    verify_destination_log: bool,
) -> HostResult<()> {
    index_eligible(root, repo)?;
    let mut names = vec![plan.source.as_str()];
    if let Some(name) = plan.destination.as_deref() {
        names.push(name);
    }
    if inspection::observed_head(root, repo)? != (Some(plan.branch.clone()), plan.head)
        || peers(root)? != plan.peers
        || config_guard(repo, &names)? != plan.config
        || local_branch_catalog(repo)? != expected_catalog(plan, keep_source, include_destination)?
        || direct(repo, &format!("refs/heads/{}", plan.source))? != keep_source.then_some(plan.oid)
    {
        return Err(denied());
    }
    no_alias(repo, &names)?;
    let source_log = log_digest(root, &plan.source)?;
    if (keep_source || source_log.is_some()) && source_log != plan.source_log {
        return Err(denied());
    }
    if let Some(name) = plan.destination.as_deref() {
        if direct(repo, &format!("refs/heads/{name}"))? != include_destination.then_some(plan.oid) {
            return Err(denied());
        }
        // An existing source log must be copied exactly before removing the old ref.
        if verify_destination_log
            && include_destination
            && plan.source_log.is_some()
            && log_digest(root, name)? != plan.source_log
        {
            return Err(state(
                "Renamed branch reflog not confirmed. Refresh before retrying.",
            ));
        }
    }
    Ok(())
}

pub(in super::super::super) async fn handle(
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
    if !keys_exact(payload, &keys) || (applying && payload["confirmed"] != true) {
        return Err(denied());
    }
    let workspace = workspace_for_mobile_file_request(store, payload).await?;
    let relative = require_string_key(payload, "gitRoot")?;
    if workspace.status != WorkspaceStatus::Active
        || workspace.archived_at.is_some()
        || !portable_path(&relative)
    {
        return Err(denied());
    }
    let roots = known_workspace_paths(store).await?;
    let store = store.clone();
    let payload = payload.clone();
    let runtime = tokio::runtime::Handle::current();
    spawn_blocking_workspace("Reviewed linked branch edit", move || {
        let _gate = SCOPE_GATE.try_lock().map_err(|_| denied())?;
        let workspace_root = open_validated_mobile_workspace_root(&workspace.path, roots.clone())?;
        mobile_workspace_directory_relocate::check_registered_boundaries(
            &workspace_root,
            &roots,
            &relative,
            "",
        )?;
        let root = open_workspace_nested_git_inspection_root(&workspace_root, &relative)
            .map_err(workspace_file_error)?;
        if root.kind() != WorkspaceNestedGitKind::LinkedWorktree {
            return Err(denied());
        }
        let observed = inspection::open(&root, &workspace_root, &roots)?;
        let inspect = inspection::token(&workspace, &root, &relative, &observed)?;
        if payload["inspectionToken"] != inspect {
            return Err(denied());
        }
        let plan = prepare(&root, &observed.repo, &payload)?;
        let mut receipt = payload.clone();
        receipt
            .as_object_mut()
            .ok_or_else(denied)?
            .remove("confirmed");
        receipt
            .as_object_mut()
            .ok_or_else(denied)?
            .remove("expectedToken");
        let review = token(
            owner,
            &workspace,
            &root,
            &relative,
            "linkedBranchEdit",
            &json!([
                receipt,
                plan.catalog,
                plan.config,
                plan.peers,
                plan.source_log
            ]),
        )?;
        let reopen = || -> HostResult<inspection::Inspection> {
            let current = runtime
                .block_on(store.find_workspace(&workspace.id))
                .map_err(|_| denied())?
                .ok_or_else(denied)?;
            if current.instance_id != workspace.instance_id
                || current.path != workspace.path
                || current.project_id != workspace.project_id
                || current.status != WorkspaceStatus::Active
                || current.archived_at.is_some()
            {
                return Err(denied());
            }
            let current_roots = runtime.block_on(known_workspace_paths(&store))?;
            if current_roots.len() != roots.len()
                || current_roots.iter().any(|p| !roots.contains(p))
            {
                return Err(denied());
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
                return Err(denied());
            }
            let checked = inspection::open(&fresh, &current_workspace, &current_roots)?;
            if checked.info != observed.info
                || inspection::token(&workspace, &root, &relative, &checked)? != inspect
            {
                return Err(denied());
            }
            Ok(checked)
        };
        if prepare(&root, &reopen()?.repo, &payload)? != plan {
            return Err(denied());
        }
        if applying {
            check_token(&payload, &review)?;
            let _peer_locks = plan
                .peers
                .iter()
                .map(|(dir, _)| PeerLock::acquire(dir))
                .collect::<HostResult<Vec<_>>>()?;
            let _config_lock =
                PeerLock::acquire_file(&root.common_path().join("config"), 2 * 1024 * 1024)?;
            let source_ref = format!("refs/heads/{}", plan.source);
            let destination_ref = plan
                .destination
                .as_ref()
                .map(|name| format!("refs/heads/{name}"));
            let mut locks = BTreeSet::from([
                "HEAD".to_owned(),
                format!("refs/heads/{}", plan.branch),
                source_ref.clone(),
            ]);
            if let Some(name) = &destination_ref {
                locks.insert(name.clone());
            }
            let fresh = reopen()?;
            let mut tx = fresh.repo.transaction().map_err(|_| denied())?;
            for reference in &locks {
                tx.lock_ref(reference).map_err(|_| denied())?;
            }
            if prepare(&root, &reopen()?.repo, &payload)? != plan {
                return Err(denied());
            }
            if let Some(destination) = &destination_ref {
                let sig = fresh.repo.signature().map_err(|_| {
                    state("Configure Git user.name and user.email before renaming.")
                })?;
                tx.set_target(destination, plan.oid, Some(&sig), RENAME_MESSAGE)
                    .map_err(|_| denied())?;
                // Publish the destination first. Any interrupted rename leaves
                // a recoverable duplicate; never remove the only verified ref.
                tx.commit().map_err(|_| denied())?;
                let next = reopen()?;
                let mut removal = next.repo.transaction().map_err(|_| denied())?;
                for reference in &locks {
                    removal.lock_ref(reference).map_err(|_| denied())?;
                }
                validate_phase(&root, &reopen()?.repo, &plan, true, true, false)?;
                preserve_log(&root, &plan)?;
                validate_phase(&root, &reopen()?.repo, &plan, true, true, true)?;
                removal.remove(&source_ref).map_err(|_| denied())?;
                removal.commit().map_err(|_| denied())?;
            } else {
                tx.remove(&source_ref).map_err(|_| denied())?;
                tx.commit().map_err(|_| denied())?;
            }
            // git2 transaction.remove removes the ref but leaves its reflog.
            // Reacquire the exact ref locks and clean only the original log,
            // never a replacement branch's history.
            let after = reopen()?;
            let mut cleanup = after.repo.transaction().map_err(|_| denied())?;
            for reference in &locks {
                cleanup.lock_ref(reference).map_err(|_| denied())?;
            }
            let renamed = destination_ref.is_some();
            validate_phase(&root, &reopen()?.repo, &plan, false, renamed, true)?;
            if log_digest(&root, &plan.source)?.is_some() {
                let path = root
                    .common_path()
                    .join("logs/refs/heads")
                    .join(&plan.source);
                let _log_lock = PeerLock::acquire_file(&path, 2 * 1024 * 1024)?;
                let checked = reopen()?;
                validate_phase(&root, &checked.repo, &plan, false, renamed, true)?;
                checked
                    .repo
                    .reflog_delete(&source_ref)
                    .map_err(|_| denied())?;
            }
            validate_phase(&root, &reopen()?.repo, &plan, false, renamed, true)?;
            if log_digest(&root, &plan.source)?.is_some() {
                return Err(state("Old branch reflog cleanup unconfirmed. Refresh."));
            }
        }
        receipt["reviewToken"] = json!(review);
        receipt["applied"] = json!(applying);
        receipt["resultBranch"] = json!(plan.branch);
        receipt["resultHeadOid"] = json!(plan.head.to_string());
        Ok(receipt)
    })
    .await
}
