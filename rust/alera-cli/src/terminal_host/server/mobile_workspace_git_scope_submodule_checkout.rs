//! Restore a verified initialized submodule to its parent's recorded index
//! gitlink without fetching, advancing branches, or touching the parent index.
use super::*;
use std::collections::BTreeSet;

fn denied() -> HostError {
    state("Submodule checkout changed or is unsafe. Refresh and review again.")
}

fn retained_ref(
    root: &WorkspaceNestedGitRoot,
    repo: &Repository,
    branch: Option<&str>,
    head: Oid,
    target: Oid,
) -> HostResult<Option<(String, String)>> {
    if let Some(branch) = branch {
        branches::metadata_branch(&root.common_path(), branch)?;
        return Ok(Some((format!("refs/heads/{branch}"), head.to_string())));
    }
    if repo
        .graph_descendant_of(target, head)
        .map_err(|_| denied())?
    {
        return Ok(None);
    }
    // A detached commit that would otherwise become unreachable must first
    // be saved to a local branch or tag. Pin and lock a retaining direct ref.
    for (i, row) in repo.references().map_err(|_| denied())?.enumerate() {
        if i >= 8192 {
            return Err(denied());
        }
        let row = row.map_err(|_| denied())?;
        let name = row.name().map_err(|_| denied())?;
        if row.symbolic_target().map_err(|_| denied())?.is_some() {
            continue;
        }
        let Some(oid) = row.target() else {
            continue;
        };
        let commit = if let Some(branch) = name.strip_prefix("refs/heads/") {
            branches::metadata_branch(&root.common_path(), branch)?;
            repo.find_commit(oid).map_err(|_| denied())?.id()
        } else if let Some(tag) = name.strip_prefix("refs/tags/") {
            branches::branch_name(tag)?;
            branches::metadata_path(&root.common_path(), name)?;
            branches::metadata_path(&root.common_path(), &format!("logs/{name}"))?;
            row.peel_to_commit().map_err(|_| denied())?.id()
        } else {
            continue;
        };
        if commit == head
            || repo
                .graph_descendant_of(commit, head)
                .map_err(|_| denied())?
        {
            return Ok(Some((name.to_owned(), oid.to_string())));
        }
    }
    Err(state(
        "Save the detached submodule commit to a local branch or tag before checkout.",
    ))
}

pub(in super::super::super::super) fn eligible(
    root: &WorkspaceNestedGitRoot,
    observed: &inspection::Inspection,
) -> HostResult<()> {
    if root.kind() != WorkspaceNestedGitKind::Submodule {
        return Err(denied());
    }
    let repo = &observed.repo;
    let (branch, head) = inspection::observed_head(root, repo)?;
    let target = history::oid(observed.info["gitlinkOid"].as_str().ok_or_else(denied)?)?;
    if target == head {
        return Err(denied());
    }
    index_eligible(root, repo)?;
    branches::clean_checkout(repo)?;
    repo.find_commit(target).map_err(|_| {
        state("The recorded submodule commit is not available locally. Fetch it on desktop.")
    })?;
    retained_ref(root, repo, branch.as_deref(), head, target)?;
    Ok(())
}

#[derive(Debug, PartialEq, Eq)]
struct Plan {
    receipt: Value,
    parent_sha: String,
    child_sha: String,
    parent_config: String,
    child_config: String,
    mapping_sha: String,
    working: Value,
    retained: Option<(String, String)>,
}

fn parent_state(
    root: &WorkspaceNestedGitRoot,
    parent: &Repository,
) -> HostResult<(String, String, String)> {
    let owner = root.metadata_owner_path();
    let git = owner.join(".git");
    let modules = owner.join(".gitmodules");
    checked_file(&modules, 1024 * 1024)?;
    Ok((
        hex::encode(Sha256::digest(index_bytes_at(&git, parent)?)),
        configuration(parent, false)?,
        hex::encode(Sha256::digest(
            std::fs::read(modules).map_err(|_| denied())?,
        )),
    ))
}

