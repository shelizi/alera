//! Classic Markdown task-list edits, not a general-purpose comment body API.
use super::*;
use regex::Regex;
use std::sync::LazyLock;
use std::time::Instant;

static TASK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^[ \t]*(?:>[ \t]*)*(?:(?:-|\*|\+)[ \t]+|[0-9]+[.)][ \t]+)?\[([ xX])\][ \t]+\S.*$")
        .expect("fixed Classic task pattern")
});
static FENCE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^[ \t]{0,3}(\x60{3,}|~{3,})").expect("fixed Classic fence pattern")
});

fn task_markers(body: &str) -> Vec<(usize, bool)> {
    let mut markers = Vec::new();
    let mut fence: Option<(u8, usize)> = None;
    let mut offset = 0;
    for raw in body.split('\n') {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        if let Some(capture) = FENCE.captures(line) {
            let marker = capture.get(1).expect("fence marker");
            let character = marker.as_str().as_bytes()[0];
            match fence {
                None => fence = Some((character, marker.len())),
                Some((ch, len))
                    if ch == character
                        && marker.len() >= len
                        && line[marker.end()..].trim().is_empty() =>
                {
                    fence = None
                }
                _ => {}
            }
        } else if fence.is_none() {
            if let Some(state) = TASK.captures(line).and_then(|m| m.get(1)) {
                markers.push((offset + state.start(), state.as_str() != " "));
            }
        }
        offset += raw.len() + 1;
    }
    markers
}

fn changed_body(body: &str, index: usize, checked: bool) -> Option<String> {
    let (offset, old) = *task_markers(body).get(index)?;
    if old == checked {
        return None;
    }
    let mut changed = body.to_owned();
    changed.replace_range(offset..offset + 1, if checked { "x" } else { " " });
    Some(changed)
}

fn revision<'a>(raw: &'a Value, kind: &str) -> Option<&'a str> {
    let value = raw["updated_at"].as_str().or_else(|| {
        (kind == "review")
            .then(|| raw["submitted_at"].as_str())
            .flatten()
    })?;
    (!value.is_empty() && value.len() <= 64 && !value.contains('\0')).then_some(value)
}

fn eligible(raw: &Value) -> bool {
    raw["body"].as_str().is_some_and(|body| {
        body.len() <= 8192 && !body.contains('\0') && !task_markers(body).is_empty()
    })
}

pub(super) async fn viewer(scope: &Scope, groups: &[&Value]) -> Option<u64> {
    if !groups.iter().any(|group| {
        group
            .as_array()
            .is_some_and(|rows| rows.iter().any(eligible))
    }) {
        return None;
    }
    viewer_id(scope).await.ok()
}

async fn viewer_id(scope: &Scope) -> HostResult<u64> {
    let raw = run_gh_json(
        scope,
        vec![
            "api".into(),
            "--hostname".into(),
            "github.com".into(),
            "--method".into(),
            "GET".into(),
            "user".into(),
        ],
    )
    .await?;
    raw["id"]
        .as_u64()
        .filter(|id| *id > 0)
        .ok_or_else(malformed)
}

