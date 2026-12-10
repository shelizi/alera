//! Review and stage precisely one verified submodule commit in its parent's
//! index. Never checks out either repository or advances any ref.
use super::*;
#[path = "mobile_workspace_git_scope_submodule_checkout.rs"]
pub(in super::super::super) mod checkout;

fn denied() -> HostError {
    state("Submodule gitlink changed or cannot be safely updated. Refresh and review again.")
}

fn parent_head(repo: &Repository, git: &Path) -> HostResult<(Option<String>, Oid)> {
    if repo.state() != git2::RepositoryState::Clean {
        return Err(denied());
    }
    let reference = repo.head().map_err(|_| denied())?;
    let oid = reference.peel_to_commit().map_err(|_| denied())?.id();
    let branch = if reference.is_branch() {
        let name = reference.shorthand().map_err(|_| denied())?.to_owned();
        branches::metadata_branch(git, &name)?;
        if reference.symbolic_target().map_err(|_| denied())?.is_some()
            || reference.target() != Some(oid)
            || head_text(git)? != format!("ref: refs/heads/{name}")
        {
            return Err(denied());
        }
        Some(name)
    } else if repo.head_detached().map_err(|_| denied())? && head_text(git)? == oid.to_string() {
        None
    } else {
        return Err(denied());
    };
    Ok((branch, oid))
}

#[derive(Debug, PartialEq, Eq)]
struct Plan {
    receipt: Value,
    parent_sha: String,
    original_semantic: String,
    candidate_semantic: String,
    parent_config: String,
    module_config: String,
    mapping_sha: String,
    child_index_sha: String,
}
struct Candidate {
    plan: Plan,
    original: Vec<u8>,
    entry: git2::IndexEntry,
}

fn open_parent(root: &WorkspaceNestedGitRoot) -> HostResult<Repository> {
    let path = root.metadata_owner_path();
    let git = path.join(".git");
    let repo = open_mobile_git_repository(path)?;
    if repo.is_bare()
        || repo.is_worktree()
        || dunce::canonicalize(repo.path()).ok().as_ref() != Some(&git)
        || dunce::canonicalize(repo.commondir()).ok().as_ref() != Some(&git)
        || repo
            .workdir()
            .and_then(|p| dunce::canonicalize(p).ok())
            .as_deref()
            != Some(path)
    {
        return Err(denied());
    }
    Ok(repo)
}

fn prepare(
    root: &WorkspaceNestedGitRoot,
    observed: &inspection::Inspection,
    parent: &Repository,
    unstage: bool,
) -> HostResult<Candidate> {
    if root.kind() != WorkspaceNestedGitKind::Submodule
        || observed.repo.state() != git2::RepositoryState::Clean
    {
        return Err(denied());
    }
    let (_, head) = inspection::observed_head(root, &observed.repo)?;
    let owner = root.metadata_owner_path();
    let git = owner.join(".git");
    let relative = root
        .canonical_path()
        .strip_prefix(owner)
        .map_err(|_| denied())?
        .to_str()
        .ok_or_else(denied)?
        .replace('\\', "/");
    if !portable_path(&relative) {
        return Err(denied());
    }
    let (branch, parent_oid) = parent_head(parent, &git)?;
    let mut index = normal_index(parent)?;
    let original = index_bytes_at(&git, parent)?;
    let original_semantic = index_fingerprint(&index);
    let mut entry = index
        .get_path(Path::new(&relative), 0)
        .filter(|entry| {
            entry.mode == 0o160000
                && (entry.flags & 0xb000) == 0
                && (entry.flags_extended & 0x6000) == 0
        })
        .ok_or_else(denied)?;
    let previous = entry.id;
    if observed.info["gitlinkOid"] != previous.to_string() {
        return Err(denied());
    }
    let committed = parent
        .find_commit(parent_oid)
        .map_err(|_| denied())?
        .tree()
        .map_err(|_| denied())?
        .get_path(Path::new(&relative))
        .ok()
        .filter(|item| item.filemode() == 0o160000)
        .map(|item| item.id());
    // Unstage restores only an existing stage-0 gitlink from parent HEAD.
    // Removing a newly added gitlink would invalidate ownership and is
    // intentionally a separate desktop operation.
    let target = if unstage {
        committed.ok_or_else(denied)?
    } else {
        head
    };
    if previous == target {
        return Err(denied());
    }
    // Keep all other entries exactly as reviewed; only change the gitlink OID.
    entry.id = target;
    index.add(&entry).map_err(|_| denied())?;
    let candidate_semantic = index_fingerprint(&index);
    let modules = owner.join(".gitmodules");
    checked_file(&modules, 1024 * 1024)?;
    let mapping = std::fs::read(&modules).map_err(|_| denied())?;
    let plan = Plan {
        receipt: json!({"parentRoot":observed.info["metadataOwner"],"relativePath":relative,
            "parentBranch":branch,"parentHeadOid":parent_oid.to_string(),"parentHeadGitlinkOid":committed.map(|id|id.to_string()),
            "previousGitlinkOid":previous.to_string(),"newGitlinkOid":target.to_string()}),
        parent_sha: hex::encode(Sha256::digest(&original)),
        original_semantic,
        candidate_semantic,
        parent_config: configuration(parent, false)?,
        module_config: configuration(&observed.repo, false)?,
        mapping_sha: hex::encode(Sha256::digest(mapping)),
        child_index_sha: index_digest(root, &observed.repo)?,
    };
    Ok(Candidate {
        plan,
        original,
        entry,
    })
}

