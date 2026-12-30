//! Shared Classic PR intent: link or dismiss the exact review, never delete it.
use super::*;
use alera_core::runtime::LinkedReview;

fn stale() -> HostError {
    HostError::state("The workspace or linked pull request changed. Refresh pull requests.")
}

pub(super) fn number_for(link: &LinkedReview, repository: &str) -> Option<u64> {
    let number = link
        .number
        .and_then(|n| u64::try_from(n).ok())
        .filter(|n| *n > 0 && *n <= i32::MAX as u64)?;
    (link.provider.as_deref() == Some("github")
        && link.url.as_ref().is_some_and(|url| {
            url.eq_ignore_ascii_case(&format!("https://github.com/{repository}/pull/{number}"))
        }))
    .then_some(number)
}

fn newest_branch(raw: &Value, scope: &Scope) -> HostResult<Option<Value>> {
    let Some(branch) = scope.branch.as_deref() else {
        return Ok(None);
    };
    let entries = raw.as_array().ok_or_else(malformed)?;
    if entries.len() > 100 {
        return Err(malformed());
    }
    let mut newest: Option<(Value, Option<chrono::DateTime<chrono::FixedOffset>>)> = None;
    for entry in entries {
        let mut value = review(entry, &scope.repository, false)?;
        value["createdAt"] = entry["createdAt"].clone();
        if value["sameRepository"] != true
            || value["headBranch"] != branch
            || !matches!(value["state"].as_str(), Some("open" | "draft"))
        {
            continue;
        }
        let date = entry["createdAt"]
            .as_str()
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok());
        let newer = newest.as_ref().is_none_or(|(current, created)| {
            match (date.as_ref(), created.as_ref()) {
                (Some(a), Some(b)) if a != b => a > b,
                _ => value["number"].as_u64() > current["number"].as_u64(),
            }
        });
        if newer {
            newest = Some((value, date));
        }
    }
    Ok(newest.map(|(review, _)| review))
}

pub(super) async fn detect(scope: &Scope) -> HostResult<Option<Value>> {
    let Some(branch) = scope.branch.as_deref() else {
        return Ok(None);
    };
    let args = vec![
        "pr".into(),
        "list".into(),
        "--repo".into(),
        format!("github.com/{}", scope.repository),
        "--head".into(),
        branch.into(),
        "--state".into(),
        "open".into(),
        "--limit".into(),
        "100".into(),
        "--json".into(),
        format!("{FIELDS},createdAt"),
    ];
    newest_branch(&run_gh_json(scope, args).await?, scope)
}

