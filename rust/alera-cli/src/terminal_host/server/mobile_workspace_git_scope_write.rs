//! Reviewed mutations for an explicitly selected nested Git repository.
//! No legacy root mutation is forwarded through this module.
use super::*;
use alera_core::git::{
    GitStagedCommitSnapshot, commit_reviewed_staged_in_repository,
    staged_commit_snapshot_in_repository,
};

const MAX_STAGE_SELECTION: usize = 50;
#[path = "mobile_workspace_git_scope_linked_write.rs"]
pub(super) mod linked;
const MAX_STAGE_BYTES: u64 = 128 * 1024 * 1024;

fn state(message: impl Into<String>) -> HostError {
    HostError::state(message.into())
}

fn checked_oid(raw: &str) -> bool {
    raw.len() == 40
        && raw
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn checked_token(raw: &str) -> bool {
    raw.len() == 64
        && raw
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub(super) fn index_fingerprint(index: &Index) -> String {
    let mut digest = Sha256::new();
    for entry in index.iter() {
        digest.update((entry.path.len() as u64).to_le_bytes());
        digest.update(entry.path);
        digest.update(entry.id.as_bytes());
        digest.update(entry.mode.to_le_bytes());
        // libgit2 recalculates the serialized name-length and extended
        // marker on index.write(). Compare the persistent semantic flags:
        // stage/assume-valid, intent-to-add and skip-worktree.
        digest.update((entry.flags & 0xb000).to_le_bytes());
        digest.update((entry.flags_extended & 0x6000).to_le_bytes());
    }
    hex::encode(digest.finalize())
}
pub(super) fn head_identity(repo: &Repository) -> HostResult<(String, String)> {
    if repo.state() != git2::RepositoryState::Clean {
        return Err(state("Finish the current Git operation first."));
    }
    let head = repo
        .head()
        .map_err(|_| state("Nested Git writes require an existing local branch."))?;
    if !head.is_branch() {
        return Err(state("Nested Git writes require an existing local branch."));
    }
    let branch = head
        .shorthand()
        .map_err(|_| state("Invalid branch."))?
        .to_owned();
    let oid = head
        .peel_to_commit()
        .map_err(|_| state("Invalid HEAD."))?
        .id()
        .to_string();
    if branch.is_empty() || branch.len() > 1024 || branch.chars().any(char::is_control) {
        return Err(state("Unsupported branch name."));
    }
    Ok((branch, oid))
}
fn regular_mode(mode: u32) -> bool {
    matches!(mode, 0o100644 | 0o100755)
}
pub(super) fn regular_git_entries(repo: &Repository, index: &Index, path: &str) -> HostResult<()> {
    if let Some(entry) = index.get_path(Path::new(path), 0) {
        if !regular_mode(entry.mode) {
            return Err(state(
                "Symlink, submodule or special index entries require desktop review.",
            ));
        }
    }
    let tree = repo
        .head()
        .and_then(|head| head.peel_to_tree())
        .map_err(|_| state("HEAD tree unavailable."))?;
    match tree.get_path(Path::new(path)) {
        Ok(entry) if !regular_mode(entry.filemode() as u32) => {
            return Err(state(
                "Symlink, submodule or special HEAD entries require desktop review.",
            ));
        }
        Ok(_) => {}
        Err(e) if e.code() == git2::ErrorCode::NotFound => {}
        Err(_) => return Err(state("HEAD path unavailable.")),
    }
    Ok(())
}

struct PreparedStage {
    index: Index,
    original: String,
    branch: String,
    head: String,
    candidate: String,
    file_reviews: Vec<Value>,
}

fn source_reviews(
    root: &WorkspaceNestedGitRoot,
    repo: &Repository,
    index: &Index,
    paths: &[String],
    stage: bool,
) -> HostResult<Vec<Value>> {
    let mut reviews = Vec::new();
    let mut total = 0u64;
    for path in paths {
        if !portable_path(path) {
            return Err(HostError::format("Invalid nested Git path."));
        }
        regular_git_entries(repo, index, path)?;
        let exists = root
            .validate_regular_path(path)
            .map_err(workspace_file_error)?;
        let status = repo
            .status_file(Path::new(path))
            .map_err(|_| state("Selected Git file changed."))?;
        let source = if stage && exists {
            let review = root
                .review_regular_source(path)
                .map_err(workspace_file_error)?;
            total = total
                .checked_add(review.size_bytes)
                .ok_or_else(|| state("Stage selection too large."))?;
            if total > MAX_STAGE_BYTES {
                return Err(state("Stage selection exceeds 128 MiB."));
            }
            json!([
                review.sha256,
                review.size_bytes,
                review.identity_hash,
                format!("{:?}", review.modified)
            ])
        } else {
            Value::Null
        };
        reviews.push(json!([path, status.bits(), exists, source]));
    }
    Ok(reviews)
}

fn prepare_stage(
    root: &WorkspaceNestedGitRoot,
    repo: &Repository,
    paths: &[String],
    stage: bool,
) -> HostResult<PreparedStage> {
    let (branch, head) = head_identity(repo)?;
    let mut index = repo.index().map_err(|_| state("Git index unavailable."))?;
    index
        .read(true)
        .map_err(|_| state("Git index unavailable."))?;
    if index.has_conflicts() {
        return Err(state("Resolve Git index conflicts on desktop first."));
    }
    let original = index_fingerprint(&index);
    let reviews = source_reviews(root, repo, &index, paths, stage)?;
    for path in paths {
        apply_mobile_git_stage(root.canonical_path(), repo, &mut index, path, stage)?;
        regular_git_entries(repo, &index, path)?;
    }
    let candidate = index_fingerprint(&index);
    if candidate == original {
        return Err(state("Selected Git index entries did not change."));
    }
    // The review builds an in-memory index; libgit2 may write content-addressed
    // blobs but no on-disk index/ref is advanced until an exact confirmation.
    let fresh = verify_repository(root)?;
    let mut current = fresh.index().map_err(|_| state("Git index unavailable."))?;
    current
        .read(true)
        .map_err(|_| state("Git index unavailable."))?;
    if index_fingerprint(&current) != original
        || head_identity(&fresh)? != (branch.clone(), head.clone())
        || source_reviews(root, &fresh, &current, paths, stage)? != reviews
    {
        return Err(state("Git files, HEAD or index changed; review again."));
    }
    Ok(PreparedStage {
        index,
        original,
        branch,
        head,
        candidate,
        file_reviews: reviews,
    })
}

pub(super) fn token(
    owner: u64,
    workspace: &Workspace,
    root: &WorkspaceNestedGitRoot,
    git_root: &str,
    kind: &str,
    review: &Value,
) -> HostResult<String> {
    let identity = root.identity_fingerprint().map_err(workspace_file_error)?;
    let data = json!([
        owner,
        workspace.id,
        workspace.instance_id,
        workspace.path,
        root.canonical_path().to_string_lossy(),
        identity,
        git_root,
        kind,
        review
    ]);
    Ok(hex::encode(Sha256::digest(data.to_string().as_bytes())))
}
pub(super) fn keys_exact(payload: &Value, keys: &[&str]) -> bool {
    payload.as_object().is_some_and(|object| {
        object.len() == keys.len() && object.keys().all(|key| keys.contains(&key.as_str()))
    })
}
pub(super) fn check_token(payload: &Value, expected: &str) -> HostResult<()> {
    let got = require_string_key(payload, "expectedToken")?;
    if !checked_token(&got) || got != expected {
        return Err(state("Nested Git review changed; review again."));
    }
    Ok(())
}
pub(super) fn ensure_same_root(
    workspace_root: &WorkspaceFileRoot,
    root: &WorkspaceNestedGitRoot,
    git_root: &str,
) -> HostResult<Repository> {
    let fresh =
        open_workspace_nested_git_root(workspace_root, git_root).map_err(workspace_file_error)?;
    if !root.same_identity(&fresh).map_err(workspace_file_error)? {
        return Err(state("Nested Git root changed; review again."));
    }
    verify_repository(&fresh)
}

fn snapshot(
    root: &WorkspaceNestedGitRoot,
    repo: &Repository,
) -> HostResult<GitStagedCommitSnapshot> {
    let preview = staged_commit_snapshot_in_repository(repo).map_err(|e| state(e.to_string()))?;
    if preview.staged_files > MAX_MOBILE_GIT_STATUS_ITEMS
        || preview.paths.len() != preview.staged_files
    {
        return Err(state(
            "Review at most 200 staged paths; use desktop for larger commits.",
        ));
    }
    let index = repo.index().map_err(|_| state("Git index unavailable."))?;
    let mut seen = std::collections::HashSet::new();
    for path in &preview.paths {
        if !portable_path(path) || !seen.insert(path) {
            return Err(state("Staged paths need desktop review."));
        }
        root.validate_regular_path(path)
            .map_err(workspace_file_error)?;
        regular_git_entries(repo, &index, path)?;
    }
    Ok(preview)
}
fn commit_json(preview: &GitStagedCommitSnapshot) -> Value {
    json!({"branch":preview.branch,"headOid":preview.head_oid,"indexTreeOid":preview.index_tree_oid,
        "stagedFiles":preview.staged_files,"paths":preview.paths})
}

fn reviewed_patch(
    repo: &Repository,
    preview: &GitStagedCommitSnapshot,
    path: &str,
) -> HostResult<Value> {
    if !preview.paths.iter().any(|p| p == path) {
        return Err(state("File is not in the reviewed staged tree."));
    }
    let old = repo
        .find_commit(Oid::from_str(&preview.head_oid).map_err(|_| state("Invalid reviewed HEAD."))?)
        .and_then(|c| c.tree())
        .map_err(|_| state("Reviewed HEAD unavailable."))?;
    let new = repo
        .find_tree(
            Oid::from_str(&preview.index_tree_oid).map_err(|_| state("Invalid reviewed tree."))?,
        )
        .map_err(|_| state("Reviewed staged tree unavailable."))?;
    let mut options = mobile_git_diff_options(path, false);
    let diff = repo
        .diff_tree_to_tree(Some(&old), Some(&new), Some(&mut options))
        .map_err(|e| state(e.to_string()))?;
    validate_mobile_full_context_deltas(&diff, Path::new(path), true)?;
    if diff.deltas().len() == 0 {
        return Err(state("No reviewed staged patch."));
    }
    let mut bytes = Vec::new();
    let mut truncated = false;
    let printed = diff.print(DiffFormat::Patch, |_, _, line| {
        let prefix = matches!(line.origin(), '+' | '-' | ' ');
        let available = MAX_MOBILE_GIT_DIFF_BYTES.saturating_sub(bytes.len());
        if prefix && available > 0 {
            bytes.push(line.origin() as u8);
        }
        let content_len = line
            .content()
            .len()
            .min(available.saturating_sub(usize::from(prefix)));
        bytes.extend_from_slice(&line.content()[..content_len]);
        if line.content().len() + usize::from(prefix) > available {
            truncated = true;
            false
        } else {
            true
        }
    });
    if let Err(e) = printed {
        if !truncated {
            return Err(state(e.to_string()));
        }
    }
    Ok(
        json!({"relativePath":path,"patch":String::from_utf8_lossy(&bytes),"truncated":truncated,
        "fullContext":false,"area":"staged"}),
    )
}

pub(in super::super) async fn handle(
    owner: u64,
    store: &RuntimeStore,
    operation: MobileWorkspaceFileOperation,
    payload: &Value,
) -> HostResult<Value> {
    use MobileWorkspaceFileOperation::*;
    if matches!(
        operation,
        WorkspaceGitScopeGitlinkReview | WorkspaceGitScopeGitlinkApply
    ) {
        return linked::gitlink::handle(owner, store, operation, payload).await;
    }
    if payload.get("inspectionToken").is_some() {
        return linked::handle(owner, store, operation, payload).await;
    }
    let keys: &[&str] = match operation {
        WorkspaceGitScopeStageReview => &["workspaceId", "gitRoot", "relativePaths", "stage"],
        WorkspaceGitScopeStageApply => &[
            "workspaceId",
            "gitRoot",
            "relativePaths",
            "stage",
            "expectedToken",
            "confirmed",
        ],
        WorkspaceGitScopeCommitPreview => &["workspaceId", "gitRoot"],
        WorkspaceGitScopeCommitPatch => {
            &["workspaceId", "gitRoot", "relativePath", "expectedToken"]
        }
        WorkspaceGitScopeCommitApply => &[
            "workspaceId",
            "gitRoot",
            "expectedToken",
            "message",
            "confirmed",
        ],
        _ => return Err(HostError::format("Unknown nested Git operation.")),
    };
    if !keys_exact(payload, keys) {
        return Err(HostError::format("Invalid nested Git arguments."));
    }
    let applying = matches!(
        operation,
        WorkspaceGitScopeStageApply | WorkspaceGitScopeCommitApply
    );
    if applying && payload.get("confirmed") != Some(&Value::Bool(true)) {
        return Err(HostError::format("Explicit confirmation required."));
    }
    let workspace = workspace_for_mobile_file_request(store, payload).await?;
    if workspace.status != WorkspaceStatus::Active || workspace.archived_at.is_some() {
        return Err(state("Select an active workspace."));
    }
    let relative_root = require_string_key(payload, "gitRoot")?;
    if !portable_path(&relative_root) {
        return Err(HostError::format("Invalid nested Git root."));
    }
    let roots = known_workspace_paths(store).await?;
    let payload = payload.clone();
    spawn_blocking_workspace("Reviewed nested Git operation",move||{
        let _guard=SCOPE_GATE.try_lock().map_err(|_|state("Another nested Git operation is running."))?;
        let workspace_root=open_validated_mobile_workspace_root(&workspace.path,roots.clone())?;
        mobile_workspace_directory_relocate::check_registered_boundaries(&workspace_root,&roots,&relative_root,"")?;
        let root=open_workspace_nested_git_root(&workspace_root,&relative_root).map_err(workspace_file_error)?;
        let repo=verify_repository(&root)?;
        let mut result=if matches!(operation,WorkspaceGitScopeStageReview|WorkspaceGitScopeStageApply){
            let stage=payload["stage"].as_bool().ok_or_else(||HostError::format("Invalid staging action."))?;
            let raw=payload["relativePaths"].as_array().filter(|list|!list.is_empty()&&list.len()<=MAX_STAGE_SELECTION)
                .ok_or_else(||HostError::format("Select 1 to 50 changed files."))?;
            let mut seen=std::collections::HashSet::new();
            let mut paths=Vec::new();
            for item in raw{
                let path=item.as_str().filter(|p|portable_path(p)&&seen.insert(p.to_owned()))
                    .ok_or_else(||HostError::format("Invalid or duplicate file selection."))?;
                mobile_workspace_directory_relocate::check_registered_boundaries(&workspace_root,&roots,&format!("{relative_root}/{path}"),"")?;
                paths.push(path.to_owned());
            }
            let prepared=prepare_stage(&root,&repo,&paths,stage)?;
            let review=json!([stage,paths,prepared.branch,prepared.head,prepared.original,prepared.candidate,prepared.file_reviews]);
            let expected=token(owner,&workspace,&root,&relative_root,"stage",&review)?;
            let fresh=ensure_same_root(&workspace_root,&root,&relative_root)?;
            if applying{
                check_token(&payload,&expected)?;
                let mut current=fresh.index().map_err(|_|state("Git index unavailable."))?;
                current.read(true).map_err(|_|state("Git index unavailable."))?;
                if index_fingerprint(&current)!=prepared.original||
                    head_identity(&fresh)?!=(prepared.branch.clone(),prepared.head.clone())||
                    source_reviews(&root,&fresh,&current,&paths,stage)?!=prepared.file_reviews{
                    return Err(state("Git files, HEAD or index changed; review again."));
                }
                let mut index=prepared.index;
                index.write().map_err(|e|state(format!("Git index write failed: {e}")))?;
                let confirmed=ensure_same_root(&workspace_root,&root,&relative_root)?;
                let mut after=confirmed.index().map_err(|_|state("Staging result unconfirmed; refresh."))?;
                after.read(true).map_err(|_|state("Staging result unconfirmed; refresh."))?;
                if index_fingerprint(&after)!=prepared.candidate{return Err(state("Staging result changed; refresh."));}
            }
            json!({"relativePaths":paths,"stage":stage,"branch":prepared.branch,"headOid":prepared.head,
                "reviewToken":expected,"applied":applying})
        }else{
            let preview=snapshot(&root,&repo)?;
            let review=commit_json(&preview);
            let expected=token(owner,&workspace,&root,&relative_root,"commit",&review)?;
            let fresh=ensure_same_root(&workspace_root,&root,&relative_root)?;
            if operation==WorkspaceGitScopeCommitPreview{
                let mut result=review;
                result["reviewToken"]=json!(expected);
                result
            }else{
                check_token(&payload,&expected)?;
                if preview.staged_files==0{return Err(state("No staged changes."));}
                if snapshot(&root,&fresh)?!=preview{return Err(state("Staged changes changed; review again."));}
                if operation==WorkspaceGitScopeCommitPatch{
                    let path=require_string_key(&payload,"relativePath")?;
                    let mut result=reviewed_patch(&fresh,&preview,&path)?;
                    result["reviewToken"]=json!(expected);
                    result
                }else{
                    let message=require_string_key(&payload,"message")?;
                    let message=message.trim();
                    if message.is_empty()||message.len()>64*1024||message.contains('\0'){
                        return Err(HostError::format("Invalid commit message."));
                    }
                    let oid=commit_reviewed_staged_in_repository(&fresh,&preview.branch,&preview.head_oid,&preview.index_tree_oid,message)
                        .map_err(|e|state(e.to_string()))?;
                    let verified=ensure_same_root(&workspace_root,&root,&relative_root)?;
                    let commit=verified.head().and_then(|head|head.peel_to_commit()).map_err(|_|state("Commit result unconfirmed; refresh."))?;
                    if !checked_oid(&oid)||commit.id().to_string()!=oid||commit.tree_id().to_string()!=preview.index_tree_oid||
                        commit.parent_count()!=1||commit.parent_id(0).ok().map(|id|id.to_string()).as_deref()!=Some(&preview.head_oid){
                        return Err(state("Commit result unconfirmed; refresh."));
                    }
                    json!({"branch":preview.branch,"parentOid":preview.head_oid,"indexTreeOid":preview.index_tree_oid,
                        "commitOid":oid,"reviewToken":expected,"applied":true})
                }
            }
        };
        ensure_same_root(&workspace_root,&root,&relative_root)?;
        result["workspaceId"]=json!(workspace.id);
        result["gitRoot"]=json!(relative_root);
        Ok(result)
    }).await
}
