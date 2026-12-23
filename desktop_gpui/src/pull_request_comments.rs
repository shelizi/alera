//! Read-only GitHub Pull Request conversation, review summaries, and inline review threads.
use super::details::{sanitize_multiline, validate_check_url};
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommentKind {
    Conversation,
    ReviewSummary,
    ReviewThread,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PullRequestComment {
    pub author: String,
    pub body: String,
    pub created_at: String,
    pub url: Option<String>,
    pub path: Option<String>,
    pub line: Option<u64>,
    pub resolved: bool,
    pub kind: CommentKind,
    pub review_state: Option<&'static str>,
    pub local_available: bool,
}

const MAX_CONVERSATION_COMMENTS: usize = 50;
const MAX_REVIEWS: usize = 30;
const MAX_REVIEW_THREADS: usize = 50;
const MAX_THREAD_COMMENTS: usize = 10;
const MAX_COMMENT_BODY_CHARS: usize = 4000;
const MAX_COMMENT_PATH_CHARS: usize = 512;

fn sanitize_comment_path(raw: &str) -> Option<String> {
    let trimmed = sanitize_single_line(raw, MAX_COMMENT_PATH_CHARS);
    if trimmed.is_empty()
        || trimmed.starts_with('/')
        || trimmed.contains('\\')
        || trimmed.contains(':')
    {
        return None;
    }
    let path = Path::new(&trimmed);
    if !path
        .components()
        .all(|part| matches!(part, std::path::Component::Normal(_)))
    {
        return None;
    }
    Some(trimmed)
}

pub fn format_comment_timestamp(iso: &str) -> String {
    let bytes = iso.as_bytes();
    if bytes.len() >= 16
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes[10] == b'T'
        && bytes[13] == b':'
    {
        format!("{} {} UTC", &iso[..10], &iso[11..16])
    } else {
        sanitize_single_line(iso, 32)
    }
}

fn parse_author(node: &Value) -> String {
    node["author"]["login"]
        .as_str()
        .map(|raw| sanitize_single_line(raw, MAX_PR_AUTHOR_CHARS))
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "ghost".to_owned())
}

fn review_state_label(raw: &str) -> Option<&'static str> {
    match raw {
        "APPROVED" => Some("Approved"),
        "CHANGES_REQUESTED" => Some("Changes requested"),
        "COMMENTED" => Some("Commented"),
        _ => None,
    }
}

fn comments_query() -> &'static str {
    "query($owner:String!,$name:String!,$number:Int!){repository(owner:$owner,name:$name){pullRequest(number:$number){comments(first:50){nodes{author{login} body createdAt url}} reviews(first:30){nodes{author{login} body state submittedAt url}} reviewThreads(first:50){nodes{isResolved line originalLine path comments(first:10){nodes{author{login} body createdAt url path}}}}}}}"
}

pub fn parse_pull_request_comments(data: &Value) -> Vec<PullRequestComment> {
    let Some(pr) = data.get("pullRequest") else {
        return Vec::new();
    };
    let mut items = Vec::new();

    if let Some(nodes) = pr["comments"]["nodes"].as_array() {
        for node in nodes.iter().take(MAX_CONVERSATION_COMMENTS) {
            let Some(body) = node["body"]
                .as_str()
                .map(|raw| sanitize_multiline(raw, MAX_COMMENT_BODY_CHARS))
                .filter(|value| !value.is_empty())
            else {
                continue;
            };
            let created_at = node["createdAt"]
                .as_str()
                .map(|raw| sanitize_single_line(raw, 40))
                .unwrap_or_default();
            items.push(PullRequestComment {
                author: parse_author(node),
                body,
                created_at,
                url: node["url"].as_str().and_then(validate_check_url),
                path: None,
                line: None,
                resolved: false,
                kind: CommentKind::Conversation,
                review_state: None,
                local_available: false,
            });
        }
    }

    if let Some(nodes) = pr["reviews"]["nodes"].as_array() {
        for node in nodes.iter().take(MAX_REVIEWS) {
            let Some(body) = node["body"]
                .as_str()
                .map(|raw| sanitize_multiline(raw, MAX_COMMENT_BODY_CHARS))
                .filter(|value| !value.is_empty())
            else {
                continue;
            };
            let created_at = node["submittedAt"]
                .as_str()
                .map(|raw| sanitize_single_line(raw, 40))
                .unwrap_or_default();
            let review_state = node["state"].as_str().and_then(review_state_label);
            items.push(PullRequestComment {
                author: parse_author(node),
                body,
                created_at,
                url: node["url"].as_str().and_then(validate_check_url),
                path: None,
                line: None,
                resolved: false,
                kind: CommentKind::ReviewSummary,
                review_state,
                local_available: false,
            });
        }
    }

    if let Some(threads) = pr["reviewThreads"]["nodes"].as_array() {
        for thread in threads.iter().take(MAX_REVIEW_THREADS) {
            let resolved = thread["isResolved"] == true;
            let thread_line = thread["line"]
                .as_u64()
                .or_else(|| thread["originalLine"].as_u64())
                .filter(|n| *n > 0);
            let thread_path = thread["path"].as_str().and_then(sanitize_comment_path);
            let Some(comments) = thread["comments"]["nodes"].as_array() else {
                continue;
            };
            for node in comments.iter().take(MAX_THREAD_COMMENTS) {
                let Some(body) = node["body"]
                    .as_str()
                    .map(|raw| sanitize_multiline(raw, MAX_COMMENT_BODY_CHARS))
                    .filter(|value| !value.is_empty())
                else {
                    continue;
                };
                let created_at = node["createdAt"]
                    .as_str()
                    .map(|raw| sanitize_single_line(raw, 40))
                    .unwrap_or_default();
                let path = thread_path
                    .clone()
                    .or_else(|| node["path"].as_str().and_then(sanitize_comment_path));
                items.push(PullRequestComment {
                    author: parse_author(node),
                    body,
                    created_at,
                    url: node["url"].as_str().and_then(validate_check_url),
                    path,
                    line: thread_line,
                    resolved,
                    kind: CommentKind::ReviewThread,
                    review_state: None,
                    local_available: false,
                });
            }
        }
    }

    items.sort_by(|left, right| {
        left.created_at
            .cmp(&right.created_at)
            .then_with(|| left.author.cmp(&right.author))
            .then_with(|| left.path.cmp(&right.path))
            .then_with(|| left.line.cmp(&right.line))
    });
    items
}

