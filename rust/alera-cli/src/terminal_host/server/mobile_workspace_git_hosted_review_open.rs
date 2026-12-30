//! Open a real Classic-compatible, retained PR Diff tab from a mobile selection.
use super::*;
use alera_core::git::hosted_review::{
    GitHostedReviewRange, HostedReviewFetch, fetch_hosted_review_range,
    persist_hosted_review_range, release_hosted_review_range,
};
use alera_core::runtime::WorkspaceTabRecord;

fn unavailable_range() -> HostError {
    HostError::state(
        "Cannot open native pull request diff. Refresh the review and check Host Git access.",
    )
}

struct PendingRange {
    path: String,
    range: GitHostedReviewRange,
    merge_base: String,
    release_on_drop: bool,
}

impl Drop for PendingRange {
    fn drop(&mut self) {
        if self.release_on_drop {
            let _ = release_hosted_review_range(&self.path, &self.range.retention_id);
        }
    }
}

fn fetch_range(
    root: &Path,
    number: u64,
    base_branch: &str,
    base_sha: &str,
    head_sha: &str,
) -> HostResult<PendingRange> {
    let path = root.to_str().ok_or_else(unavailable_range)?.to_owned();
    let review_ref = format!("refs/pull/{number}/head");
    let range = fetch_hosted_review_range(HostedReviewFetch {
        repo_path: &path,
        remote_name: "origin",
        base_branch,
        head_sha,
        head_remote: None,
        comparison_base_sha: Some(base_sha),
        merge_commit_sha: None,
        review_ref: Some(&review_ref),
    })
    .map_err(|_| unavailable_range())?;
    let mut pending = PendingRange {
        path,
        range,
        merge_base: String::new(),
        release_on_drop: true,
    };
    if pending.range.base_oid != base_sha || pending.range.head_oid != head_sha {
        return Err(unavailable_range());
    }
    let repo = open_mobile_git_repository(root)?;
    let base = Oid::from_str(base_sha).map_err(|_| unavailable_range())?;
    let head = Oid::from_str(head_sha).map_err(|_| unavailable_range())?;
    pending.merge_base = repo
        .merge_base(base, head)
        .map_err(|_| unavailable_range())?
        .to_string();
    Ok(pending)
}

async fn save_range(
    store: &RuntimeStore,
    workspace: &Workspace,
    number: u64,
    mut pending: PendingRange,
) -> HostResult<(WorkspaceTabRecord, bool)> {
    let tabs = store
        .list_workspace_tabs(&workspace.id)
        .await
        .map_err(|_| unavailable_range())?;
    let root = PathBuf::from(&pending.path);
    let workspace_id = workspace.id.clone();
    let base = pending.merge_base.clone();
    let head = pending.range.head_oid.clone();
    let reused = spawn_blocking_workspace("Existing pull request diff", move || {
        Ok(tabs.into_iter().find(|tab| {
            super::super::super::mobile_workspace_git_retained_review::matches_saved_range(
                &root,
                tab,
                &workspace_id,
                number,
                &base,
                &head,
            )
        }))
    })
    .await?;
    if let Some(tab) = reused {
        // Drop releases only this operation's new refs, never the old tab.
        return Ok((tab, true));
    }
    let now = chrono::Utc::now();
    let id = uuid::Uuid::new_v4().to_string();
    let tab = WorkspaceTabRecord {
        id: id.clone(),
        workspace_id: workspace.id.clone(),
        kind: "gitDiff".into(),
        title: format!("Pull request #{number}"),
        created_at: now,
        updated_at: now,
        payload: json!({
            "gitDiffSource":"pullRequest","gitDiffScope":"all",
            "gitDiffCommitOid":pending.range.head_oid,
            "gitDiffParentOid":pending.merge_base,
            "gitDiffPullRequestNumber":number,
            "gitDiffCompareRef":format!("#{number}"),
            "gitDiffHostedReviewRetentionId":pending.range.retention_id,
        }),
    };
    // Same ordering as Classic: publish the owning tab before promoting its
    // operation refs. Reconciliation can promote a persisted tab after a crash.
    let saved = match store.upsert_workspace_tab(tab).await {
        Ok(tab) => tab,
        Err(_) => {
            // An ambiguous SQLite outcome must not release a durable owner.
            pending.release_on_drop = matches!(store.find_workspace_tab(&id).await, Ok(None));
            return Err(unavailable_range());
        }
    };
    pending.release_on_drop = false;
    let path = pending.path.clone();
    let retention_id = pending.range.retention_id.clone();
    let result = spawn_blocking_workspace("Retain pull request diff", move || {
        persist_hosted_review_range(&path, &retention_id).map_err(|_| unavailable_range())
    })
    .await;
    if let Err(error) = result {
        // Leave refs for reconciliation if removing the durable owner fails.
        pending.release_on_drop = store.remove_workspace_tab(&id).await.is_ok();
        return Err(error);
    }
    if matches!(store.find_workspace_tab(&id).await, Ok(None)) {
        pending.release_on_drop = true;
        return Err(unavailable_range());
    }
    Ok((saved, false))
}

