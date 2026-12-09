//! Reviewed checkout of an existing local branch in an attached linked
//! worktree. No shared branch target, parent index, or peer HEAD is changed.
use super::*;
use std::collections::BTreeSet;

fn denied() -> HostError {
    state("Linked branch checkout changed or is unsafe. Refresh and review again.")
}

// Snapshot all registered administrative HEADs, not just the owner HEAD.
// Refuse ambiguous or in-progress peers, including detached rebase/bisect.
pub(super) fn peers(root: &WorkspaceNestedGitRoot) -> HostResult<Vec<(PathBuf, String)>> {
    let common = root.common_path();
    let selected = root.git_path();
    branches::metadata_path(&common, "worktrees")?;
    let mut dirs = vec![common.clone()];
    for (i, row) in std::fs::read_dir(common.join("worktrees"))
        .map_err(|_| denied())?
        .enumerate()
    {
        if i >= 256 {
            return Err(denied());
        }
        let path = row.map_err(|_| denied())?.path();
        let meta = std::fs::symlink_metadata(&path).map_err(|_| denied())?;
        if !meta.is_dir()
            || meta.file_type().is_symlink()
            || dunce::canonicalize(&path).ok().as_ref() != Some(&path)
        {
            return Err(denied());
        }
        dirs.push(path);
    }
    if !dirs.contains(&selected) {
        return Err(denied());
    }
    dirs.sort();
    let mut result = Vec::new();
    for dir in dirs {
        for name in [
            "rebase-merge",
            "rebase-apply",
            "BISECT_START",
            "sequencer",
            "MERGE_HEAD",
            "CHERRY_PICK_HEAD",
            "REVERT_HEAD",
        ] {
            match std::fs::symlink_metadata(dir.join(name)) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                _ => return Err(denied()),
            }
        }
        if dir != selected {
            result.push((dir.clone(), head_text(&dir)?));
        }
    }
    Ok(result)
}

pub(super) fn occupied(peers: &[(PathBuf, String)], name: &str) -> bool {
    let reference = format!("ref: refs/heads/{name}");
    peers
        .iter()
        .any(|(_, head)| head.to_lowercase() == reference.to_lowercase())
}

pub(in super::super::super) fn availability(
    root: &WorkspaceNestedGitRoot,
    repo: &Repository,
) -> HostResult<Value> {
    if root.kind() != WorkspaceNestedGitKind::LinkedWorktree {
        return Err(denied());
    }
    index_eligible(root, repo)?;
    let (branch, _) = inspection::observed_head(root, repo)?;
    let branch = branch.ok_or_else(denied)?;
    let snapshot = peers(root)?;
    if occupied(&snapshot, &branch) {
        return Err(denied());
    }
    let names = snapshot
        .iter()
        .filter_map(|(_, head)| head.strip_prefix("ref: refs/heads/"))
        .collect::<BTreeSet<_>>();
    Ok(json!(names))
}

