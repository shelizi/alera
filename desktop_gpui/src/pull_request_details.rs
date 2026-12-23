//! Read-only GitHub Pull Request details, grouped check contexts, and safe local ref matching.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewDecision {
    Approved,
    ChangesRequested,
    ReviewRequired,
}

impl ReviewDecision {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Approved => "Approved",
            Self::ChangesRequested => "Changes requested",
            Self::ReviewRequired => "Review required",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MergeableState {
    Mergeable,
    Conflicting,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum CheckGroup {
    Failing,
    InProgress,
    Successful,
}

impl CheckGroup {
    pub const ALL: [Self; 3] = [Self::Failing, Self::InProgress, Self::Successful];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Failing => "Failing",
            Self::InProgress => "In Progress",
            Self::Successful => "Successful",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PullRequestCheck {
    pub name: String,
    pub group: CheckGroup,
    pub status_label: &'static str,
    pub url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PullRequestChangedFile {
    pub path: String,
    pub additions: u64,
    pub deletions: u64,
    pub change_type: &'static str,
    pub local_available: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PullRequestDetails {
    pub number: u64,
    pub repository: String,
    pub title: String,
    pub state: State,
    pub author: String,
    pub head_ref: String,
    pub base_ref: String,
    pub head_is_same_repo: bool,
    pub is_draft: bool,
    pub mergeable: MergeableState,
    pub url: String,
    pub body: String,
    pub review_decision: Option<ReviewDecision>,
    pub additions: u64,
    pub deletions: u64,
    pub changed_files: u64,
    pub files: Vec<PullRequestChangedFile>,
    pub checks: Vec<PullRequestCheck>,
    pub compare_refs: Option<(String, String)>,
    pub compare_hint: Option<&'static str>,
}

const MAX_PR_BODY_CHARS: usize = 8000;
const MAX_PR_FILES: usize = 50;
const MAX_PR_FILE_PATH_CHARS: usize = 512;
const MAX_PR_CHECKS: usize = 100;
const MAX_CHECK_NAME_CHARS: usize = 160;
const MAX_CHECK_URL_CHARS: usize = 1024;

pub(super) fn sanitize_relative_repo_path(raw: &str) -> Option<String> {
    let trimmed = sanitize_single_line(raw, MAX_PR_FILE_PATH_CHARS);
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

pub const FORK_COMPARE_HINT: &str = "Fork PRs cannot be compared with local branches yet.";
pub const MISSING_REF_COMPARE_HINT: &str = "Fetch origin to compare these branches locally.";

pub(super) fn sanitize_multiline(raw: &str, max_chars: usize) -> String {
    let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
    normalized
        .chars()
        .filter(|ch| *ch == '\n' || *ch == '\t' || !ch.is_control())
        .take(max_chars)
        .collect::<String>()
        .trim()
        .to_owned()
}

pub(super) fn validate_check_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_CHECK_URL_CHARS {
        return None;
    }
    let rest = trimmed.strip_prefix("https://")?;
    if trimmed.chars().any(|ch| ch.is_whitespace() || ch.is_control()) {
        return None;
    }
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    Some(trimmed.to_owned())
}

fn parse_check_context(node: &Value) -> Option<PullRequestCheck> {
    let typename = node["__typename"].as_str()?;
    if typename == "StatusContext" {
        let name = sanitize_single_line(node["context"].as_str()?, MAX_CHECK_NAME_CHARS);
        if name.is_empty() {
            return None;
        }
        let state = node["state"].as_str().unwrap_or("PENDING");
        let (group, status_label) = match state {
            "SUCCESS" => (CheckGroup::Successful, "Success"),
            "FAILURE" => (CheckGroup::Failing, "Failure"),
            "ERROR" => (CheckGroup::Failing, "Error"),
            _ => (CheckGroup::InProgress, "Pending"),
        };
        let url = node["targetUrl"].as_str().and_then(validate_check_url);
        return Some(PullRequestCheck {
            name,
            group,
            status_label,
            url,
        });
    }
    if typename != "CheckRun" {
        return None;
    }
    let name = sanitize_single_line(node["name"].as_str()?, MAX_CHECK_NAME_CHARS);
    if name.is_empty() {
        return None;
    }
    let status = node["status"].as_str().unwrap_or("QUEUED");
    let (group, status_label) = if status != "COMPLETED" {
        if status == "QUEUED" {
            (CheckGroup::InProgress, "Queued")
        } else {
            (CheckGroup::InProgress, "In Progress")
        }
    } else {
        match node["conclusion"].as_str().unwrap_or("") {
            "SUCCESS" => (CheckGroup::Successful, "Success"),
            "NEUTRAL" => (CheckGroup::Successful, "Neutral"),
            "SKIPPED" => (CheckGroup::Successful, "Skipped"),
            "FAILURE" | "STARTUP_FAILURE" => (CheckGroup::Failing, "Failure"),
            "CANCELLED" | "STALE" => (CheckGroup::Failing, "Cancelled"),
            "TIMED_OUT" => (CheckGroup::Failing, "Timed Out"),
            "ACTION_REQUIRED" => (CheckGroup::Failing, "Action Required"),
            _ => (CheckGroup::InProgress, "Pending"),
        }
    };
    let url = node["detailsUrl"].as_str().and_then(validate_check_url);
    Some(PullRequestCheck {
        name,
        group,
        status_label,
        url,
    })
}

fn detail_query() -> &'static str {
    "query($owner:String!,$name:String!,$number:Int!){repository(owner:$owner,name:$name){pullRequest(number:$number){number title state isDraft mergeable body reviewDecision additions deletions changedFiles headRefName baseRefName headRepository{nameWithOwner} author{login} files(first:50){nodes{path additions deletions changeType}} commits(last:1){nodes{commit{statusCheckRollup{state contexts(first:100){nodes{__typename ... on CheckRun{name status conclusion detailsUrl} ... on StatusContext{context state targetUrl}}}}}}}}}}"
}

fn parse_changed_file(node: &Value) -> Option<PullRequestChangedFile> {
    let path = sanitize_relative_repo_path(node["path"].as_str()?)?;
    let change_type = match node["changeType"].as_str().unwrap_or("MODIFIED") {
        "ADDED" => "A",
        "DELETED" => "D",
        "RENAMED" => "R",
        "COPIED" => "C",
        "CHANGED" => "T",
        _ => "M",
    };
    Some(PullRequestChangedFile {
        path,
        additions: node["additions"].as_u64().unwrap_or(0),
        deletions: node["deletions"].as_u64().unwrap_or(0),
        change_type,
        local_available: false,
    })
}

fn parse_pull_request_details(data: &Value, repository: &str) -> Option<PullRequestDetails> {
    let node = data.get("pullRequest")?;
    let number = node["number"].as_u64().filter(|n| *n > 0)?;
    let title = sanitize_single_line(node["title"].as_str()?, MAX_PR_TITLE_CHARS);
    if title.is_empty() {
        return None;
    }
    let is_draft = node["isDraft"] == true;
    let mergeable = match node["mergeable"].as_str() {
        Some("MERGEABLE") => MergeableState::Mergeable,
        Some("CONFLICTING") => MergeableState::Conflicting,
        _ => MergeableState::Unknown,
    };
    let commit = node["commits"]["nodes"]
        .as_array()
        .and_then(|items| items.first())
        .map(|item| &item["commit"]);
    let rollup = commit.and_then(|item| item["statusCheckRollup"]["state"].as_str());
    let (state, _) = pr_state(node["state"].as_str()?, is_draft, rollup)?;
    let head_ref = sanitize_single_line(node["headRefName"].as_str()?, MAX_PR_REF_CHARS);
    let base_ref = sanitize_single_line(node["baseRefName"].as_str()?, MAX_PR_REF_CHARS);
    let author = node["author"]["login"]
        .as_str()
        .map(|raw| sanitize_single_line(raw, MAX_PR_AUTHOR_CHARS))
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "ghost".to_owned());
    let head_is_same_repo = node["headRepository"]["nameWithOwner"]
        .as_str()
        .is_some_and(|name| name.eq_ignore_ascii_case(repository));
    let body = node["body"]
        .as_str()
        .map(|raw| sanitize_multiline(raw, MAX_PR_BODY_CHARS))
        .unwrap_or_default();
    let review_decision = match node["reviewDecision"].as_str() {
        Some("APPROVED") => Some(ReviewDecision::Approved),
        Some("CHANGES_REQUESTED") => Some(ReviewDecision::ChangesRequested),
        Some("REVIEW_REQUIRED") => Some(ReviewDecision::ReviewRequired),
        _ => None,
    };
    let files: Vec<PullRequestChangedFile> = node["files"]["nodes"]
        .as_array()
        .map(|nodes| {
            nodes
                .iter()
                .take(MAX_PR_FILES)
                .filter_map(parse_changed_file)
                .collect()
        })
        .unwrap_or_default();
    let mut checks: Vec<PullRequestCheck> = commit
        .and_then(|item| item["statusCheckRollup"]["contexts"]["nodes"].as_array())
        .map(|nodes| {
            nodes
                .iter()
                .take(MAX_PR_CHECKS)
                .filter_map(parse_check_context)
                .collect()
        })
        .unwrap_or_default();
    checks.sort_by(|left, right| {
        left.group
            .cmp(&right.group)
            .then_with(|| left.name.to_ascii_lowercase().cmp(&right.name.to_ascii_lowercase()))
            .then_with(|| left.name.cmp(&right.name))
    });
    Some(PullRequestDetails {
        number,
        repository: repository.to_owned(),
        title,
        state,
        author,
        head_ref,
        base_ref,
        head_is_same_repo,
        is_draft,
        mergeable,
        url: format!("https://github.com/{repository}/pull/{number}"),
        body,
        review_decision,
        additions: node["additions"].as_u64().unwrap_or(0),
        deletions: node["deletions"].as_u64().unwrap_or(0),
        changed_files: node["changedFiles"].as_u64().unwrap_or(0),
        files,
        checks,
        compare_refs: None,
        compare_hint: None,
    })
}

pub(super) fn valid_compare_branch_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_PR_REF_CHARS
        && !name.starts_with('/')
        && !name.ends_with('/')
        && !name.ends_with(".lock")
        && !name.contains("..")
        && !name.contains("//")
        && !name.contains("@{")
        && !name.chars().any(|ch| {
            ch.is_whitespace()
                || ch.is_control()
                || matches!(ch, '~' | '^' | ':' | '?' | '*' | '[' | '\\')
        })
}

fn find_non_symbolic_branch_ref(repo: &git2::Repository, branch: &str) -> Option<String> {
    let remote_name = format!("origin/{branch}");
    if let Ok(found) = repo.find_branch(&remote_name, git2::BranchType::Remote) {
        if found.get().kind() != Some(git2::ReferenceType::Symbolic) {
            return Some(format!("refs/remotes/{remote_name}"));
        }
    }
    if let Ok(found) = repo.find_branch(branch, git2::BranchType::Local) {
        if found.get().kind() != Some(git2::ReferenceType::Symbolic) {
            return Some(format!("refs/heads/{branch}"));
        }
    }
    None
}

pub fn resolve_pr_compare_refs(
    root: &Path,
    base_ref: &str,
    head_ref: &str,
) -> Option<(String, String)> {
    if base_ref == head_ref
        || !valid_compare_branch_name(base_ref)
        || !valid_compare_branch_name(head_ref)
    {
        return None;
    }
    let repo = git2::Repository::open(root).ok()?;
    let base = find_non_symbolic_branch_ref(&repo, base_ref)?;
    let head = find_non_symbolic_branch_ref(&repo, head_ref)?;
    if base == head {
        return None;
    }
    Some((base, head))
}

pub fn fetch_pull_request_details(root: &Path, number: u64) -> Result<PullRequestDetails, String> {
    if number == 0 {
        return Err("Invalid pull request number.".to_owned());
    }
    let repo = repository(root)
        .ok_or_else(|| "No supported GitHub origin remote found.".to_owned())?;
    let data = run_graphql_query(&repo, detail_query(), &[], &[("number", number)]).map_err(|_| {
        "GitHub CLI query failed. Check that gh is installed and authenticated for github.com."
            .to_owned()
    })?;
    let mut details = parse_pull_request_details(&data, &repo)
        .ok_or_else(|| "Pull request details were incomplete or unavailable.".to_owned())?;
    for file in &mut details.files {
        file.local_available = crate::git_branch_compare::resolve_compared_worktree_file(
            root,
            root,
            Path::new(&file.path),
        )
        .is_some();
    }
    if !details.head_is_same_repo {
        details.compare_hint = Some(FORK_COMPARE_HINT);
    } else if let Some(refs) = resolve_pr_compare_refs(root, &details.base_ref, &details.head_ref) {
        details.compare_refs = Some(refs);
    } else {
        details.compare_hint = Some(MISSING_REF_COMPARE_HINT);
    }
    Ok(details)
}

#[cfg(test)]
mod detail_tests {
    use super::*;
    use serde_json::json;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn detail_query_uses_variables_only() {
        let query = detail_query();
        assert!(query.contains("$owner:String!,$name:String!,$number:Int!"));
        assert!(query.contains("pullRequest(number:$number)"));
        assert!(query.contains("statusCheckRollup"));
    }

    #[test]
    fn parse_pull_request_details_parses_body_decision_stats_and_checks() {
        let payload = json!({
            "pullRequest": {
                "number": 77,
                "title": "Align\nPR details\u{0007}",
                "state": "OPEN",
                "isDraft": false,
                "mergeable": "CONFLICTING",
                "body": "Line 1\r\nLine 2\u{0000}\n\tIndented",
                "reviewDecision": "CHANGES_REQUESTED",
                "additions": 120,
                "deletions": 14,
                "changedFiles": 5,
                "headRefName": "feat/pr-details",
                "baseRefName": "main",
                "headRepository": {"nameWithOwner": "Owner/Repo"},
                "author": {"login": "bob"},
                "files": {
                    "nodes": [
                        {"path": "src/main.rs", "additions": 10, "deletions": 2, "changeType": "MODIFIED"},
                        {"path": "../escape.rs", "additions": 1, "deletions": 0, "changeType": "ADDED"},
                        {"path": "docs/notes.md", "additions": 5, "deletions": 0, "changeType": "ADDED"}
                    ]
                },
                "commits": {
                    "nodes": [{
                        "commit": {
                            "statusCheckRollup": {
                                "state": "FAILURE",
                                "contexts": {
                                    "nodes": [
                                        {
                                            "__typename": "CheckRun",
                                            "name": "zeta-pass",
                                            "status": "COMPLETED",
                                            "conclusion": "SUCCESS",
                                            "detailsUrl": "https://github.com/owner/repo/actions/runs/1"
                                        },
                                        {
                                            "__typename": "StatusContext",
                                            "context": "alpha-legacy",
                                            "state": "ERROR",
                                            "targetUrl": "javascript:alert(1)"
                                        },
                                        {
                                            "__typename": "CheckRun",
                                            "name": "beta-running",
                                            "status": "IN_PROGRESS",
                                            "conclusion": null,
                                            "detailsUrl": "https://user:pass@ci.example.com/run/2"
                                        },
                                        {
                                            "__typename": "CheckRun",
                                            "name": "clippy",
                                            "status": "COMPLETED",
                                            "conclusion": "TIMED_OUT",
                                            "detailsUrl": "https://ci.example.com/run/3"
                                        }
                                    ]
                                }
                            }
                        }
                    }]
                }
            }
        });
        let details = parse_pull_request_details(&payload, "owner/repo").unwrap();
        assert_eq!(details.number, 77);
        assert_eq!(details.title, "Align PR details");
        assert_eq!(details.state, State::Failed);
        assert_eq!(details.mergeable, MergeableState::Conflicting);
        assert_eq!(details.url, "https://github.com/owner/repo/pull/77");
        assert_eq!(details.body, "Line 1\nLine 2\n\tIndented");
        assert_eq!(details.review_decision, Some(ReviewDecision::ChangesRequested));
        assert_eq!((details.additions, details.deletions, details.changed_files), (120, 14, 5));
        assert_eq!(details.files.len(), 2);
        assert_eq!(details.files[0].path, "src/main.rs");
        assert_eq!(details.files[0].change_type, "M");
        assert_eq!((details.files[0].additions, details.files[0].deletions), (10, 2));
        assert_eq!(details.files[1].path, "docs/notes.md");
        assert_eq!(details.files[1].change_type, "A");
        assert_eq!(details.checks.len(), 4);
        assert_eq!(details.checks[0].name, "alpha-legacy");
        assert_eq!(details.checks[0].group, CheckGroup::Failing);
        assert_eq!(details.checks[0].status_label, "Error");
        assert_eq!(details.checks[0].url, None);
        assert_eq!(details.checks[1].name, "clippy");
        assert_eq!(details.checks[1].group, CheckGroup::Failing);
        assert_eq!(details.checks[1].status_label, "Timed Out");
        assert_eq!(
            details.checks[1].url.as_deref(),
            Some("https://ci.example.com/run/3")
        );
        assert_eq!(details.checks[2].name, "beta-running");
        assert_eq!(details.checks[2].group, CheckGroup::InProgress);
        assert_eq!(details.checks[2].url, None);
        assert_eq!(details.checks[3].name, "zeta-pass");
        assert_eq!(details.checks[3].group, CheckGroup::Successful);
    }

    #[test]
    fn resolve_pr_compare_refs_prefers_origin_and_rejects_invalid_names() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("alera_pr_compare_{stamp}"));
        std::fs::create_dir_all(&dir).unwrap();
        let repo = git2::Repository::init(&dir).unwrap();
        let sig = git2::Signature::now("Test", "test@example.com").unwrap();
        let tree_id = repo.index().unwrap().write_tree().unwrap();
        let tree = repo.find_tree(tree_id).unwrap();
        let commit_id = repo
            .commit(Some("refs/heads/main"), &sig, &sig, "init", &tree, &[])
            .unwrap();
        repo.reference("refs/heads/feature", commit_id, true, "feature")
            .unwrap();
        repo.reference("refs/remotes/origin/main", commit_id, true, "origin main")
            .unwrap();

        let refs = resolve_pr_compare_refs(&dir, "main", "feature").unwrap();
        assert_eq!(
            refs,
            (
                "refs/remotes/origin/main".to_owned(),
                "refs/heads/feature".to_owned()
            )
        );
        assert!(resolve_pr_compare_refs(&dir, "main", "main").is_none());
        assert!(resolve_pr_compare_refs(&dir, "../main", "feature").is_none());
        assert!(resolve_pr_compare_refs(&dir, "main", "missing").is_none());

        drop(tree);
        drop(repo);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
