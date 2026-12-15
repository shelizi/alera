//! Bounded content for a selected GitHub review.
use super::*;

#[path = "mobile_workspace_git_hosted_review_actions.rs"]
mod actions;
#[path = "mobile_workspace_git_hosted_review_tasks.rs"]
mod tasks;
pub(super) async fn toggle_task(store: &RuntimeStore, payload: &Value) -> HostResult<Value> {
    tasks::write(store, payload).await
}
#[path = "mobile_workspace_git_hosted_review_open.rs"]
mod native_open;
#[path = "mobile_workspace_git_hosted_review_paging.rs"]
mod paging;
pub(super) async fn open_native_diff(store: &RuntimeStore, payload: &Value) -> HostResult<Value> {
    native_open::open(store, payload).await
}
pub(super) async fn read_comment_page(store: &RuntimeStore, payload: &Value) -> HostResult<Value> {
    paging::read(store, payload).await
}
pub(super) async fn write_comment(store: &RuntimeStore, payload: &Value) -> HostResult<Value> {
    actions::write(store, payload).await
}

const COMMENT_LIMIT: usize = 30;
const FILE_LIMIT: usize = 300;
const PATCH_LIMIT: usize = 48 * 1024;
const PATCH_BUDGET: usize = 384 * 1024;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ContentRequest {
    workspace_id: String,
    number: u64,
    expected_repository: String,
    base_sha: String,
    head_sha: String,
    kind: String,
}

fn validate_request(request: &ContentRequest) -> HostResult<()> {
    if request.workspace_id.is_empty()
        || request.workspace_id.len() > 1024
        || request.number == 0
        || request.number > i32::MAX as u64
        || !matches!(request.kind.as_str(), "comments" | "comparison")
        || sha(&json!(request.base_sha)).ok().as_ref() != Some(&request.base_sha)
        || sha(&json!(request.head_sha)).ok().as_ref() != Some(&request.head_sha)
    {
        return Err(HostError::format(
            "Invalid hosted review content selection.",
        ));
    }
    Ok(())
}

fn check_identity(raw: &Value, request: &ContentRequest, comparison: bool) -> HostResult<()> {
    let url = format!(
        "https://github.com/{}/pull/{}",
        request.expected_repository, request.number
    );
    if raw["number"].as_u64() != Some(request.number)
        || !raw["url"]
            .as_str()
            .is_some_and(|s| s.eq_ignore_ascii_case(&url))
        || sha(&raw["baseRefOid"])? != request.base_sha
        || sha(&raw["headRefOid"])? != request.head_sha
    {
        return Err(HostError::state(
            "Pull request changed. Refresh its details.",
        ));
    }
    if comparison && raw["state"] != "OPEN" {
        return Err(HostError::state(
            "Pinned comparison previews are supported for open pull requests only.",
        ));
    }
    Ok(())
}

async fn identity(scope: &Scope, number: u64) -> HostResult<Value> {
    let args = vec![
        "pr".into(),
        "view".into(),
        number.to_string(),
        "--repo".into(),
        format!("github.com/{}", scope.repository),
        "--json".into(),
        "number,url,state,baseRefOid,headRefOid".into(),
    ];
    run_gh_json(scope, args).await
}

async fn api(scope: &Scope, suffix: String) -> HostResult<Value> {
    run_gh_json(
        scope,
        vec![
            "api".into(),
            "--hostname".into(),
            "github.com".into(),
            "--method".into(),
            "GET".into(),
            format!("repos/{}/{}", scope.repository, suffix),
        ],
    )
    .await
}

fn clip(text: &str, limit: usize) -> (&str, bool) {
    let mut end = text.len().min(limit);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    (&text[..end], end < text.len())
}