fn prepare(
    root: &WorkspaceNestedGitRoot,
    observed: &inspection::Inspection,
    parent: &Repository,
    boundary: &impl Fn(&str) -> HostResult<()>,
) -> HostResult<Plan> {
    eligible(root, observed)?;
    let repo = &observed.repo;
    let (branch, head) = inspection::observed_head(root, repo)?;
    let target = history::oid(observed.info["gitlinkOid"].as_str().ok_or_else(denied)?)?;
    let old = repo
        .find_commit(head)
        .map_err(|_| denied())?
        .tree()
        .map_err(|_| denied())?;
    let commit = repo.find_commit(target).map_err(|_| denied())?;
    let new = commit.tree().map_err(|_| denied())?;
    let changes = integrate::changed_paths(root, repo, &old, &new, boundary)?;
    let mut paths = BTreeSet::new();
    for row in changes.as_array().ok_or_else(denied)? {
        let path = row["path"].as_str().ok_or_else(denied)?;
        paths.insert(path.to_owned());
        // In particular, never overwrite ignored files on a newly added path.
        if row["status"] == "added"
            && root
                .validate_regular_path(path)
                .map_err(workspace_file_error)?
        {
            return Err(state(
                "An existing ignored or untracked file would be overwritten.",
            ));
        }
    }
    branches::checkout_preflight(root, repo, &commit, boundary)?;
    let owner = root.metadata_owner_path();
    let (parent_branch, parent_oid) = parent_head(parent, &owner.join(".git"))?;
    let (parent_sha, parent_config, mapping_sha) = parent_state(root, parent)?;
    let retained = retained_ref(root, repo, branch.as_deref(), head, target)?;
    Ok(Plan {
        receipt: json!({"parentRoot":observed.info["metadataOwner"],
            "parentBranch":parent_branch,"parentHeadOid":parent_oid.to_string(),
            "previousHeadOid":head.to_string(),"targetOid":target.to_string(),
            "targetTreeOid":new.id().to_string(),"detached":true,
            "retainedRef":retained.as_ref().map(|row|row.0.as_str()),
            "retainedOid":retained.as_ref().map(|row|row.1.as_str()),"changes":changes}),
        parent_sha,
        child_sha: index_digest(root, repo)?,
        parent_config,
        child_config: configuration(repo, false)?,
        mapping_sha,
        working: integrate::working_fingerprint(root, &paths)?,
        retained,
    })
}