async fn current_workspace(
    store: &RuntimeStore,
    payload: &Value,
    original: &Workspace,
    initial: &Scope,
) -> HostResult<Workspace> {
    let current = workspace_for_mobile_file_request(store, payload).await?;
    if current.instance_id != original.instance_id
        || current.path != original.path
        || scope(store, &current).await? != *initial
    {
        return Err(HostError::state(
            "Workspace changed. Refresh the pull request.",
        ));
    }
    Ok(current)
}

async fn open_inner(store: RuntimeStore, payload: Value) -> HostResult<Value> {
    let request: ContentRequest = serde_json::from_value(payload.clone())
        .map_err(|_| HostError::format("Invalid native pull request selection."))?;
    validate_request(&request)?;
    if request.kind != "comparison" {
        return Err(HostError::format("Select a pull request comparison."));
    }
    // Keep this lock in the owned task, including while Git fetch runs.
    let _write = super::super::super::MOBILE_GIT_WRITE_LOCK
        .try_lock()
        .map_err(|_| HostError::state("Another mobile Git operation is in progress."))?;
    let workspace = workspace_for_mobile_file_request(&store, &payload).await?;
    let initial = scope(&store, &workspace).await?;
    if initial.repository != request.expected_repository {
        return Err(HostError::state(
            "Repository changed. Refresh the pull request.",
        ));
    }
    let raw = query(&initial, Some(request.number)).await?;
    check_identity(&raw, &request, true)?;
    let base_branch = bounded_text(&raw["baseRefName"], 1024)?;
    current_workspace(&store, &payload, &workspace, &initial).await?;
    let root = initial.root.clone();
    let number = request.number;
    let base = request.base_sha.clone();
    let head = request.head_sha.clone();
    let pending = spawn_blocking_workspace("Fetch native pull request diff", move || {
        fetch_range(&root, number, &base_branch, &base, &head)
    })
    .await?;
    // Never publish a comparison for a force-pushed/rebased/closed review or
    // replaced workspace. PendingRange owns the cleanup on all error paths.
    check_identity(&identity(&initial, request.number).await?, &request, true)?;
    let current = current_workspace(&store, &payload, &workspace, &initial).await?;
    let (tab, reused) = save_range(&store, &current, number, pending).await?;
    Ok(
        json!({"workspace":current,"tab":tab,"repository":initial.repository,
        "number":number,"baseSha":request.base_sha,"headSha":request.head_sha,"reused":reused}),
    )
}

pub(super) async fn open(store: &RuntimeStore, payload: &Value) -> HostResult<Value> {
    // An already requested open can finish its tab/ref transaction even if the
    // phone loses its connection. Reopening the same range reuses the tab.
    tokio::spawn(open_inner(store.clone(), payload.clone()))
        .await
        .map_err(|_| unavailable_range())?
}

#[cfg(test)]
mod tests {
    use super::*;
    use alera_core::runtime::{LOCAL_HOST_ID, WorkspaceKind};