fn project_comments(raw: &Value, kind: &str) -> HostResult<Value> {
    let entries = raw.as_array().ok_or_else(malformed)?;
    if entries.len() > COMMENT_LIMIT {
        return Err(malformed());
    }
    let mut rows = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for entry in entries {
        let id = entry["id"]
            .as_u64()
            .filter(|id| *id > 0)
            .ok_or_else(malformed)?;
        if !seen.insert(id) {
            return Err(malformed());
        }
        let body = entry["body"].as_str().ok_or_else(malformed)?;
        if body.contains('\0') {
            return Err(malformed());
        }
        let (body, truncated) = clip(body, 8192);
        let created = if kind == "review" {
            &entry["submitted_at"]
        } else {
            &entry["created_at"]
        };
        // Pending reviews can have no submitted timestamp.
        let created = if created.is_null() {
            String::new()
        } else {
            bounded_text(created, 64)?
        };
        let author = entry["user"]["login"]
            .as_str()
            .filter(|s| s.len() <= 256)
            .unwrap_or("");
        let path = if kind == "inline" {
            Some(bounded_text(&entry["path"], 4096)?)
        } else {
            None
        };
        let line = entry["line"]
            .as_u64()
            .filter(|n| *n > 0 && *n <= i32::MAX as u64);
        let original_line = entry["original_line"]
            .as_u64()
            .filter(|n| *n > 0 && *n <= i32::MAX as u64);
        let reply_to = entry["in_reply_to_id"]
            .as_u64()
            .filter(|n| *n > 0)
            .map(|n| n.to_string());
        let state = if kind == "review" {
            Some(bounded_text(&entry["state"], 64)?)
        } else {
            None
        };
        rows.push(json!({"id": id.to_string(), "kind":kind, "body":body, "bodyTruncated":truncated,
            "author":author, "createdAt":created, "path":path, "line":line, "originalLine":original_line,
            "replyTo":reply_to, "state":state}));
    }
    Ok(json!({"items":rows,"limited":entries.len()==COMMENT_LIMIT}))
}

fn project_comparison(raw: &Value, base: &str) -> HostResult<Value> {
    if sha(&raw["base_commit"]["sha"])? != base {
        return Err(malformed());
    }
    let merge_base = sha(&raw["merge_base_commit"]["sha"])?;
    let entries = raw["files"].as_array().ok_or_else(malformed)?;
    if entries.len() > FILE_LIMIT {
        return Err(malformed());
    }
    let mut files = Vec::new();
    let mut remaining = PATCH_BUDGET;
    let mut seen = std::collections::HashSet::new();
    for entry in entries {
        let path = bounded_text(&entry["filename"], 4096)?;
        if path.is_empty() || !seen.insert(path.clone()) {
            return Err(malformed());
        }
        let status = bounded_text(&entry["status"], 32)?;
        let previous = if entry["previous_filename"].is_null() {
            None
        } else {
            Some(bounded_text(&entry["previous_filename"], 4096)?)
        };
        let additions = entry["additions"].as_u64().ok_or_else(malformed)?;
        let deletions = entry["deletions"].as_u64().ok_or_else(malformed)?;
        let (patch, truncated) = match entry["patch"].as_str() {
            Some(text) if remaining > 0 => {
                let (part, truncated) = clip(text, PATCH_LIMIT.min(remaining));
                remaining -= part.len();
                (Some(part), truncated)
            }
            Some(_) => (None, true),
            None => (None, false),
        };
        files.push(
            json!({"path":path,"previousPath":previous,"status":status,"additions":additions,
            "deletions":deletions,"patch":patch,"truncated":truncated}),
        );
    }
    Ok(json!({"mergeBaseSha":merge_base,"files":files,"limited":entries.len()==FILE_LIMIT}))
}