pub(super) fn detected_number(
    candidate: Option<&Value>,
    link: Option<&LinkedReview>,
    scope: &Scope,
) -> (Option<u64>, Option<u64>) {
    let number = candidate.and_then(|v| v["number"].as_u64());
    let dismissed = link
        .filter(|l| l.dismissed)
        .and_then(|l| number_for(l, &scope.repository));
    // Classic legacy dismissals hide only reviews created before the dismissal.
    if let Some(legacy) =
        link.filter(|l| l.dismissed && (l.number.is_none() || l.provider.is_none()))
    {
        let created = candidate
            .and_then(|v| v["createdAt"].as_str())
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok());
        if created.is_none_or(|date| date.with_timezone(&chrono::Utc) <= legacy.linked_at) {
            return (None, number);
        }
    }
    if number.is_some() && number == dismissed {
        (None, number)
    } else {
        (number, dismissed)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Request {
    workspace_id: String,
    expected_repository: String,
    expected_branch: Option<String>,
    expected_binding: Value,
    number: u64,
    dismiss: bool,
}

impl Request {
    fn expected(&self) -> HostResult<Option<LinkedReview>> {
        if self.workspace_id.is_empty()
            || self.workspace_id.len() > 1024
            || self.number == 0
            || self.number > i32::MAX as u64
        {
            return Err(HostError::format("Invalid pull request binding."));
        }
        let expected: Option<LinkedReview> =
            serde_json::from_value(self.expected_binding.clone()).map_err(|_| stale())?;
        if expected
            .as_ref()
            .is_some_and(|r| r.workspace_id != self.workspace_id)
        {
            return Err(stale());
        }
        Ok(expected)
    }

    fn target(&self, scope: &Scope) -> LinkedReview {
        LinkedReview {
            workspace_id: self.workspace_id.clone(),
            dismissed: self.dismiss,
            provider: Some("github".into()),
            number: Some(self.number as i64),
            url: Some(format!(
                "https://github.com/{}/pull/{}",
                scope.repository, self.number
            )),
            linked_at: chrono::Utc::now(),
        }
    }

    fn may_dismiss(
        &self,
        scope: &Scope,
        expected: Option<&LinkedReview>,
        detected: Option<&Value>,
    ) -> bool {
        if !self.dismiss {
            return true;
        }
        if let Some(number) = expected
            .filter(|l| !l.dismissed)
            .and_then(|link| number_for(link, &scope.repository))
        {
            return number == self.number;
        }
        detected_number(detected, expected, scope).0 == Some(self.number)
    }
}

pub(super) async fn write(store: &RuntimeStore, payload: &Value) -> HostResult<Value> {
    let request: Request = serde_json::from_value(payload.clone())
        .map_err(|_| HostError::format("Invalid pull request binding."))?;
    let expected = request.expected()?;
    let workspace = workspace_for_mobile_file_request(store, payload).await?;
    let initial = scope(store, &workspace).await?;
    if initial.repository != request.expected_repository
        || initial.branch != request.expected_branch
    {
        return Err(stale());
    }
    if store
        .find_linked_review(&workspace.id)
        .await
        .map_err(|_| unavailable())?
        != expected
    {
        return Err(stale());
    }
    let candidate = if request.dismiss
        && expected
            .as_ref()
            .filter(|l| !l.dismissed)
            .and_then(|l| number_for(l, &initial.repository))
            .is_none()
    {
        detect(&initial).await?
    } else {
        None
    };
    if !request.may_dismiss(&initial, expected.as_ref(), candidate.as_ref()) {
        return Err(stale());
    }
    if !request.dismiss {
        // Only a validated existing PR in the registered origin can be bound.
        let raw = run_gh_json(
            &initial,
            vec![
                "pr".into(),
                "view".into(),
                request.number.to_string(),
                "--repo".into(),
                format!("github.com/{}", initial.repository),
                "--json".into(),
                FIELDS.into(),
            ],
        )
        .await?;
        let review = review(&raw, &initial.repository, false)?;
        if review["number"].as_u64() != Some(request.number) {
            return Err(malformed());
        }
    }
    let current = workspace_for_mobile_file_request(store, payload).await?;
    if current.instance_id != workspace.instance_id || scope(store, &current).await? != initial {
        return Err(stale());
    }
    let saved = store
        .compare_and_set_linked_review(expected.as_ref(), request.target(&initial))
        .await
        .map_err(|_| unavailable())?
        .ok_or_else(stale)?;
    Ok(
        json!({"workspaceId":workspace.id,"repository":initial.repository,
        "branch":initial.branch,"binding":saved}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use alera_core::runtime::{LOCAL_HOST_ID, WorkspaceKind};

    fn fixture() -> Scope {
        Scope {
            root: PathBuf::new(),
            repository: "owner/repo".into(),
            branch: Some("feature".into()),
        }
    }
    fn request(dismiss: bool, number: u64) -> Request {
        Request {
            workspace_id: "ws".into(),
            expected_repository: "owner/repo".into(),
            expected_branch: Some("feature".into()),
            expected_binding: Value::Null,
            number,
            dismiss,
        }
    }
    fn raw(n: u64, branch: &str, date: &str, cross: bool) -> Value {
        json!({"number":n,"url":format!("https://github.com/owner/repo/pull/{n}"),
            "state":"OPEN","isDraft":false,"title":"Review","author":{"login":"test"},
            "baseRefName":"main","headRefName":branch,"headRefOid":"a".repeat(40),
            "baseRefOid":"b".repeat(40),"mergeable":"MERGEABLE","isCrossRepository":cross,"createdAt":date})
    }
    #[test]
    fn hosted_review_binding_detects_newest_and_dismisses_exact_review() {
        let scope = fixture();
        let entries = json!([
            raw(8, "feature", "2026-12-12T00:00:00Z", false),
            raw(7, "feature", "2026-12-13T00:00:00Z", false),
            raw(10, "other", "2026-12-15T00:00:00Z", false),
            raw(11, "feature", "2026-12-15T00:00:00Z", true)
        ]);
        let newest = newest_branch(&entries, &scope).unwrap().unwrap();
        assert_eq!(newest["number"], 7);
        let r = request(true, 7);
        assert!(r.may_dismiss(&scope, None, Some(&newest)));
        assert!(!request(true, 8).may_dismiss(&scope, None, Some(&newest)));
        let dismissal = r.target(&scope);
        assert_eq!(
            detected_number(Some(&newest), Some(&dismissal), &scope),
            (None, Some(7))
        );
        let other = json!({"number":8});
        assert_eq!(
            detected_number(Some(&other), Some(&dismissal), &scope),
            (Some(8), Some(7))
        );
        let linked = request(false, 8).target(&scope);
        assert!(request(true, 8).may_dismiss(&scope, Some(&linked), None));
        assert!(!r.may_dismiss(&scope, Some(&linked), Some(&newest)));
        let mut foreign = linked.clone();
        foreign.url = Some("https://github.com/other/repo/pull/8".into());
        assert!(number_for(&foreign, &scope.repository).is_none());
    }

    #[tokio::test]
    async fn hosted_review_binding_shared_store_cas_and_dismissal_survive_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("runtime");
        let store = RuntimeStore::open_for_test(&db).await.unwrap();
        let now = chrono::Utc::now();
        store
            .upsert_workspace(Workspace {
                id: "ws".into(),
                instance_id: "instance".into(),
                host_id: LOCAL_HOST_ID.into(),
                project_id: "project".into(),
                name: "ws".into(),
                branch: None,
                path: dir.path().to_string_lossy().into_owned(),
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
        let scope = fixture();
        let first = store
            .compare_and_set_linked_review(None, request(false, 7).target(&scope))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            store.find_linked_review("ws").await.unwrap(),
            Some(first.clone())
        );
        assert!(
            store
                .compare_and_set_linked_review(None, request(false, 8).target(&scope))
                .await
                .unwrap()
                .is_none()
        );
        let dismissed = store
            .compare_and_set_linked_review(Some(&first), request(true, 7).target(&scope))
            .await
            .unwrap()
            .unwrap();
        assert!(dismissed.dismissed);
        assert!(
            store
                .compare_and_set_linked_review(Some(&first), request(false, 8).target(&scope))
                .await
                .unwrap()
                .is_none()
        );
        drop(store);
        let reopened = RuntimeStore::open(&db).await.unwrap();
        assert_eq!(
            reopened.find_linked_review("ws").await.unwrap(),
            Some(dismissed.clone())
        );
        let linked = reopened
            .compare_and_set_linked_review(Some(&dismissed), request(false, 7).target(&scope))
            .await
            .unwrap()
            .unwrap();
        assert!(!linked.dismissed);
        assert!(linked.linked_at > dismissed.linked_at);
    }
}