pub fn fetch_pull_request_comments(
    root: &Path,
    number: u64,
) -> Result<Vec<PullRequestComment>, String> {
    if number == 0 {
        return Err("Invalid pull request number.".to_owned());
    }
    let repo = repository(root)
        .ok_or_else(|| "No supported GitHub origin remote found.".to_owned())?;
    let data = run_graphql_query(&repo, comments_query(), &[], &[("number", number)]).map_err(
        |_| {
            "GitHub CLI query failed. Check that gh is installed and authenticated for github.com."
                .to_owned()
        },
    )?;
    let mut items = parse_pull_request_comments(&data);
    for item in &mut items {
        if let Some(relative) = item.path.as_deref() {
            item.local_available = crate::git_branch_compare::resolve_compared_worktree_file(
                root,
                root,
                Path::new(relative),
            )
            .is_some();
        }
    }
    Ok(items)
}

#[cfg(test)]
mod comment_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn comments_query_uses_variables_only() {
        let query = comments_query();
        assert!(query.contains("$owner:String!,$name:String!,$number:Int!"));
        assert!(query.contains("reviewThreads(first:50)"));
        assert!(query.contains("comments(first:50)"));
        assert!(query.contains("reviews(first:30)"));
    }

    #[test]
    fn parse_pull_request_comments_merges_sorts_and_sanitizes() {
        let payload = json!({
            "pullRequest": {
                "comments": {
                    "nodes": [
                        {
                            "author": {"login": "carol"},
                            "body": "General note\r\nsecond line\u{0007}",
                            "createdAt": "2026-12-22T12:00:00Z",
                            "url": "https://github.com/owner/repo/pull/9#issuecomment-1"
                        },
                        {
                            "author": {"login": "empty"},
                            "body": "   \n ",
                            "createdAt": "2026-12-22T11:00:00Z",
                            "url": "https://github.com/owner/repo/pull/9#issuecomment-2"
                        }
                    ]
                },
                "reviews": {
                    "nodes": [
                        {
                            "author": {"login": "alice"},
                            "body": "Looks solid overall.",
                            "state": "APPROVED",
                            "submittedAt": "2026-12-22T10:30:00Z",
                            "url": "https://user:pass@github.com/owner/repo/pull/9#pullrequestreview-1"
                        },
                        {
                            "author": {"login": "silent"},
                            "body": "",
                            "state": "COMMENTED",
                            "submittedAt": "2026-12-22T10:00:00Z"
                        }
                    ]
                },
                "reviewThreads": {
                    "nodes": [
                        {
                            "isResolved": true,
                            "line": null,
                            "originalLine": 42,
                            "path": "src/lib.rs",
                            "comments": {
                                "nodes": [
                                    {
                                        "author": null,
                                        "body": "Consider naming this clearly.",
                                        "createdAt": "2026-12-22T11:15:00Z",
                                        "url": "javascript:alert(1)",
                                        "path": "src/lib.rs"
                                    }
                                ]
                            }
                        },
                        {
                            "isResolved": false,
                            "line": 8,
                            "originalLine": null,
                            "path": "../escape.rs",
                            "comments": {
                                "nodes": [
                                    {
                                        "author": {"login": "bob"},
                                        "body": "Unsafe path dropped.",
                                        "createdAt": "2026-12-22T11:20:00Z",
                                        "url": "https://github.com/owner/repo/pull/9#discussion_r2",
                                        "path": "C:\\windows\\win.ini"
                                    }
                                ]
                            }
                        }
                    ]
                }
            }
        });
        let items = parse_pull_request_comments(&payload);
        assert_eq!(items.len(), 4);

        assert_eq!(items[0].kind, CommentKind::ReviewSummary);
        assert_eq!(items[0].author, "alice");
        assert_eq!(items[0].review_state, Some("Approved"));
        assert_eq!(items[0].url, None);
        assert_eq!(
            format_comment_timestamp(&items[0].created_at),
            "2026-12-22 10:30 UTC"
        );

        assert_eq!(items[1].kind, CommentKind::ReviewThread);
        assert_eq!(items[1].author, "ghost");
        assert_eq!(items[1].path.as_deref(), Some("src/lib.rs"));
        assert_eq!(items[1].line, Some(42));
        assert!(items[1].resolved);
        assert_eq!(items[1].url, None);

        assert_eq!(items[2].kind, CommentKind::ReviewThread);
        assert_eq!(items[2].author, "bob");
        assert_eq!(items[2].path, None);
        assert_eq!(items[2].line, Some(8));
        assert_eq!(
            items[2].url.as_deref(),
            Some("https://github.com/owner/repo/pull/9#discussion_r2")
        );

        assert_eq!(items[3].kind, CommentKind::Conversation);
        assert_eq!(items[3].author, "carol");
        assert_eq!(items[3].body, "General note\nsecond line");
        assert_eq!(
            items[3].url.as_deref(),
            Some("https://github.com/owner/repo/pull/9#issuecomment-1")
        );
    }
}
