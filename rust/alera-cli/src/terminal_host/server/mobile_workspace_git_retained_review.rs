//! Read exact retained PR comparisons owned by existing Classic workspace tabs.
//! Do not widen ordinary commit reachability or fetch from mobile-supplied refs.
use super::*;
use alera_core::runtime::{WorkspaceStatus, WorkspaceTabRecord};
use serde::Deserialize;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Request {
    workspace_id: String,
    tab_id: String,
    number: u64,
    retention_id: String,
    base_commit: String,
    target_commit: String,
    relative_path: Option<String>,
    #[serde(default)]
    full_context: bool,
}

fn invalid() -> HostError {
    HostError::state(
        "The saved pull request comparison is no longer available. Reopen it on desktop.",
    )
}

fn exact_hex(value: &str, length: usize) -> bool {
    value.len() == length
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}

impl Request {
    fn validate(&self) -> HostResult<()> {
        if self.workspace_id.is_empty()
            || self.tab_id.is_empty()
            || self.number == 0
            || !exact_hex(&self.retention_id, 32)
            || !exact_hex(&self.base_commit, 40)
            || !exact_hex(&self.target_commit, 40)
            || (self.relative_path.is_none() && self.full_context)
            || self.relative_path.as_ref().is_some_and(|p| {
                p.is_empty()
                    || p.len() > 4096
                    || p.contains(['\\', ':'])
                    || p.chars().any(char::is_control)
                    || p.split('/').any(|part| matches!(part, "" | "." | ".."))
                    || is_protected_workspace_path(Path::new(p))
            })
        {
            return Err(HostError::format("Invalid saved pull request comparison."));
        }
        Ok(())
    }

    fn matches_tab(&self, tab: &WorkspaceTabRecord) -> bool {
        let p = &tab.payload;
        tab.id == self.tab_id
            && tab.workspace_id == self.workspace_id
            && tab.kind == "gitDiff"
            && p["gitDiffSource"] == "pullRequest"
            && p["gitDiffScope"] == "all"
            && p["gitDiffPullRequestNumber"].as_u64() == Some(self.number)
            && p["gitDiffHostedReviewRetentionId"].as_str() == Some(self.retention_id.as_str())
            && p["gitDiffCommitOid"].as_str() == Some(self.target_commit.as_str())
            && p["gitDiffParentOid"].as_str() == Some(self.base_commit.as_str())
            && (p["gitDiffRoot"].is_null() || matches!(p["gitDiffRoot"].as_str(), Some("" | ".")))
            && p["filePath"].is_null()
    }

    async fn tab(&self, store: &RuntimeStore) -> HostResult<WorkspaceTabRecord> {
        let tab = store
            .find_workspace_tab(&self.tab_id)
            .await
            .map_err(|_| invalid())?
            .ok_or_else(invalid)?;
        if !self.matches_tab(&tab) {
            return Err(invalid());
        }
        Ok(tab)
    }

    fn pair<'a>(&self, repo: &'a Repository) -> HostResult<(git2::Commit<'a>, git2::Commit<'a>)> {
        let prefix = format!("refs/alera/hosted-reviews/tabs/{}", self.retention_id);
        let retained = |role: &str| -> HostResult<Oid> {
            let reference = repo
                .find_reference(&format!("{prefix}/{role}"))
                .map_err(|_| invalid())?;
            reference.target().ok_or_else(invalid)
        };
        let base_tip = retained("base")?;
        let head = retained("head")?;
        let base = repo.merge_base(base_tip, head).map_err(|_| invalid())?;
        if head.to_string() != self.target_commit || base.to_string() != self.base_commit {
            return Err(invalid());
        }
        Ok((
            repo.find_commit(base).map_err(|_| invalid())?,
            repo.find_commit(head).map_err(|_| invalid())?,
        ))
    }

    fn read(&self, root: &Path) -> HostResult<Value> {
        let repo = open_mobile_git_repository(root)?;
        let (base, target) = self.pair(&repo)?;
        let mut result = if let Some(path) = self.relative_path.as_deref() {
            workspace_git_revision_patch_for_commits(
                &repo,
                Some(base),
                target,
                Some(&self.base_commit),
                path,
                self.full_context,
                false,
                None,
            )?
        } else {
            workspace_git_compare_for_commits(
                &repo,
                Some(base),
                target,
                Some(&self.base_commit),
                false,
                None,
            )?
        };
        // The reference may be released while a desktop closes the tab.
        self.pair(&repo)?;
        result["workspaceId"] = json!(self.workspace_id);
        result["tabId"] = json!(self.tab_id);
        result["number"] = json!(self.number);
        result["retentionId"] = json!(self.retention_id);
        Ok(result)
    }
}