pub(super) async fn read(store: &RuntimeStore, payload: &Value) -> HostResult<Value> {
    let request: ContentRequest = serde_json::from_value(payload.clone())
        .map_err(|_| HostError::format("Invalid hosted review content request."))?;
    validate_request(&request)?;
    let workspace = workspace_for_mobile_file_request(store, payload).await?;
    let initial = scope(store, &workspace).await?;
    if initial.repository != request.expected_repository {
        return Err(HostError::state(
            "Repository changed. Refresh hosted reviews.",
        ));
    }
    let comparison = request.kind == "comparison";
    check_identity(
        &identity(&initial, request.number).await?,
        &request,
        comparison,
    )?;
    let content = if comparison {
        // GitHub compare uses immutable commits, rather than the mutable PR files endpoint.
        // Its patch text is a provider preview, never asserted to be complete.
        let endpoint = format!(
            "compare/{}...{}?per_page=1&page=1",
            request.base_sha, request.head_sha
        );
        project_comparison(&api(&initial, endpoint).await?, &request.base_sha)?
    } else {
        let n = request.number;
        let page = format!("?per_page={COMMENT_LIMIT}&page=1");
        let (conversation, reviews, inline) = tokio::try_join!(
            api(&initial, format!("issues/{n}/comments{page}")),
            api(&initial, format!("pulls/{n}/reviews{page}")),
            api(&initial, format!("pulls/{n}/comments{page}")),
        )?;
        let viewer = tasks::viewer(&initial, &[&conversation, &reviews, &inline]).await;
        let mut result = json!({"conversation":project_comments(&conversation, "conversation")?,
            "reviews":project_comments(&reviews, "review")?,
            "inline":project_comments(&inline, "inline")?});
        tasks::annotate(
            &mut result["conversation"]["items"],
            &conversation,
            "conversation",
            viewer,
        );
        tasks::annotate(&mut result["reviews"]["items"], &reviews, "review", viewer);
        tasks::annotate(&mut result["inline"]["items"], &inline, "inline", viewer);
        result
    };
    check_identity(
        &identity(&initial, request.number).await?,
        &request,
        comparison,
    )?;
    let current = workspace_for_mobile_file_request(store, payload).await?;
    if current.instance_id != workspace.instance_id || scope(store, &current).await? != initial {
        return Err(HostError::state(
            "Workspace changed. Refresh hosted reviews.",
        ));
    }
    Ok(
        json!({"workspaceId":workspace.id, "repository":initial.repository,"number":request.number,
        "baseSha":request.base_sha,"headSha":request.head_sha,"kind":request.kind,"content":content}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hosted_review_content_pins_exact_identity_and_limits_preview() {
        let request = ContentRequest {
            workspace_id: "ws".into(),
            number: 7,
            expected_repository: "owner/repo".into(),
            base_sha: "a".repeat(40),
            head_sha: "b".repeat(40),
            kind: "comparison".into(),
        };
        assert!(validate_request(&request).is_ok());
        let mut raw = json!({"number":7,"url":"https://github.com/owner/repo/pull/7","state":"OPEN",
            "baseRefOid":request.base_sha,"headRefOid":request.head_sha});
        assert!(check_identity(&raw, &request, true).is_ok());
        raw["headRefOid"] = json!("c".repeat(40));
        assert!(check_identity(&raw, &request, true).is_err());
        let mut compare = json!({"base_commit":{"sha":"a".repeat(40)},"merge_base_commit":{"sha":"d".repeat(40)},
            "files":[{"filename":"a.txt","status":"modified","additions":2,"deletions":1,"patch":"字".repeat(PATCH_LIMIT)},
                {"filename":"b.png","status":"added","additions":0,"deletions":0}]});
        let projected = project_comparison(&compare, &request.base_sha).unwrap();
        assert_eq!(projected["files"][0]["truncated"], true);
        assert!(projected["files"][0]["patch"].as_str().unwrap().len() <= PATCH_LIMIT);
        assert!(projected["files"][1]["patch"].is_null());
        compare["base_commit"]["sha"] = json!("c".repeat(40));
        assert!(project_comparison(&compare, &request.base_sha).is_err());
    }
    #[test]
    fn hosted_review_content_preserves_comment_categories_and_reply_identity() {
        let raw = json!([{"id":123,"body":"note","user":{"login":"reviewer"},"created_at":"2026-12-14T00:00:00Z",
            "path":"src/a.rs","line":9,"original_line":10,"in_reply_to_id":122}]);
        let projected = project_comments(&raw, "inline").unwrap();
        assert_eq!(projected["items"][0]["kind"], "inline");
        assert_eq!(projected["items"][0]["replyTo"], "122");
        assert_eq!(projected["items"][0]["path"], "src/a.rs");
        assert!(project_comments(&json!([raw[0], raw[0]]), "inline").is_err());
    }
}