pub(in super::super::super) fn unstage_info(
    root: &WorkspaceNestedGitRoot,
    observed: &inspection::Inspection,
) -> HostResult<Value> {
    let candidate = prepare(root, observed, &open_parent(root)?, true)?;
    Ok(
        json!({"parentHeadOid":candidate.plan.receipt["parentHeadOid"],
        "parentHeadGitlinkOid":candidate.plan.receipt["parentHeadGitlinkOid"]}),
    )
}

fn serialize(git: &Path, candidate: &Candidate) -> HostResult<Vec<u8>> {
    let temp = tempfile::tempdir_in(git).map_err(|_| denied())?;
    let path = temp.path().join("index");
    std::fs::write(&path, &candidate.original).map_err(|_| denied())?;
    let mut copy = Index::open(&path).map_err(|_| denied())?;
    if index_fingerprint(&copy) != candidate.plan.original_semantic {
        return Err(denied());
    }
    copy.add(&candidate.entry).map_err(|_| denied())?;
    if index_fingerprint(&copy) != candidate.plan.candidate_semantic {
        return Err(denied());
    }
    copy.write().map_err(|_| denied())?;
    let check = Index::open(&path).map_err(|_| denied())?;
    if index_fingerprint(&check) != candidate.plan.candidate_semantic {
        return Err(denied());
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .map_err(|_| denied())?
        .take(MAX_INDEX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| denied())?;
    if bytes.len() as u64 > MAX_INDEX_BYTES {
        return Err(denied());
    }
    Ok(bytes)
}

pub(in super::super) async fn handle(
    owner: u64,
    store: &RuntimeStore,
    operation: MobileWorkspaceFileOperation,
    payload: &Value,
) -> HostResult<Value> {
    if payload["action"] == "checkoutRecorded" {
        return checkout::handle(owner, store, operation, payload).await;
    }
    use MobileWorkspaceFileOperation::*;
    let applying = operation == WorkspaceGitScopeGitlinkApply;
    let mut keys = vec![
        "workspaceId",
        "gitRoot",
        "inspectionToken",
        "expectedBranch",
        "expectedHeadOid",
        "expectedGitlinkOid",
    ];
    let unstage = payload.get("action").is_some();
    if unstage {
        if payload["action"] != "unstage" {
            return Err(denied());
        }
        keys.extend([
            "action",
            "expectedParentHeadOid",
            "expectedParentHeadGitlinkOid",
        ]);
    }
    if applying {
        keys.extend(["expectedToken", "confirmed"]);
    }
    if !matches!(
        operation,
        WorkspaceGitScopeGitlinkReview | WorkspaceGitScopeGitlinkApply
    ) || !keys_exact(payload, &keys)
        || (applying && payload["confirmed"] != true)
    {
        return Err(denied());
    }
    let workspace = workspace_for_mobile_file_request(store, payload).await?;
    if workspace.status != WorkspaceStatus::Active || workspace.archived_at.is_some() {
        return Err(denied());
    }
    let relative = require_string_key(payload, "gitRoot")?;
    if !portable_path(&relative) {
        return Err(denied());
    }
    let roots = known_workspace_paths(store).await?;
    let store = store.clone();
    let payload = payload.clone();
    let runtime = tokio::runtime::Handle::current();
    spawn_blocking_workspace("Reviewed parent submodule gitlink", move || {
        let _guard = SCOPE_GATE.try_lock().map_err(|_| denied())?;
        let workspace_root = open_validated_mobile_workspace_root(&workspace.path, roots.clone())?;
        mobile_workspace_directory_relocate::check_registered_boundaries(
            &workspace_root,
            &roots,
            &relative,
            "",
        )?;
        let root = open_workspace_nested_git_inspection_root(&workspace_root, &relative)
            .map_err(workspace_file_error)?;
        if root.kind() != WorkspaceNestedGitKind::Submodule {
            return Err(denied());
        }
        let observed = inspection::open(&root, &workspace_root, &roots)?;
        let (branch, head) = inspection::observed_head(&root, &observed.repo)?;
        let inspect = inspection::token(&workspace, &root, &relative, &observed)?;
        if payload["inspectionToken"] != inspect
            || payload["expectedBranch"] != json!(branch)
            || payload["expectedHeadOid"] != head.to_string()
            || payload["expectedGitlinkOid"] != observed.info["gitlinkOid"]
        {
            return Err(denied());
        }
        let parent = open_parent(&root)?;
        let candidate = prepare(&root, &observed, &parent,unstage)?;
        let plan = &candidate.plan;
        if unstage&&(payload["expectedParentHeadOid"]!=plan.receipt["parentHeadOid"]||
            payload["expectedParentHeadGitlinkOid"]!=plan.receipt["parentHeadGitlinkOid"]){
            return Err(denied());
        }
        let review = token(
            owner,
            &workspace,
            &root,
            &relative,
            "parentGitlink",
            &json!([
                inspect,
                unstage,
                plan.receipt,
                plan.parent_sha,
                plan.original_semantic,
                plan.candidate_semantic,
                plan.parent_config,
                plan.module_config,
                plan.mapping_sha,
                plan.child_index_sha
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
            if inspection::observed_head(&fresh, &checked.repo)? != (branch.clone(), head) {
                return Err(denied());
            }
            Ok(checked)
        };
        let checked = || -> HostResult<inspection::Inspection> {
            let fresh = reopen()?;
            if fresh.info != observed.info
                || inspection::token(&workspace, &root, &relative, &fresh)? != inspect
            {
                return Err(denied());
            }
            Ok(fresh)
        };
        let fresh = checked()?;
        if prepare(&root, &fresh, &open_parent(&root)?,unstage)?.plan != *plan {
            return Err(denied());
        }
        let mut new_inspection = Value::Null;
        if applying {
            check_token(&payload, &review)?;
            let git = root.metadata_owner_path().join(".git");
            let lock = IndexGuard::acquire_at(&git)?;
            let _child_index_lock = IndexGuard::acquire(&root)?;
            let locked = checked()?;
            let parent = open_parent(&root)?;
            let mut parent_refs = parent.transaction().map_err(|_| denied())?;
            parent_refs.lock_ref("HEAD").map_err(|_| denied())?;
            if let Some(name) = plan.receipt["parentBranch"].as_str() {
                parent_refs
                    .lock_ref(&format!("refs/heads/{name}"))
                    .map_err(|_| denied())?;
            }
            let mut child_refs = locked.repo.transaction().map_err(|_| denied())?;
            child_refs.lock_ref("HEAD").map_err(|_| denied())?;
            if let Some(name) = &branch {
                child_refs
                    .lock_ref(&format!("refs/heads/{name}"))
                    .map_err(|_| denied())?;
            }
            let fresh = checked()?;
            let parent = open_parent(&root)?;
            let current = prepare(&root, &fresh, &parent,unstage)?;
            if current.plan != *plan {
                return Err(denied());
            }
            let bytes = serialize(&git, &current)?;
            if prepare(&root, &checked()?, &open_parent(&root)?,unstage)?.plan != *plan {
                return Err(denied());
            }
            lock.publish(&git.join("index"), &bytes)?;
            let after = reopen()?;
            let parent = open_parent(&root)?;
            let index = normal_index(&parent)?;
            if after.info["gitlinkOid"] != plan.receipt["newGitlinkOid"]
                || after.info["metadataOwner"] != observed.info["metadataOwner"]
                || index_bytes_at(&git, &parent)? != bytes
                || index_fingerprint(&index) != plan.candidate_semantic
                || index_digest(&root, &after.repo)? != plan.child_index_sha
                || parent_head(&parent, &git)?.1.to_string() != plan.receipt["parentHeadOid"]
            {
                return Err(state("Parent gitlink staging result unconfirmed; refresh."));
            }
            new_inspection = json!(inspection::token(&workspace, &root, &relative, &after)?);
            drop(child_refs);
            drop(parent_refs);
        }
        let mut receipt=json!({"workspaceId":workspace.id,"gitRoot":relative,"inspectionToken":inspect,
            "expectedBranch":branch,"expectedHeadOid":head.to_string(),
            "expectedGitlinkOid":payload["expectedGitlinkOid"],
            "reviewToken":review,"applied":applying,"plan":plan.receipt,
            "newInspectionToken":new_inspection});
        if unstage {
            for key in ["action","expectedParentHeadOid","expectedParentHeadGitlinkOid"] {
                receipt[key]=payload[key].clone();
            }
        }
        Ok(receipt)
    })
    .await
}