// Hold ordinary HEAD locks of existing peer administrative directories.
// This does not publish any peer HEAD or alter their indexes. Unknown or
// concurrently registered worktrees invalidate the reviewed snapshot.
pub(super) struct PeerLock {
    path: PathBuf,
    file: Option<std::fs::File>,
    published: bool,
}
impl PeerLock {
    pub(super) fn acquire(dir: &Path) -> HostResult<Self> {
        Self::acquire_file(&dir.join("HEAD"), 4096)
    }
    pub(super) fn acquire_file(target: &Path, limit: u64) -> HostResult<Self> {
        checked_file(target, limit)?;
        let mut name = target.as_os_str().to_os_string();
        name.push(".lock");
        let path = PathBuf::from(name);
        let file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|_| state("Git metadata is busy; refresh."))?;
        Ok(Self {
            path,
            file: Some(file),
            published: false,
        })
    }
    pub(super) fn publish(mut self, target: &Path, bytes: &[u8]) -> HostResult<()> {
        let file = self.file.as_mut().ok_or_else(denied)?;
        file.write_all(bytes)
            .and_then(|_| file.sync_all())
            .map_err(|_| denied())?;
        drop(self.file.take());
        std::fs::rename(&self.path, target).map_err(|_| denied())?;
        self.published = true;
        Ok(())
    }
}
impl Drop for PeerLock {
    fn drop(&mut self) {
        drop(self.file.take());
        if !self.published {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

#[derive(PartialEq, Eq)]
struct Plan {
    branch: String,
    head: Oid,
    target_branch: String,
    target: Oid,
    tree: Oid,
    catalog: Value,
    changes: Value,
    working: Value,
    index_sha: String,
    config: String,
    peers: Vec<(PathBuf, String)>,
}

fn prepare(
    root: &WorkspaceNestedGitRoot,
    repo: &Repository,
    payload: &Value,
    boundary: &impl Fn(&str) -> HostResult<()>,
) -> HostResult<Plan> {
    if root.kind() != WorkspaceNestedGitKind::LinkedWorktree
        || payload["action"] != "checkout"
        || !payload["newBranch"].is_null()
    {
        return Err(denied());
    }
    index_eligible(root, repo)?;
    let (branch, head) = inspection::observed_head(root, repo)?;
    let branch = branch.ok_or_else(denied)?;
    let target_branch = require_string_key(payload, "sourceBranch")?;
    let target = history::oid(&require_string_key(payload, "sourceOid")?)?;
    if payload["expectedBranch"] != branch
        || payload["expectedHeadOid"] != head.to_string()
        || target_branch.eq_ignore_ascii_case(&branch)
    {
        return Err(denied());
    }
    let common = root.common_path();
    branches::metadata_branch(&common, &branch)?;
    branches::metadata_branch(&common, &target_branch)?;
    branches::metadata_path(&root.git_path(), "logs/HEAD")?;
    let catalog = local_branch_catalog(repo)?;
    if catalog["truncated"] != false
        || !catalog["items"]
            .as_array()
            .ok_or_else(denied)?
            .iter()
            .any(|item| item["name"] == target_branch && item["oid"] == target.to_string())
    {
        return Err(denied());
    }
    let reference = repo
        .find_reference(&format!("refs/heads/{target_branch}"))
        .map_err(|_| denied())?;
    if reference.symbolic_target().map_err(|_| denied())?.is_some()
        || reference.target() != Some(target)
    {
        return Err(denied());
    }
    let peer_heads = peers(root)?;
    if occupied(&peer_heads, &branch) || occupied(&peer_heads, &target_branch) {
        return Err(state("This branch is checked out in another worktree."));
    }
    branches::clean_checkout(repo)?;
    let old = repo
        .find_commit(head)
        .map_err(|_| denied())?
        .tree()
        .map_err(|_| denied())?;
    let commit = repo.find_commit(target).map_err(|_| denied())?;
    let tree = commit.tree().map_err(|_| denied())?;
    let changes = integrate::changed_paths(root, repo, &old, &tree, boundary)?;
    let mut paths = BTreeSet::new();
    for row in changes.as_array().ok_or_else(denied)? {
        let path = row["path"].as_str().ok_or_else(denied)?;
        paths.insert(path.to_owned());
        if row["status"] == "added"
            && root
                .validate_regular_path(path)
                .map_err(workspace_file_error)?
        {
            return Err(state("An ignored or untracked file would be overwritten."));
        }
    }
    branches::checkout_preflight(root, repo, &commit, boundary)?;
    Ok(Plan {
        branch,
        head,
        target_branch,
        target,
        tree: tree.id(),
        catalog,
        changes,
        working: integrate::working_fingerprint(root, &paths)?,
        index_sha: index_digest(root, repo)?,
        config: configuration(repo, false)?,
        peers: peer_heads,
    })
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
    if !keys_exact(payload, &keys)
        || payload["action"] != "checkout"
        || (applying && payload["confirmed"] != true)
    {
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
    spawn_blocking_workspace("Reviewed linked branch checkout", move || {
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
        let boundary = |path: &str| {
            mobile_workspace_directory_relocate::check_registered_boundaries(
                &workspace_root,
                &roots,
                &format!("{relative}/{path}"),
                "",
            )
        };
        let plan = prepare(&root, &observed.repo, &payload, &boundary)?;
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
            "linkedBranchCheckout",
            &json!([
                receipt,
                plan.tree.to_string(),
                plan.catalog,
                plan.changes,
                plan.working,
                plan.index_sha,
                plan.config,
                plan.peers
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
            if checked.info != observed.info {
                return Err(denied());
            }
            Ok(checked)
        };
        let checked = || -> HostResult<inspection::Inspection> {
            let fresh = reopen()?;
            if inspection::token(&workspace, &root, &relative, &fresh)? != inspect {
                return Err(denied());
            }
            Ok(fresh)
        };
        if prepare(&root, &checked()?.repo, &payload, &boundary)? != plan {
            return Err(denied());
        }
        if applying {
            check_token(&payload, &review)?;
            let child_lock = IndexGuard::acquire(&root)?;
            let _peer_locks = plan
                .peers
                .iter()
                .map(|(dir, _)| PeerLock::acquire(dir))
                .collect::<HostResult<Vec<_>>>()?;
            let locked = checked()?;
            let old_ref = format!("refs/heads/{}", plan.branch);
            let target_ref = format!("refs/heads/{}", plan.target_branch);
            let mut tx = locked.repo.transaction().map_err(|_| denied())?;
            for name in BTreeSet::from(["HEAD".to_owned(), old_ref.clone(), target_ref.clone()]) {
                tx.lock_ref(&name).map_err(|_| denied())?;
            }
            let fresh = checked()?;
            if prepare(&root, &fresh.repo, &payload, &boundary)? != plan {
                return Err(denied());
            }
            let commit = fresh.repo.find_commit(plan.target).map_err(|_| denied())?;
            let tree = commit.tree().map_err(|_| denied())?;
            if tree.id() != plan.tree {
                return Err(denied());
            }
            let bytes = gitlink::checkout::serialize_index(&root, &fresh.repo, &tree)?;
            if prepare(&root, &checked()?.repo, &payload, &boundary)? != plan {
                return Err(denied());
            }
            let mut options = git2::build::CheckoutBuilder::new();
            options.safe().overwrite_ignored(false).update_index(false);
            fresh
                .repo
                .checkout_tree(commit.as_object(), Some(&mut options))
                .map_err(|_| state("Linked checkout result unconfirmed. Refresh."))?;
            let after_work = checked()?;
            if index_digest(&root, &after_work.repo)? != plan.index_sha
                || configuration(&after_work.repo, false)? != plan.config
                || peers(&root)? != plan.peers
            {
                return Err(denied());
            }
            child_lock.publish(&root.git_path().join("index"), &bytes)?;
            let after_index = checked()?;
            let mut index = normal_index(&after_index.repo)?;
            if index
                .write_tree_to(&after_index.repo)
                .map_err(|_| denied())?
                != plan.tree
                || index_bytes(&root, &after_index.repo)? != bytes
                || peers(&root)? != plan.peers
                || configuration(&after_index.repo, false)? != plan.config
            {
                return Err(denied());
            }
            integrate::worktree_matches_index(&after_index.repo)?;
            // Only selected HEAD changes; the two shared branch OIDs remain fixed.
            tx.set_symbolic_target(
                "HEAD",
                &target_ref,
                None,
                "checkout: mobile reviewed linked branch",
            )
            .map_err(|_| denied())?;
            tx.commit().map_err(|_| denied())?;
            let after = reopen()?;
            if inspection::observed_head(&root, &after.repo)?
                != (Some(plan.target_branch.clone()), plan.target)
                || head_text(&root.git_path())? != format!("ref: {target_ref}")
                || index_bytes(&root, &after.repo)? != bytes
                || peers(&root)? != plan.peers
                || configuration(&after.repo, false)? != plan.config
                || after
                    .repo
                    .find_reference(&old_ref)
                    .map_err(|_| denied())?
                    .target()
                    != Some(plan.head)
                || after
                    .repo
                    .find_reference(&target_ref)
                    .map_err(|_| denied())?
                    .target()
                    != Some(plan.target)
                || after.repo.state() != git2::RepositoryState::Clean
            {
                return Err(state("Linked checkout result unconfirmed. Refresh."));
            }
            branches::clean_checkout(&after.repo)?;
        }
        receipt["reviewToken"] = json!(review);
        receipt["applied"] = json!(applying);
        receipt["resultBranch"] = json!(if applying {
            &plan.target_branch
        } else {
            &plan.branch
        });
        receipt["resultHeadOid"] =
            json!(if applying { plan.target } else { plan.head }.to_string());
        receipt["targetTreeOid"] = json!(plan.tree.to_string());
        receipt["changes"] = plan.changes;
        Ok(receipt)
    })
    .await
}