pub(super) fn annotate(rows: &mut Value, raw: &Value, kind: &str, viewer: Option<u64>) {
    if let (Some(rows), Some(raw)) = (rows.as_array_mut(), raw.as_array()) {
        for (row, entry) in rows.iter_mut().zip(raw) {
            let rev = revision(entry, kind);
            let own = viewer.is_some_and(|id| entry["user"]["id"].as_u64() == Some(id));
            row["taskRevision"] = json!(rev);
            row["taskEditable"] = json!(own && rev.is_some() && eligible(entry));
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TaskRequest {
    workspace_id: String,
    number: u64,
    expected_repository: String,
    base_sha: String,
    head_sha: String,
    attempt_id: String,
    category: String,
    comment_id: String,
    expected_body: String,
    expected_revision: String,
    item_index: usize,
    checked: bool,
}

fn stale() -> HostError {
    HostError::state("The selected task or comment changed. Refresh the discussion.")
}
fn uncertain() -> HostError {
    HostError::state("Task update not confirmed. Refresh the discussion before trying again.")
}

impl TaskRequest {
    fn selection(&self) -> ContentRequest {
        ContentRequest {
            workspace_id: self.workspace_id.clone(),
            number: self.number,
            expected_repository: self.expected_repository.clone(),
            base_sha: self.base_sha.clone(),
            head_sha: self.head_sha.clone(),
            kind: "comments".into(),
        }
    }

    fn validate(&self) -> HostResult<String> {
        validate_request(&self.selection())?;
        if !matches!(self.category.as_str(), "conversation" | "review" | "inline")
            || actions::valid_id(&self.comment_id).is_none()
            || self.expected_body.len() > 8192
            || self.expected_body.contains('\0')
            || self.expected_revision.is_empty()
            || self.expected_revision.len() > 64
            || self.expected_revision.contains('\0')
            || self.attempt_id.len() != 32
            || !self
                .attempt_id
                .bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
        {
            return Err(HostError::format("Invalid review task selection."));
        }
        changed_body(&self.expected_body, self.item_index, self.checked).ok_or_else(stale)
    }

    fn endpoint(&self) -> String {
        match self.category.as_str() {
            "conversation" => format!("issues/comments/{}", self.comment_id),
            "review" => format!("pulls/{}/reviews/{}", self.number, self.comment_id),
            _ => format!("pulls/comments/{}", self.comment_id),
        }
    }

    fn check_owner(&self, raw: &Value, viewer: u64) -> HostResult<()> {
        let (key, kind) = if self.category == "conversation" {
            ("issue_url", "issues")
        } else {
            ("pull_request_url", "pulls")
        };
        let url = format!(
            "https://api.github.com/repos/{}/{}/{}",
            self.expected_repository, kind, self.number
        );
        if raw["id"].as_u64() != actions::valid_id(&self.comment_id)
            || !raw[key]
                .as_str()
                .is_some_and(|s| s.eq_ignore_ascii_case(&url))
            || raw["user"]["id"].as_u64() != Some(viewer)
        {
            return Err(HostError::state(
                "Only the authenticated comment author can update this task.",
            ));
        }
        Ok(())
    }

    fn check_before(&self, raw: &Value, viewer: u64) -> HostResult<()> {
        self.check_owner(raw, viewer)?;
        if raw["body"].as_str() != Some(self.expected_body.as_str())
            || revision(raw, &self.category) != Some(self.expected_revision.as_str())
        {
            return Err(stale());
        }
        Ok(())
    }

    fn write_args(&self) -> Vec<String> {
        vec![
            "api".into(),
            "--hostname".into(),
            "github.com".into(),
            "--method".into(),
            "PATCH".into(),
            format!("repos/{}/{}", self.expected_repository, self.endpoint()),
            "--input".into(),
            "-".into(),
        ]
    }

    fn receipt(&self, raw: Value, viewer: u64, changed: &str) -> HostResult<Value> {
        self.check_owner(&raw, viewer).map_err(|_| uncertain())?;
        if raw["body"].as_str() != Some(changed) || revision(&raw, &self.category).is_none() {
            return Err(uncertain());
        }
        let entries = json!([raw]);
        let mut group = project_comments(&entries, &self.category).map_err(|_| uncertain())?;
        annotate(&mut group["items"], &entries, &self.category, Some(viewer));
        Ok(
            json!({"workspaceId":self.workspace_id,"repository":self.expected_repository,
            "number":self.number,"baseSha":self.base_sha,"headSha":self.head_sha,
            "attemptId":self.attempt_id,"itemIndex":self.item_index,"checked":self.checked,
            "comment":group["items"][0]}),
        )
    }
}

pub(super) async fn write(store: &RuntimeStore, payload: &Value) -> HostResult<Value> {
    let request: TaskRequest = serde_json::from_value(payload.clone())
        .map_err(|_| HostError::format("Invalid review task request."))?;
    let changed = request.validate()?;
    // Share the existing discussion mutation lock and one-time attempt guard.
    let mut attempts = actions::ATTEMPTS
        .try_lock()
        .map_err(|_| HostError::state("Another review comment submission is in progress."))?;
    actions::check_attempt(&mut attempts, &request.attempt_id, Instant::now())?;
    let workspace = workspace_for_mobile_file_request(store, payload).await?;
    let initial = scope(store, &workspace).await?;
    if initial.repository != request.expected_repository {
        return Err(stale());
    }
    let viewer = viewer_id(&initial).await?;
    let metadata = identity(&initial, request.number).await?;
    check_identity(&metadata, &request.selection(), false)?;
    if metadata["state"] != "OPEN" {
        return Err(stale());
    }
    let current = workspace_for_mobile_file_request(store, payload).await?;
    if current.instance_id != workspace.instance_id || scope(store, &current).await? != initial {
        return Err(stale());
    }
    // Read the exact comment last, immediately before the one PATCH.
    let raw = api(&initial, request.endpoint()).await?;
    request.check_before(&raw, viewer)?;
    let body = serde_json::to_vec(&json!({"body":changed})).map_err(|_| malformed())?;
    attempts.push_back((request.attempt_id.clone(), Instant::now()));
    let raw = run_gh_json_input(&initial, request.write_args(), Some(body))
        .await
        .map_err(|_| uncertain())?;
    request.receipt(raw, viewer, &changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> TaskRequest {
        TaskRequest {
            workspace_id: "ws".into(),
            number: 7,
            expected_repository: "owner/repo".into(),
            base_sha: "b".repeat(40),
            head_sha: "a".repeat(40),
            attempt_id: "c".repeat(32),
            category: "conversation".into(),
            comment_id: "11".into(),
            expected_body: "字\r\n- [ ] first\r\n- [X] second\n".into(),
            expected_revision: "2026-12-15T00:00:00Z".into(),
            item_index: 0,
            checked: true,
        }
    }
    fn entry(r: &TaskRequest, body: &str) -> Value {
        json!({"id":11,"body":body,"user":{"id":42,"login":"author"},
            "created_at":"2026-12-14T00:00:00Z","updated_at":r.expected_revision,
            "issue_url":"https://api.github.com/repos/owner/repo/issues/7",
            "pull_request_url":"https://api.github.com/repos/owner/repo/pulls/7",
            "path":"a.txt","state":"COMMENTED","submitted_at":"2026-12-14T00:00:00Z"})
    }
    #[test]
    fn hosted_review_task_markers_match_classic_and_preserve_bytes() {
        let body = "字\r\n- [ ] first\r\n> 2. [X] second\n~~~rust\n- [ ] sample\n~~~~\n+ [x] third\n[ ] fourth\n[ ] \ntext [ ] no\n";
        assert_eq!(task_markers(body).len(), 4);
        assert_eq!(
            changed_body(body, 0, true).unwrap(),
            body.replacen("[ ] first", "[x] first", 1)
        );
        assert_eq!(
            changed_body(body, 1, false).unwrap(),
            body.replacen("[X] second", "[ ] second", 1)
        );
        assert!(changed_body(body, 2, true).is_none());
        assert!(changed_body(body, 4, true).is_none());
        assert!(task_markers("\x60\x60\x60\n- [ ] code\n").is_empty());
    }
    #[test]
    fn hosted_review_task_scope_permissions_stale_and_fixed_patch() {
        let mut r = fixture();
        let changed = r.validate().unwrap();
        let mut raw = entry(&r, &r.expected_body);
        assert!(r.check_before(&raw, 42).is_ok());
        assert!(r.check_before(&raw, 43).is_err());
        raw["issue_url"] = json!("https://api.github.com/repos/owner/repo/issues/8");
        assert!(r.check_before(&raw, 42).is_err());
        raw = entry(&r, &r.expected_body);
        raw["updated_at"] = json!("different");
        assert!(r.check_before(&raw, 42).is_err());
        raw = entry(&r, "- [ ] changed elsewhere");
        assert!(r.check_before(&raw, 42).is_err());
        for (kind, endpoint) in [
            ("conversation", "issues/comments/11"),
            ("review", "pulls/7/reviews/11"),
            ("inline", "pulls/comments/11"),
        ] {
            r.category = kind.into();
            let raw = entry(&r, &r.expected_body);
            assert!(r.check_before(&raw, 42).is_ok());
            assert_eq!(
                r.write_args(),
                [
                    "api",
                    "--hostname",
                    "github.com",
                    "--method",
                    "PATCH",
                    &format!("repos/owner/repo/{endpoint}"),
                    "--input",
                    "-"
                ]
            );
            assert_eq!(
                r.receipt(entry(&r, &changed), 42, &changed).unwrap()["comment"]["body"],
                changed
            );
            assert!(r.receipt(raw, 42, &changed).is_err());
        }
        r.comment_id = "../11".into();
        assert!(r.validate().is_err());
    }
    #[test]
    fn hosted_review_task_annotation_requires_author_full_body_and_revision() {
        let r = fixture();
        let raw = json!([entry(&r, &r.expected_body)]);
        let mut group = project_comments(&raw, "conversation").unwrap();
        annotate(&mut group["items"], &raw, "conversation", None);
        assert_eq!(group["items"][0]["taskEditable"], false);
        annotate(&mut group["items"], &raw, "conversation", Some(43));
        assert_eq!(group["items"][0]["taskEditable"], false);
        annotate(&mut group["items"], &raw, "conversation", Some(42));
        assert_eq!(group["items"][0]["taskEditable"], true);
        let mut missing = raw.clone();
        missing[0]["updated_at"] = Value::Null;
        annotate(&mut group["items"], &missing, "conversation", Some(42));
        assert_eq!(group["items"][0]["taskEditable"], false);
        let huge = json!([entry(&r, &format!("- [ ] task\n{}", "a".repeat(8192)))]);
        annotate(&mut group["items"], &huge, "conversation", Some(42));
        assert_eq!(group["items"][0]["taskEditable"], false);
    }
}