    fn remote_fixture(root: &Path) -> (PathBuf, String, String) {
        let origin = root.join("origin.git");
        let remote = Repository::init_bare(&origin).unwrap();
        let sig = git2::Signature::now("Test", "review@example.invalid").unwrap();
        let mut builder = remote.treebuilder(None).unwrap();
        builder
            .insert("file.txt", remote.blob(b"before\n").unwrap(), 0o100644)
            .unwrap();
        let tree = remote.find_tree(builder.write().unwrap()).unwrap();
        let base = remote
            .commit(Some("refs/heads/main"), &sig, &sig, "base", &tree, &[])
            .unwrap();
        builder
            .insert("file.txt", remote.blob(b"after\n").unwrap(), 0o100644)
            .unwrap();
        let tree = remote.find_tree(builder.write().unwrap()).unwrap();
        let base_commit = remote.find_commit(base).unwrap();
        let head = remote
            .commit(
                Some("refs/pull/7/head"),
                &sig,
                &sig,
                "review",
                &tree,
                &[&base_commit],
            )
            .unwrap();
        let checkout = root.join("checkout");
        let repo = Repository::init(&checkout).unwrap();
        repo.remote("origin", origin.to_str().unwrap()).unwrap();
        (
            dunce::canonicalize(checkout).unwrap(),
            base.to_string(),
            head.to_string(),
        )
    }

    #[tokio::test]
    async fn native_review_open_retains_reuses_and_releases_local_git_range() {
        let dir = tempfile::tempdir().unwrap();
        let (root, base, head) = remote_fixture(dir.path());
        let store = RuntimeStore::open_for_test(&dir.path().join("runtime"))
            .await
            .unwrap();
        let now = chrono::Utc::now();
        let workspace = Workspace {
            id: "ws".into(),
            instance_id: "instance".into(),
            host_id: LOCAL_HOST_ID.into(),
            project_id: "project".into(),
            name: "ws".into(),
            branch: None,
            path: root.to_string_lossy().into_owned(),
            created_at: now,
            updated_at: now,
            kind: WorkspaceKind::Linked,
            status: WorkspaceStatus::Active,
            source_branch: None,
            reuses_existing_branch: false,
            is_pinned: false,
            tag_ids: vec![],
            tag_names: vec![],
            section_id: None,
            parent_workspace_id: None,
            child_count: 0,
            archived_at: None,
        };
        store.upsert_workspace(workspace.clone()).await.unwrap();
        let pending = fetch_range(&root, 7, "main", &base, &head).unwrap();
        let first_id = pending.range.retention_id.clone();
        let (tab, reused) = save_range(&store, &workspace, 7, pending).await.unwrap();
        assert!(!reused);
        assert_eq!(tab.payload["gitDiffParentOid"], base);
        assert_eq!(tab.payload["gitDiffCommitOid"], head);
        let repo = Repository::open(&root).unwrap();
        assert!(repo.head().is_err());
        let prefix = format!("refs/alera/hosted-reviews/tabs/{first_id}");
        assert!(repo.find_reference(&format!("{prefix}/base")).is_ok());
        assert!(repo.find_reference(&format!("{prefix}/head")).is_ok());
        let next = fetch_range(&root, 7, "main", &base, &head).unwrap();
        let second_id = next.range.retention_id.clone();
        let (existing, reused) = save_range(&store, &workspace, 7, next).await.unwrap();
        assert!(reused);
        assert_eq!(existing.id, tab.id);
        assert_eq!(store.list_workspace_tabs("ws").await.unwrap().len(), 1);
        assert!(
            repo.find_reference(&format!(
                "refs/alera/hosted-reviews/operations/{second_id}/head"
            ))
            .is_err()
        );
        let abandoned = fetch_range(&root, 7, "main", &base, &head).unwrap();
        let abandoned_id = abandoned.range.retention_id.clone();
        drop(abandoned);
        assert!(
            repo.find_reference(&format!(
                "refs/alera/hosted-reviews/operations/{abandoned_id}/head"
            ))
            .is_err()
        );
        let refs = crate::hosted_review_retention::for_tab(&store, &tab.id).await;
        store.remove_workspace_tab(&tab.id).await.unwrap();
        crate::hosted_review_retention::release(refs);
        assert!(repo.find_reference(&format!("{prefix}/head")).is_err());
        assert!(repo.find_reference(&format!("{prefix}/base")).is_err());
    }
}