pub(in super::super) fn serialize_index(
    root: &WorkspaceNestedGitRoot,
    repo: &Repository,
    tree: &git2::Tree<'_>,
) -> HostResult<Vec<u8>> {
    let temp = tempfile::tempdir_in(root.git_path()).map_err(|_| denied())?;
    let path = temp.path().join("index");
    std::fs::write(&path, index_bytes(root, repo)?).map_err(|_| denied())?;
    let mut copy = Index::open(&path).map_err(|_| denied())?;
    copy.read_tree(tree).map_err(|_| denied())?;
    if copy.has_conflicts()
        || copy
            .iter()
            .any(|entry| !matches!(entry.mode, 0o100644 | 0o100755))
        || copy.write_tree_to(repo).map_err(|_| denied())? != tree.id()
    {
        return Err(denied());
    }
    copy.write().map_err(|_| denied())?;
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

pub(super) async fn handle(
    owner: u64,
    store: &RuntimeStore,
    operation: MobileWorkspaceFileOperation,
    payload: &Value,
) -> HostResult<Value> {
    use MobileWorkspaceFileOperation::*;
    let applying = operation == WorkspaceGitScopeGitlinkApply;
    let mut keys = vec![
        "workspaceId",
        "gitRoot",
        "inspectionToken",
        "expectedBranch",
        "expectedHeadOid",
        "expectedGitlinkOid",
        "action",
    ];
    if applying {
        keys.extend(["expectedToken", "confirmed"]);
    }
    if !matches!(
        operation,
        WorkspaceGitScopeGitlinkReview | WorkspaceGitScopeGitlinkApply
    ) || !keys_exact(payload, &keys)
        || payload["action"] != "checkoutRecorded"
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
    spawn_blocking_workspace("Reviewed recorded submodule checkout",move||{
        let _guard=SCOPE_GATE.try_lock().map_err(|_|denied())?;
        let workspace_root=open_validated_mobile_workspace_root(&workspace.path,roots.clone())?;
        mobile_workspace_directory_relocate::check_registered_boundaries(&workspace_root,&roots,&relative,"")?;
        let root=open_workspace_nested_git_inspection_root(&workspace_root,&relative).map_err(workspace_file_error)?;
        if root.kind()!=WorkspaceNestedGitKind::Submodule{return Err(denied());}
        let observed=inspection::open(&root,&workspace_root,&roots)?;
        let (branch,head)=inspection::observed_head(&root,&observed.repo)?;
        let inspect=inspection::token(&workspace,&root,&relative,&observed)?;
        if payload["inspectionToken"]!=inspect||payload["expectedBranch"]!=json!(branch)||
            payload["expectedHeadOid"]!=head.to_string()||payload["expectedGitlinkOid"]!=observed.info["gitlinkOid"]{
            return Err(denied());
        }
        let boundary=|path:&str|mobile_workspace_directory_relocate::check_registered_boundaries(
            &workspace_root,&roots,&format!("{relative}/{path}"),"");
        let plan=prepare(&root,&observed,&open_parent(&root)?,&boundary)?;
        let review=token(owner,&workspace,&root,&relative,"submoduleCheckout",&json!([
            inspect,plan.receipt,plan.parent_sha,plan.child_sha,plan.parent_config,plan.child_config,plan.mapping_sha,plan.working,plan.retained]))?;
        let reopen=||->HostResult<inspection::Inspection>{
            let current=runtime.block_on(store.find_workspace(&workspace.id)).map_err(|_|denied())?.ok_or_else(denied)?;
            if current.instance_id!=workspace.instance_id||current.path!=workspace.path||current.project_id!=workspace.project_id||
                current.status!=WorkspaceStatus::Active||current.archived_at.is_some(){return Err(denied());}
            let current_roots=runtime.block_on(known_workspace_paths(&store))?;
            if current_roots.len()!=roots.len()||current_roots.iter().any(|path|!roots.contains(path)){return Err(denied());}
            let current_workspace=open_validated_mobile_workspace_root(&current.path,current_roots.clone())?;
            mobile_workspace_directory_relocate::check_registered_boundaries(&current_workspace,&current_roots,&relative,"")?;
            let fresh=open_workspace_nested_git_inspection_root(&current_workspace,&relative).map_err(workspace_file_error)?;
            if !root.same_identity(&fresh).map_err(workspace_file_error)?{return Err(denied());}
            let fresh=inspection::open(&fresh,&current_workspace,&current_roots)?;
            if fresh.info!=observed.info{return Err(denied());}
            Ok(fresh)
        };
        let parent_unchanged=||->HostResult<Repository>{
            let parent=open_parent(&root)?;
            let (sha,config,mapping)=parent_state(&root,&parent)?;
            let (name,oid)=parent_head(&parent,&root.metadata_owner_path().join(".git"))?;
            if sha!=plan.parent_sha||config!=plan.parent_config||mapping!=plan.mapping_sha||
                json!(name)!=plan.receipt["parentBranch"]||oid.to_string()!=plan.receipt["parentHeadOid"]{return Err(denied());}
            Ok(parent)
        };
        let checked=||->HostResult<inspection::Inspection>{
            let fresh=reopen()?;
            if inspection::observed_head(&root,&fresh.repo)?!=(branch.clone(),head)||
                inspection::token(&workspace,&root,&relative,&fresh)?!=inspect{return Err(denied());}
            Ok(fresh)
        };
        if prepare(&root,&checked()?,&parent_unchanged()?,&boundary)?!=plan{return Err(denied());}
        let mut new_inspection=Value::Null;
        if applying{
            check_token(&payload,&review)?;
            // Hold the parent index and refs unchanged throughout. Hold the
            // child's index lock ourselves and publish a private candidate
            // only after the safe checkout has written working files.
            let _parent_lock=IndexGuard::acquire_at(&root.metadata_owner_path().join(".git"))?;
            let child_lock=IndexGuard::acquire(&root)?;
            let parent=parent_unchanged()?;
            let mut parent_refs=parent.transaction().map_err(|_|denied())?;
            parent_refs.lock_ref("HEAD").map_err(|_|denied())?;
            if let Some(name)=plan.receipt["parentBranch"].as_str(){
                parent_refs.lock_ref(&format!("refs/heads/{name}")).map_err(|_|denied())?;
            }
            let locked=checked()?;
            let mut refs=locked.repo.transaction().map_err(|_|denied())?;
            refs.lock_ref("HEAD").map_err(|_|denied())?;
            if let Some((name,_))=&plan.retained{refs.lock_ref(name).map_err(|_|denied())?;}
            let fresh=checked()?;
            if prepare(&root,&fresh,&parent_unchanged()?,&boundary)?!=plan{return Err(denied());}
            let target=history::oid(plan.receipt["targetOid"].as_str().ok_or_else(denied)?)?;
            let commit=fresh.repo.find_commit(target).map_err(|_|denied())?;
            let tree=commit.tree().map_err(|_|denied())?;
            if tree.id().to_string()!=plan.receipt["targetTreeOid"]{return Err(denied());}
            let bytes=serialize_index(&root,&fresh.repo,&tree)?;
            if prepare(&root,&checked()?,&parent_unchanged()?,&boundary)?!=plan{return Err(denied());}
            let mut options=git2::build::CheckoutBuilder::new();
            options.safe().overwrite_ignored(false).update_index(false);
            fresh.repo.checkout_tree(commit.as_object(),Some(&mut options)).map_err(|_|state("Submodule checkout result unconfirmed. Refresh."))?;
            let after_work=checked()?;
            parent_unchanged()?;
            if index_digest(&root,&after_work.repo)?!=plan.child_sha||
                configuration(&after_work.repo,false)?!=plan.child_config{return Err(denied());}
            child_lock.publish(&root.git_path().join("index"),&bytes)?;
            let after_index=checked()?;
            let mut index=normal_index(&after_index.repo)?;
            if index.write_tree_to(&after_index.repo).map_err(|_|denied())?!=tree.id()||
                index_bytes(&root,&after_index.repo)?!=bytes{return Err(denied());}
            integrate::worktree_matches_index(&after_index.repo)?;
            if let Some((name,oid))=&plan.retained{
                if after_index.repo.find_reference(name).map_err(|_|denied())?.target().map(|id|id.to_string()).as_ref()!=Some(oid){return Err(denied());}
            }
            // Update only the per-checkout HEAD, not a local branch.
            refs.set_target("HEAD",target,None,"alera: checkout recorded submodule commit").map_err(|_|denied())?;
            refs.commit().map_err(|_|denied())?;
            let after=reopen()?;
            parent_unchanged()?;
            if inspection::observed_head(&root,&after.repo)?!=(None,target)||
                head_text(&root.git_path())?!=target.to_string()||
                after.repo.state()!=git2::RepositoryState::Clean||
                index_bytes(&root,&after.repo)?!=bytes{return Err(denied());}
            branches::clean_checkout(&after.repo)?;
            if let Some((name,oid))=&plan.retained{
                if after.repo.find_reference(name).map_err(|_|denied())?.target().map(|id|id.to_string()).as_ref()!=Some(oid){return Err(denied());}
            }
            new_inspection=json!(inspection::token(&workspace,&root,&relative,&after)?);
            drop(parent_refs);
        }
        Ok(json!({"workspaceId":workspace.id,"gitRoot":relative,"inspectionToken":inspect,
            "expectedBranch":branch,"expectedHeadOid":head.to_string(),"expectedGitlinkOid":payload["expectedGitlinkOid"],
            "action":"checkoutRecorded","reviewToken":review,"applied":applying,
            "plan":plan.receipt,"newInspectionToken":new_inspection}))
    }).await
}