pub(super) fn matches_saved_range(
    root: &Path,
    tab: &WorkspaceTabRecord,
    workspace_id: &str,
    number: u64,
    base: &str,
    head: &str,
) -> bool {
    let Some(retention_id) = tab.payload["gitDiffHostedReviewRetentionId"].as_str() else {
        return false;
    };
    let request = Request {
        workspace_id: workspace_id.to_owned(),
        tab_id: tab.id.clone(),
        number,
        retention_id: retention_id.to_owned(),
        base_commit: base.to_owned(),
        target_commit: head.to_owned(),
        relative_path: None,
        full_context: false,
    };
    request.validate().is_ok()
        && request.matches_tab(tab)
        && open_mobile_git_repository(root)
            .and_then(|repo| request.pair(&repo).map(|_| ()))
            .is_ok()
}

pub(super) async fn read(store: &RuntimeStore, payload: &Value) -> HostResult<Value> {
    let request: Request = serde_json::from_value(payload.clone())
        .map_err(|_| HostError::format("Invalid saved pull request comparison."))?;
    request.validate()?;
    let workspace = workspace_for_mobile_file_request(store, payload).await?;
    if workspace.status != WorkspaceStatus::Active || workspace.archived_at.is_some() {
        return Err(invalid());
    }
    request.tab(store).await?;
    let roots = known_mobile_git_read_roots(store, &workspace.path).await?;
    let path = workspace.path.clone();
    let scoped = request.clone();
    let result = spawn_blocking_workspace("Saved pull request comparison", move || {
        let root = open_mobile_git_read_root(&path, roots)?;
        scoped.read(root.canonical_path())
    })
    .await?;
    let current = workspace_for_mobile_file_request(store, payload).await?;
    if current.instance_id != workspace.instance_id
        || current.path != workspace.path
        || current.status != WorkspaceStatus::Active
        || current.archived_at.is_some()
    {
        return Err(invalid());
    }
    request.tab(store).await?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn request(base: Oid, head: Oid) -> Request {
        Request {
            workspace_id: "ws".into(),
            tab_id: "tab".into(),
            number: 7,
            retention_id: "a".repeat(32),
            base_commit: base.to_string(),
            target_commit: head.to_string(),
            relative_path: None,
            full_context: false,
        }
    }

    fn tab(r: &Request) -> WorkspaceTabRecord {
        WorkspaceTabRecord {
            id: r.tab_id.clone(),
            workspace_id: r.workspace_id.clone(),
            kind: "gitDiff".into(),
            title: "Pull request #7".into(),
            created_at: chrono::Utc::now(),
            updated_at: chrono::Utc::now(),
            payload: json!({
                "gitDiffSource":"pullRequest","gitDiffScope":"all","gitDiffPullRequestNumber":r.number,
                "gitDiffHostedReviewRetentionId":r.retention_id,"gitDiffCommitOid":r.target_commit,
                "gitDiffParentOid":r.base_commit
            }),
        }
    }

    #[test]
    fn retained_review_diff_checks_tab_owner_scope_and_payload() {
        let request = request(Oid::zero(), Oid::zero());
        let saved = tab(&request);
        assert!(request.validate().is_ok());
        assert!(request.matches_tab(&saved));
        for (key, value) in [
            ("gitDiffSource", json!("commit")),
            ("gitDiffScope", json!("file")),
            ("gitDiffPullRequestNumber", json!(8)),
            ("gitDiffHostedReviewRetentionId", json!("b".repeat(32))),
            ("gitDiffCommitOid", json!("1".repeat(40))),
            ("gitDiffParentOid", json!("2".repeat(40))),
            ("gitDiffRoot", json!("nested")),
            ("filePath", json!("private.txt")),
        ] {
            let mut other = saved.clone();
            other.payload[key] = value;
            assert!(!request.matches_tab(&other), "{key}");
        }
        let mut other = saved.clone();
        other.workspace_id = "other".into();
        assert!(!request.matches_tab(&other));
        other = saved.clone();
        other.id = "other".into();
        assert!(!request.matches_tab(&other));
        let mut unsafe_path = request.clone();
        for path in [
            "../secret",
            "src//file",
            "src/.git/config",
            "C:\\secret",
            "/etc/passwd",
        ] {
            unsafe_path.relative_path = Some(path.into());
            assert!(unsafe_path.validate().is_err(), "{path}");
        }
    }

    #[tokio::test]
    async fn retained_review_diff_reads_unreachable_pinned_objects_only_from_saved_tab() {
        use alera_core::runtime::{LOCAL_HOST_ID, WorkspaceKind};
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().join("repo");
        let repo = Repository::init(&root).unwrap();
        let root = dunce::canonicalize(&root).unwrap();
        let sig = git2::Signature::now("Review Test", "test@example.invalid").unwrap();
        let mut index = repo.index().unwrap();
        std::fs::write(root.join("notes.txt"), "before\n").unwrap();
        index.add_path(Path::new("notes.txt")).unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let base = repo
            .commit(Some("HEAD"), &sig, &sig, "base", &tree, &[])
            .unwrap();
        std::fs::write(root.join("notes.txt"), "after\n").unwrap();
        std::fs::write(root.join("extra.txt"), "added\n").unwrap();
        index.add_path(Path::new("notes.txt")).unwrap();
        index.add_path(Path::new("extra.txt")).unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let parent = repo.find_commit(base).unwrap();
        let head = repo
            .commit(None, &sig, &sig, "review", &tree, &[&parent])
            .unwrap();
        let r = request(base, head);
        let prefix = format!("refs/alera/hosted-reviews/tabs/{}", r.retention_id);
        repo.reference(&format!("{prefix}/base"), base, false, "test")
            .unwrap();
        repo.reference(&format!("{prefix}/head"), head, false, "test")
            .unwrap();
        assert!(workspace_git_compare(&root, Some(&r.base_commit), &r.target_commit).is_err());
        // No ordinary branch or tag points at the PR head.
        assert_eq!(repo.head().unwrap().target(), Some(base));
        let store = RuntimeStore::open_for_test(&directory.path().join("runtime"))
            .await
            .unwrap();
        let now = chrono::Utc::now();
        store
            .upsert_workspace(Workspace {
                id: "ws".into(),
                instance_id: "instance-ws".into(),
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
            })
            .await
            .unwrap();
        let payload = json!({"workspaceId":r.workspace_id,"tabId":r.tab_id,"number":r.number,
            "retentionId":r.retention_id,"baseCommit":r.base_commit,"targetCommit":r.target_commit});
        assert!(read(&store, &payload).await.is_err());
        store.upsert_workspace_tab(tab(&r)).await.unwrap();
        let result = read(&store, &payload).await.unwrap();
        assert_eq!(result["items"].as_array().unwrap().len(), 2);
        assert_eq!(result["tabId"], "tab");
        let mut patch = payload.clone();
        patch["relativePath"] = json!("notes.txt");
        let result = read(&store, &patch).await.unwrap();
        assert!(result["patch"].as_str().unwrap().contains("+after"));
        patch["fullContext"] = json!(true);
        assert_eq!(read(&store, &patch).await.unwrap()["fullContext"], true);
        let mut altered = payload.clone();
        altered["targetCommit"] = json!(r.base_commit);
        assert!(read(&store, &altered).await.is_err());
        repo.find_reference(&format!("{prefix}/head"))
            .unwrap()
            .delete()
            .unwrap();
        assert!(read(&store, &payload).await.is_err());
    }
}
