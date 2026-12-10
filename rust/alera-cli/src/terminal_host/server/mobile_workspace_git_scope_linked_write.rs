//! Reviewed linked-checkout commit. Index and working files are never written.
use super::*;
use std::{
    io::{Read, Write},
    path::PathBuf,
};
const MAX_INDEX_BYTES: u64 = 32 * 1024 * 1024;
#[path = "mobile_workspace_git_scope_gitlink.rs"]
pub(in super::super) mod gitlink;
#[path = "mobile_workspace_git_scope_linked_checkout.rs"]
pub(in super::super) mod branch_checkout;
#[path = "mobile_workspace_git_scope_linked_branch_edit.rs"]
pub(in super::super) mod branch_edit;
fn unavailable() -> HostError {
    state(
        "Linked commits require an exclusively checked-out local branch and ordinary index. Refresh or use desktop.",
    )
}
fn checked_file(path: &Path, limit: u64) -> HostResult<()> {
    let meta = std::fs::symlink_metadata(path).map_err(|_| unavailable())?;
    if !meta.is_file()
        || meta.file_type().is_symlink()
        || meta.len() > limit
        || dunce::canonicalize(path).ok().as_deref() != Some(path)
    {
        return Err(unavailable());
    }
    Ok(())
}
fn head_text(dir: &Path) -> HostResult<String> {
    let path = dir.join("HEAD");
    checked_file(&path, 4096)?;
    let raw = std::fs::read_to_string(path).map_err(|_| unavailable())?;
    let head = raw.trim_end_matches(['\r', '\n']);
    if let Some(branch) = head.strip_prefix("ref: refs/heads/") {
        branches::branch_name(branch)?;
    } else if !checked_oid(head) {
        return Err(unavailable());
    }
    Ok(head.to_owned())
}
fn index_bytes(root: &WorkspaceNestedGitRoot, repo: &Repository) -> HostResult<Vec<u8>> {
    index_bytes_at(&root.git_path(), repo)
}
fn index_bytes_at(git: &Path, repo: &Repository) -> HostResult<Vec<u8>> {
    let path = git.join("index");
    checked_file(&path, MAX_INDEX_BYTES)?;
    if repo
        .index()
        .map_err(|_| unavailable())?
        .path()
        .and_then(|p| dunce::canonicalize(p).ok())
        .as_ref()
        != Some(&path)
    {
        return Err(unavailable());
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .map_err(|_| unavailable())?
        .take(MAX_INDEX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| unavailable())?;
    if bytes.len() < 12 || bytes.len() as u64 > MAX_INDEX_BYTES || &bytes[..4] != b"DIRC" {
        return Err(unavailable());
    }
    Ok(bytes)
}
fn normal_index(repo: &Repository) -> HostResult<Index> {
    let mut index = repo.index().map_err(|_| unavailable())?;
    index.read(true).map_err(|_| unavailable())?;
    if index.has_conflicts()
        || index.iter().any(|entry| {
            (entry.flags & 0xb000) != 0
                || (entry.flags_extended & 0x6000) != 0
                || !matches!(entry.mode, 0o100644 | 0o100755 | 0o120000 | 0o160000)
        })
    {
        return Err(unavailable());
    }
    Ok(index)
}
fn index_digest(root: &WorkspaceNestedGitRoot, repo: &Repository) -> HostResult<String> {
    Ok(hex::encode(Sha256::digest(index_bytes(root, repo)?)))
}
fn configuration(repo: &Repository, commit: bool) -> HostResult<String> {
    let config = repo.config().map_err(|_| unavailable())?;
    for key in [
        "core.splitIndex",
        "core.sparseCheckout",
        "index.sparse",
        "commit.gpgsign",
    ] {
        if key == "commit.gpgsign" && !commit {
            continue;
        }
        match config.get_bool(key) {
            Ok(true) => {
                return Err(state(
                    "Split/sparse indexes or signed commits require desktop Git.",
                ));
            }
            Ok(false) => {}
            Err(e) if e.code() == git2::ErrorCode::NotFound => {}
            Err(_) => return Err(unavailable()),
        }
    }
    stash::config_hash(repo)
}
pub(in super::super) fn index_eligible(
    root: &WorkspaceNestedGitRoot,
    repo: &Repository,
) -> HostResult<()> {
    if repo.state() != git2::RepositoryState::Clean {
        return Err(unavailable());
    }
    let (branch, head) = inspection::observed_head(root, repo)?;
    let expected = if let Some(branch) = branch {
        let reference = format!("refs/heads/{branch}");
        let actual = repo.find_reference(&reference).map_err(|_| unavailable())?;
        if actual
            .symbolic_target()
            .map_err(|_| unavailable())?
            .is_some()
            || actual.target() != Some(head)
        {
            return Err(unavailable());
        }
        format!("ref: {reference}")
    } else {
        head.to_string()
    };
    if head_text(&root.git_path())? != expected {
        return Err(unavailable());
    }
    normal_index(repo)?;
    index_digest(root, repo)?;
    configuration(repo, false)?;
    Ok(())
}
pub(in super::super) fn eligible(
    root: &WorkspaceNestedGitRoot,
    repo: &Repository,
) -> HostResult<()> {
    let (branch, head) = head_identity(repo)?;
    let git = root.git_path();
    let common = root.common_path();
    let reference = format!("refs/heads/{branch}");
    let expected = format!("ref: {reference}");
    branches::metadata_branch(&common, &branch)?;
    branches::metadata_path(&git, "logs/HEAD")?;
    let actual = repo.find_reference(&reference).map_err(|_| unavailable())?;
    if actual
        .symbolic_target()
        .map_err(|_| unavailable())?
        .is_some()
        || actual.target().map(|id| id.to_string()).as_deref() != Some(head.as_str())
        || head_text(&git)? != expected
        || (common != git && head_text(&common)? == expected)
    {
        return Err(unavailable());
    }
    // Forced duplicate checkouts must not advance the shared branch.
    branches::metadata_path(&common, "worktrees")?;
    match std::fs::read_dir(common.join("worktrees")) {
        Ok(entries) => {
            for (i, entry) in entries.enumerate() {
                if i >= 256 {
                    return Err(unavailable());
                }
                let path = entry.map_err(|_| unavailable())?.path();
                let meta = std::fs::symlink_metadata(&path).map_err(|_| unavailable())?;
                if !meta.is_dir()
                    || meta.file_type().is_symlink()
                    || dunce::canonicalize(&path).ok().as_ref() != Some(&path)
                {
                    return Err(unavailable());
                }
                if path != git && head_text(&path)? == expected {
                    return Err(unavailable());
                }
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => return Err(unavailable()),
    }
    index_eligible(root, repo)?;
    configuration(repo, true)?;
    Ok(())
}
struct IndexGuard {
    path: PathBuf,
    file: Option<std::fs::File>,
    published: bool,
}
impl IndexGuard {
    fn acquire(root: &WorkspaceNestedGitRoot) -> HostResult<Self> {
        Self::acquire_at(&root.git_path())
    }
    fn acquire_at(git: &Path) -> HostResult<Self> {
        let path = git.join("index.lock");
        let file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|_| state("Selected Git index is busy; refresh before retrying."))?;
        Ok(Self {
            path,
            file: Some(file),
            published: false,
        })
    }
    fn publish(mut self, index: &Path, bytes: &[u8]) -> HostResult<()> {
        let file = self.file.as_mut().ok_or_else(unavailable)?;
        file.write_all(bytes)
            .and_then(|_| file.sync_all())
            .map_err(|_| unavailable())?;
        drop(self.file.take());
        std::fs::rename(&self.path, index)
            .map_err(|_| state("Selected Git index replacement failed; refresh."))?;
        self.published = true;
        Ok(())
    }
}
impl Drop for IndexGuard {
    fn drop(&mut self) {
        drop(self.file.take());
        if !self.published {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}
#[derive(PartialEq, Eq)]
struct Plan {
    preview: GitStagedCommitSnapshot,
    index_sha: String,
    config: String,
}
fn prepare(
    root: &WorkspaceNestedGitRoot,
    repo: &Repository,
    boundary: &impl Fn(&str) -> HostResult<()>,
) -> HostResult<Plan> {
    eligible(root, repo)?;
    let index_sha = index_digest(root, repo)?;
    let config = configuration(repo, true)?;
    let preview = snapshot(root, repo)?;
    for path in &preview.paths {
        boundary(path)?;
    }
    if index_digest(root, repo)? != index_sha || configuration(repo, true)? != config {
        return Err(unavailable());
    }
    Ok(Plan {
        preview,
        index_sha,
        config,
    })
}

#[derive(PartialEq, Eq)]
struct StagePlan {
    original_sha: String,
    original_semantic: String,
    candidate_semantic: String,
    reviews: Vec<Value>,
    config: String,
}
struct StageCandidate {
    plan: StagePlan,
    index: Index,
    original_bytes: Vec<u8>,
}
fn prepare_stage_linked(
    root: &WorkspaceNestedGitRoot,
    repo: &Repository,
    paths: &[String],
    stage: bool,
    boundary: &impl Fn(&str) -> HostResult<()>,
) -> HostResult<StageCandidate> {
    index_eligible(root, repo)?;
    let config = configuration(repo, false)?;
    let original_bytes = index_bytes(root, repo)?;
    let original_sha = hex::encode(Sha256::digest(&original_bytes));
    let mut index = repo.index().map_err(|_| unavailable())?;
    index.read(true).map_err(|_| unavailable())?;
    let original_semantic = index_fingerprint(&index);
    for path in paths {
        boundary(path)?;
        let status = repo
            .status_file(Path::new(path))
            .map_err(|_| unavailable())?;
        if status.intersects(
            Status::CONFLICTED
                | Status::INDEX_RENAMED
                | Status::WT_RENAMED
                | Status::INDEX_TYPECHANGE
                | Status::WT_TYPECHANGE
                | Status::IGNORED,
        ) {
            return Err(unavailable());
        }
    }
    let reviews = source_reviews(root, repo, &index, paths, stage)?;
    for path in paths {
        apply_mobile_git_stage(root.canonical_path(), repo, &mut index, path, stage)?;
        regular_git_entries(repo, &index, path)?;
    }
    let candidate_semantic = index_fingerprint(&index);
    if candidate_semantic == original_semantic
        || index_bytes(root, repo)? != original_bytes
        || configuration(repo, false)? != config
    {
        return Err(unavailable());
    }
    Ok(StageCandidate {
        plan: StagePlan {
            original_sha,
            original_semantic,
            candidate_semantic,
            reviews,
            config,
        },
        index,
        original_bytes,
    })
}
fn serialize_stage(
    root: &WorkspaceNestedGitRoot,
    prepared: &StageCandidate,
    paths: &[String],
) -> HostResult<Vec<u8>> {
    let temp = tempfile::tempdir_in(root.git_path()).map_err(|_| unavailable())?;
    let file = temp.path().join("index");
    std::fs::write(&file, &prepared.original_bytes).map_err(|_| unavailable())?;
    let mut copy = Index::open(&file).map_err(|_| unavailable())?;
    if index_fingerprint(&copy) != prepared.plan.original_semantic {
        return Err(unavailable());
    }
    for path in paths {
        let path = Path::new(path);
        if let Some(entry) = prepared.index.get_path(path, 0) {
            copy.add(&entry).map_err(|_| unavailable())?;
        } else if copy.get_path(path, 0).is_some() {
            copy.remove_path(path).map_err(|_| unavailable())?;
        }
    }
    if index_fingerprint(&copy) != prepared.plan.candidate_semantic {
        return Err(unavailable());
    }
    copy.write().map_err(|_| unavailable())?;
    let serialized = Index::open(&file).map_err(|_| unavailable())?;
    if index_fingerprint(&serialized) != prepared.plan.candidate_semantic {
        return Err(unavailable());
    }
    let mut bytes = Vec::new();
    std::fs::File::open(file)
        .map_err(|_| unavailable())?
        .take(MAX_INDEX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| unavailable())?;
    if bytes.len() as u64 > MAX_INDEX_BYTES {
        return Err(unavailable());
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
    let mut keys = vec![
        "workspaceId",
        "gitRoot",
        "inspectionToken",
        "expectedBranch",
        "expectedHeadOid",
    ];
    match operation {
        WorkspaceGitScopeStageReview => keys.extend(["relativePaths", "stage"]),
        WorkspaceGitScopeStageApply => {
            keys.extend(["relativePaths", "stage", "expectedToken", "confirmed"])
        }
        WorkspaceGitScopeCommitPreview => {}
        WorkspaceGitScopeCommitPatch => keys.extend(["relativePath", "expectedToken"]),
        WorkspaceGitScopeCommitApply => keys.extend(["expectedToken", "message", "confirmed"]),
        _ => return Err(unavailable()),
    }
    let staging = matches!(
        operation,
        WorkspaceGitScopeStageReview | WorkspaceGitScopeStageApply
    );
    let applying = matches!(
        operation,
        WorkspaceGitScopeCommitApply | WorkspaceGitScopeStageApply
    );
    if !keys_exact(payload, &keys) || (applying && payload["confirmed"] != true) {
        return Err(unavailable());
    }
    let workspace = workspace_for_mobile_file_request(store, payload).await?;
    if workspace.status != WorkspaceStatus::Active || workspace.archived_at.is_some() {
        return Err(unavailable());
    }
    let relative = require_string_key(payload, "gitRoot")?;
    if !portable_path(&relative) {
        return Err(unavailable());
    }
    let roots = known_workspace_paths(store).await?;
    let store = store.clone();
    let payload = payload.clone();
    let runtime = tokio::runtime::Handle::current();
    spawn_blocking_workspace("Reviewed linked staged commit",move||{
        let _guard=SCOPE_GATE.try_lock().map_err(|_|unavailable())?;
        let workspace_root=open_validated_mobile_workspace_root(&workspace.path,roots.clone())?;
        mobile_workspace_directory_relocate::check_registered_boundaries(&workspace_root,&roots,&relative,"")?;
        let root=open_workspace_nested_git_inspection_root(&workspace_root,&relative).map_err(workspace_file_error)?;
        if root.kind()==WorkspaceNestedGitKind::Independent{return Err(unavailable());}
        let observed=inspection::open(&root,&workspace_root,&roots)?;
        let (branch,head)=inspection::observed_head(&root,&observed.repo)?;
        let inspect_token=inspection::token(&workspace,&root,&relative,&observed)?;
        if payload["inspectionToken"]!=inspect_token||payload["expectedBranch"]!=json!(branch)||
            payload["expectedHeadOid"]!=head.to_string(){return Err(unavailable());}
        let info=observed.info.clone();
        let boundary=|path:&str|mobile_workspace_directory_relocate::check_registered_boundaries(
            &workspace_root,&roots,&format!("{relative}/{path}"),"");
        let reopen=||->HostResult<inspection::Inspection>{
            let current=runtime.block_on(store.find_workspace(&workspace.id)).map_err(|_|unavailable())?.ok_or_else(unavailable)?;
            if current.instance_id!=workspace.instance_id||current.path!=workspace.path||current.project_id!=workspace.project_id||
                current.status!=WorkspaceStatus::Active||current.archived_at.is_some(){return Err(unavailable());}
            let current_roots=runtime.block_on(known_workspace_paths(&store))?;
            if current_roots.len()!=roots.len()||current_roots.iter().any(|p|!roots.contains(p)){return Err(unavailable());}
            let current_workspace=open_validated_mobile_workspace_root(&current.path,current_roots.clone())?;
            mobile_workspace_directory_relocate::check_registered_boundaries(&current_workspace,&current_roots,&relative,"")?;
            let fresh=open_workspace_nested_git_inspection_root(&current_workspace,&relative).map_err(workspace_file_error)?;
            if !root.same_identity(&fresh).map_err(workspace_file_error)?{return Err(unavailable());}
            let checked=inspection::open(&fresh,&current_workspace,&current_roots)?;
            if checked.info!=info{return Err(unavailable());}
            if staging{index_eligible(&fresh,&checked.repo)?;}else{eligible(&fresh,&checked.repo)?;}Ok(checked)
        };
        let checked=||->HostResult<inspection::Inspection>{
            let fresh=reopen()?;
            if inspection::token(&workspace,&root,&relative,&fresh)?!=inspect_token||
                inspection::observed_head(&root,&fresh.repo)?!=(branch.clone(),head){return Err(unavailable());}
            Ok(fresh)
        };
        if staging{
            let stage=payload["stage"].as_bool().ok_or_else(unavailable)?;
            let raw=payload["relativePaths"].as_array().filter(|rows|!rows.is_empty()&&rows.len()<=MAX_STAGE_SELECTION).ok_or_else(unavailable)?;
            let mut seen=std::collections::HashSet::new();
            let paths=raw.iter().map(|v|v.as_str().filter(|p|portable_path(p)&&seen.insert(p.to_owned()))
                .map(str::to_owned).ok_or_else(unavailable)).collect::<HostResult<Vec<_>>>()?;
            let prepared=prepare_stage_linked(&root,&observed.repo,&paths,stage,&boundary)?;
            let plan=&prepared.plan;
            let review=token(owner,&workspace,&root,&relative,"linkedIndex",&json!([
                inspect_token,branch,head.to_string(),paths,stage,plan.original_sha,plan.original_semantic,
                plan.candidate_semantic,plan.reviews,plan.config
            ]))?;
            let fresh=checked()?;
            if prepare_stage_linked(&root,&fresh.repo,&paths,stage,&boundary)?.plan!=*plan{return Err(unavailable());}
            if applying{
                check_token(&payload,&review)?;
                let lock=IndexGuard::acquire(&root)?;
                let locked=checked()?;
                let mut refs=locked.repo.transaction().map_err(|_|unavailable())?;
                refs.lock_ref("HEAD").map_err(|_|unavailable())?;
                if let Some(branch)=&branch{refs.lock_ref(&format!("refs/heads/{branch}")).map_err(|_|unavailable())?;}
                let fresh=checked()?;
                let current=prepare_stage_linked(&root,&fresh.repo,&paths,stage,&boundary)?;
                if current.plan!=*plan{return Err(unavailable());}
                let bytes=serialize_stage(&root,&current,&paths)?;
                let final_state=checked()?;
                if prepare_stage_linked(&root,&final_state.repo,&paths,stage,&boundary)?.plan!=*plan{return Err(unavailable());}
                lock.publish(&root.git_path().join("index"),&bytes)?;
                let after=checked()?;
                let mut index=after.repo.index().map_err(|_|unavailable())?;
                index.read(true).map_err(|_|unavailable())?;
                if index_bytes(&root,&after.repo)?!=bytes||index_fingerprint(&index)!=plan.candidate_semantic{
                    return Err(state("Linked staging result unconfirmed; refresh."));
                }
                drop(refs);
            }
            return Ok(json!({"workspaceId":workspace.id,"gitRoot":relative,"relativePaths":paths,
                "stage":stage,"branch":branch,"headOid":head.to_string(),"inspectionToken":inspect_token,
                "reviewToken":review,"applied":applying}));
        }
        let commit_branch=branch.as_ref().ok_or_else(unavailable)?;
        let plan=prepare(&root,&observed.repo,&boundary)?;
        let preview=&plan.preview;
        let review=token(owner,&workspace,&root,&relative,"linkedCommit",&json!([
            inspect_token,commit_json(preview),plan.index_sha,plan.config
        ]))?;
        let fresh=checked()?;
        if prepare(&root,&fresh.repo,&boundary)?!=plan{return Err(unavailable());}
        let mut result=if operation==WorkspaceGitScopeCommitPreview{commit_json(preview)}
        else{
            check_token(&payload,&review)?;
            if preview.staged_files==0{return Err(state("No staged changes."));}
            if operation==WorkspaceGitScopeCommitPatch{
                reviewed_patch(&fresh.repo,preview,&require_string_key(&payload,"relativePath")?)?
            }else{
                let message=require_string_key(&payload,"message")?;let message=message.trim();
                if message.is_empty()||message.len()>64*1024||message.contains('\0'){return Err(HostError::format("Invalid commit message."));}
                let _index_lock=IndexGuard::acquire(&root)?;
                let locked=checked()?;let repo=&locked.repo;
                let reference=format!("refs/heads/{commit_branch}");
                let mut tx=repo.transaction().map_err(|_|unavailable())?;
                tx.lock_ref("HEAD").map_err(|_|unavailable())?;
                tx.lock_ref(&reference).map_err(|_|unavailable())?;
                let verified=checked()?;
                if prepare(&root,&verified.repo,&boundary)?!=plan{return Err(unavailable());}
                let parent=repo.find_commit(head).map_err(|_|unavailable())?;
                let tree=repo.find_tree(history::oid(&preview.index_tree_oid)?).map_err(|_|unavailable())?;
                let sig=repo.signature().map_err(|_|state("Configure Git user.name and user.email before committing."))?;
                let oid=repo.commit(None,&sig,&sig,message,&tree,&[&parent]).map_err(|_|unavailable())?;
                tx.set_target(&reference,oid,Some(&sig),"commit: mobile reviewed linked staged changes").map_err(|_|unavailable())?;
                tx.commit().map_err(|_|unavailable())?;
                let after=reopen()?;
                let actual=after.repo.head().and_then(|head|head.peel_to_commit()).map_err(|_|unavailable())?;
                if inspection::observed_head(&root,&after.repo)?!=(branch.clone(),oid)||
                    actual.id()!=oid||actual.tree_id()!=tree.id()||actual.parent_count()!=1||
                    actual.parent_id(0).ok()!=Some(head)||index_digest(&root,&after.repo)?!=plan.index_sha||
                    configuration(&after.repo,true)?!=plan.config{return Err(state("Linked commit result unconfirmed; refresh."));}
                json!({"branch":branch,"parentOid":head.to_string(),"indexTreeOid":preview.index_tree_oid,"commitOid":oid.to_string(),"applied":true})
            }
        };
        if !applying{
            let final_state=checked()?;
            if prepare(&root,&final_state.repo,&boundary)?!=plan{return Err(unavailable());}
        }
        result["workspaceId"]=json!(workspace.id);result["gitRoot"]=json!(relative);
        result["inspectionToken"]=json!(inspect_token);result["reviewToken"]=json!(review);Ok(result)
    }).await
}
