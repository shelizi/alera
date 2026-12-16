//! Independently paged, bounded reads for a selected PR discussion category.
use super::*;

const MAX_PAGE: u32 = 50;

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Category {
    Conversation,
    Review,
    Inline,
}

impl Category {
    fn name(self) -> &'static str {
        match self {
            Self::Conversation => "conversation",
            Self::Review => "review",
            Self::Inline => "inline",
        }
    }

    fn endpoint(self, number: u64, page: u32) -> String {
        let path = match self {
            Self::Conversation => format!("issues/{number}/comments"),
            Self::Review => format!("pulls/{number}/reviews"),
            Self::Inline => format!("pulls/{number}/comments"),
        };
        format!("{path}?per_page={COMMENT_LIMIT}&page={page}")
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PageRequest {
    workspace_id: String,
    expected_repository: String,
    number: u64,
    base_sha: String,
    head_sha: String,
    category: Category,
    page: u32,
}

impl PageRequest {
    fn selection(&self) -> HostResult<ContentRequest> {
        if !(2..=MAX_PAGE).contains(&self.page) {
            return Err(HostError::format("Invalid hosted review comment page."));
        }
        let request = ContentRequest {
            workspace_id: self.workspace_id.clone(),
            expected_repository: self.expected_repository.clone(),
            number: self.number,
            base_sha: self.base_sha.clone(),
            head_sha: self.head_sha.clone(),
            kind: "comments".into(),
        };
        validate_request(&request)?;
        Ok(request)
    }

    fn receipt(&self, raw: &Value) -> HostResult<Value> {
        let group = project_comments(raw, self.category.name())?;
        let full = group["limited"].as_bool().ok_or_else(malformed)?;
        Ok(json!({
            "workspaceId": self.workspace_id,
            "repository": self.expected_repository,
            "number": self.number,
            "baseSha": self.base_sha,
            "headSha": self.head_sha,
            "category": self.category.name(),
            "page": self.page,
            "items": group["items"],
            "hasMore": full && self.page < MAX_PAGE,
            "capped": full && self.page == MAX_PAGE,
        }))
    }
}

pub(super) async fn read(store: &RuntimeStore, payload: &Value) -> HostResult<Value> {
    let request: PageRequest = serde_json::from_value(payload.clone())
        .map_err(|_| HostError::format("Invalid hosted review comment page request."))?;
    let selection = request.selection()?;
    let workspace = workspace_for_mobile_file_request(store, payload).await?;
    let initial = scope(store, &workspace).await?;
    if initial.repository != request.expected_repository {
        return Err(HostError::state(
            "Repository changed. Refresh hosted reviews.",
        ));
    }
    check_identity(
        &identity(&initial, request.number).await?,
        &selection,
        false,
    )?;
    let raw = api(
        &initial,
        request.category.endpoint(request.number, request.page),
    )
    .await?;
    check_identity(
        &identity(&initial, request.number).await?,
        &selection,
        false,
    )?;
    let current = workspace_for_mobile_file_request(store, payload).await?;
    if current.instance_id != workspace.instance_id || scope(store, &current).await? != initial {
        return Err(HostError::state(
            "Workspace changed. Refresh hosted reviews.",
        ));
    }
    let viewer = tasks::viewer(&initial, &[&raw]).await;
    let mut result = request.receipt(&raw)?;
    tasks::annotate(&mut result["items"], &raw, request.category.name(), viewer);
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> PageRequest {
        PageRequest {
            workspace_id: "ws".into(),
            expected_repository: "owner/repo".into(),
            number: 7,
            base_sha: "b".repeat(40),
            head_sha: "a".repeat(40),
            category: Category::Conversation,
            page: 2,
        }
    }

    #[test]
    fn hosted_review_paging_uses_only_fixed_category_endpoints_and_valid_pages() {
        let mut request = fixture();
        assert!(request.selection().is_ok());
        assert_eq!(
            request.category.endpoint(7, 2),
            "issues/7/comments?per_page=30&page=2"
        );
        assert_eq!(
            Category::Review.endpoint(7, 3),
            "pulls/7/reviews?per_page=30&page=3"
        );
        assert_eq!(
            Category::Inline.endpoint(7, 4),
            "pulls/7/comments?per_page=30&page=4"
        );
        for page in [0, 1, MAX_PAGE + 1] {
            request.page = page;
            assert!(request.selection().is_err());
        }
        request.page = MAX_PAGE;
        assert!(request.selection().is_ok());
        request.head_sha = "bad".into();
        assert!(request.selection().is_err());
        let malformed = json!({"workspaceId":"ws","expectedRepository":"owner/repo","number":7,
            "baseSha":"b".repeat(40),"headSha":"a".repeat(40),"category":"../other","page":2});
        assert!(serde_json::from_value::<PageRequest>(malformed).is_err());
    }

    #[test]
    fn hosted_review_paging_reports_partial_full_empty_and_capped_pages() {
        let mut request = fixture();
        let rows: Vec<_> = (1..=30)
            .map(|id| {
                json!({"id":id,"body":"note","user":{"login":"a"},
            "created_at":"2026-12-15T00:00:00Z"})
            })
            .collect();
        let full = request.receipt(&json!(rows)).unwrap();
        assert_eq!(full["hasMore"], true);
        assert_eq!(full["capped"], false);
        assert_eq!(full["page"], 2);
        assert_eq!(full["category"], "conversation");
        assert_eq!(full["items"].as_array().unwrap().len(), 30);
        let partial = request.receipt(&json!(rows[..2])).unwrap();
        assert_eq!(partial["hasMore"], false);
        let empty = request.receipt(&json!([])).unwrap();
        assert_eq!(empty["hasMore"], false);
        request.page = MAX_PAGE;
        let cap = request.receipt(&json!(rows)).unwrap();
        assert_eq!(cap["capped"], true);
        assert_eq!(cap["hasMore"], false);
        assert!(request.receipt(&json!([rows[0], rows[0]])).is_err());
    }
}
