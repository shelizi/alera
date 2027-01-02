//! Compact read-only GitHub PR snapshots for the workspace sidebar.
//! A repository batch uses GraphQL variables for branch names, not query text.
use std::{collections::{BTreeMap, BTreeSet, HashMap}, io::{self, Read}, path::{Path, PathBuf}, process::Stdio, time::Duration};
use serde_json::Value;

#[path = "pull_request_details.rs"]
mod details;
pub use details::{
    fetch_pull_request_details, resolve_pr_compare_refs, CheckGroup, MergeableState,
    PullRequestChangedFile, PullRequestCheck, PullRequestDetails, ReviewDecision,
    FORK_COMPARE_HINT, MISSING_REF_COMPARE_HINT,
};
#[path = "pull_request_comments.rs"]
mod comments;
pub use comments::{
    fetch_pull_request_comments, format_comment_timestamp, parse_pull_request_comments,
    CommentKind, PullRequestComment,
};
#[path = "pull_request_actions.rs"]
mod actions;
pub use actions::{
    build_close_args, build_comment_args, build_create_args, build_draft_toggle_args,
    build_edit_args, build_merge_args, close_pull_request, create_pull_request,
    edit_pull_request, merge_pull_request, parse_created_pr_number, post_pull_request_comment,
    set_pull_request_draft, validate_comment_body, validate_pr_body_optional,
    validate_pr_branch_name, validate_pr_title, MergeMethod, MAX_PR_COMMENT_SUBMIT_BYTES,
};

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Target {
    pub root: PathBuf,
    pub path: PathBuf,
    pub branch: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State { Draft, Ready, Running, Failed, Merged, Closed, Unknown }

impl State {
    pub fn label(self) -> &'static str {
        match self { Self::Draft => "Draft", Self::Ready => "Ready", Self::Running => "Running",
            Self::Failed => "Failed", Self::Merged => "Merged", Self::Closed => "Closed", Self::Unknown => "Unknown" }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    pub number: u64,
    pub sha: String,
    pub state: State,
    pub failed: bool,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Observation {
    pub target: Target,
    pub repository: String,
    pub summary: Option<Summary>,
    /// The last read failed, so this is what was known before it.
    pub stale: bool,
}

pub type Snapshot = HashMap<PathBuf, Observation>;

/// First observation is a baseline. Never notify repeatedly on the same failed
/// head, and never treat a failed network request as a successful recovery.
pub fn new_failure(previous: Option<&Observation>, current: &Observation) -> bool {
    let Some(old) = previous.filter(|old| old.target == current.target && old.repository == current.repository) else { return false; };
    let Some(new) = current.summary.as_ref().filter(|s| s.failed) else { return false; };
    !old.summary.as_ref().is_some_and(|s| s.failed && s.number == new.number && s.sha == new.sha)
}

pub(super) fn github_repository(remote: &str) -> Option<String> {
    let path = remote.strip_prefix("https://github.com/")
        .or_else(|| remote.strip_prefix("git@github.com:"))
        .or_else(|| remote.strip_prefix("ssh://git@github.com/"))?;
    let path = path.strip_suffix(".git").unwrap_or(path);
    let parts: Vec<_> = path.split('/').collect();
    if parts.len() != 2 || parts.iter().any(|part| part.is_empty() || *part == "." || *part == ".."
        || part.len() > 100 || !part.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))) {
        return None;
    }
    Some(path.to_ascii_lowercase())
}

fn repository(root: &Path) -> Option<String> {
    let repo = git2::Repository::open(root).ok()?;
    let remote = repo.find_remote("origin").ok()?;
    github_repository(remote.url().ok()?)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PullRequestFilter {
    #[default]
    Open,
    Closed,
    All,
}

impl PullRequestFilter {
    pub const ALL: [Self; 3] = [Self::Open, Self::Closed, Self::All];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Open => "Open",
            Self::Closed => "Closed",
            Self::All => "All",
        }
    }

    const fn graphql_states(self) -> &'static str {
        match self {
            Self::Open => "[OPEN]",
            Self::Closed => "[CLOSED,MERGED]",
            Self::All => "[OPEN,CLOSED,MERGED]",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PullRequestListItem {
    pub number: u64,
    pub title: String,
    pub state: State,
    pub author: String,
    pub head_ref: String,
    pub base_ref: String,
    pub is_draft: bool,
    pub url: String,
    pub head_is_same_repo: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PullRequestListResult {
    pub repository: String,
    pub items: Vec<PullRequestListItem>,
}

pub fn is_current_branch_pr(item: &PullRequestListItem, current_branch: Option<&str>) -> bool {
    let Some(branch) = current_branch.filter(|name| !name.is_empty() && *name != "HEAD") else {
        return false;
    };
    item.head_is_same_repo && item.head_ref == branch
}

pub fn filter_and_sort_pull_requests<'a>(
    items: &'a [PullRequestListItem],
    query: &str,
    current_branch: Option<&str>,
) -> Vec<(&'a PullRequestListItem, bool)> {
    let needle = query.trim().to_ascii_lowercase();
    let number_needle = needle.strip_prefix('#').unwrap_or(&needle);
    let mut matched: Vec<(&PullRequestListItem, bool)> = items
        .iter()
        .filter(|item| {
            if needle.is_empty() {
                return true;
            }
            let number_text = item.number.to_string();
            number_text.contains(number_needle)
                || item.title.to_ascii_lowercase().contains(&needle)
                || item.author.to_ascii_lowercase().contains(&needle)
                || item.head_ref.to_ascii_lowercase().contains(&needle)
                || item.base_ref.to_ascii_lowercase().contains(&needle)
        })
        .map(|item| (item, is_current_branch_pr(item, current_branch)))
        .collect();
    matched.sort_by_key(|(_, is_current)| std::cmp::Reverse(*is_current));
    matched
}

const MAX_LIST_PULL_REQUESTS: usize = 30;
const MAX_PR_TITLE_CHARS: usize = 240;
const MAX_PR_AUTHOR_CHARS: usize = 64;
const MAX_PR_REF_CHARS: usize = 256;

fn sanitize_single_line(raw: &str, max_chars: usize) -> String {
    raw.chars()
        .map(|ch| if matches!(ch, '\n' | '\r' | '\t') { ' ' } else { ch })
        .filter(|ch| !ch.is_control())
        .take(max_chars)
        .collect::<String>()
        .trim()
        .to_owned()
}

fn pr_state(state: &str, is_draft: bool, rollup: Option<&str>) -> Option<(State, bool)> {
    let open = state == "OPEN";
    let failed = open && matches!(rollup, Some("FAILURE" | "ERROR"));
    let mapped = match state {
        "MERGED" => State::Merged,
        "CLOSED" => State::Closed,
        "OPEN" if failed => State::Failed,
        "OPEN" if matches!(rollup, Some("PENDING" | "EXPECTED")) => State::Running,
        "OPEN" if is_draft => State::Draft,
        "OPEN" if matches!(rollup, None | Some("SUCCESS")) => State::Ready,
        "OPEN" => State::Unknown,
        _ => return None,
    };
    Some((mapped, failed))
}

fn summary(node: &Value, repository: &str, branch: &str) -> Option<Summary> {
    if node["headRefName"].as_str()? != branch ||
        !node["headRepository"]["nameWithOwner"].as_str()?.eq_ignore_ascii_case(repository) {
        return None;
    }
    let number = node["number"].as_u64().filter(|n| *n > 0)?;
    let sha = node["headRefOid"].as_str()?.to_owned();
    if sha.len() != 40 || !sha.bytes().all(|b| b.is_ascii_hexdigit()) { return None; }
    let rollup = node["commits"]["nodes"].as_array().and_then(|nodes| nodes.first())
        .and_then(|node| node["commit"]["statusCheckRollup"]["state"].as_str());
    let (state, failed) = pr_state(node["state"].as_str()?, node["isDraft"] == true, rollup)?;
    Some(Summary { number, sha, state, failed, url: format!("https://github.com/{repository}/pull/{number}") })
}

fn list_query(filter: PullRequestFilter) -> String {
    format!(
        "query($owner:String!,$name:String!){{repository(owner:$owner,name:$name){{pullRequests(first:{MAX_LIST_PULL_REQUESTS},states:{},orderBy:{{field:UPDATED_AT,direction:DESC}}){{nodes{{number title state isDraft headRefName baseRefName headRepository{{nameWithOwner}} author{{login}} commits(last:1){{nodes{{commit{{statusCheckRollup{{state}}}}}}}}}}}}}}}}",
        filter.graphql_states()
    )
}

fn parse_pull_request_list(data: &Value, repository: &str) -> Vec<PullRequestListItem> {
    let Some(nodes) = data["pullRequests"]["nodes"].as_array() else {
        return Vec::new();
    };
    nodes
        .iter()
        .take(MAX_LIST_PULL_REQUESTS)
        .filter_map(|node| {
            let number = node["number"].as_u64().filter(|n| *n > 0)?;
            let title = sanitize_single_line(node["title"].as_str()?, MAX_PR_TITLE_CHARS);
            if title.is_empty() {
                return None;
            }
            let is_draft = node["isDraft"] == true;
            let rollup = node["commits"]["nodes"]
                .as_array()
                .and_then(|items| items.first())
                .and_then(|item| item["commit"]["statusCheckRollup"]["state"].as_str());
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
            Some(PullRequestListItem {
                number,
                title,
                state,
                author,
                head_ref,
                base_ref,
                is_draft,
                url: format!("https://github.com/{repository}/pull/{number}"),
                head_is_same_repo,
            })
        })
        .collect()
}

fn batch_query(branches: &[String], previous: &[u64]) -> String {
    let mut variables = "$owner:String!,$name:String!".to_owned();
    let mut body = String::new();
    for index in 0..branches.len() {
        variables.push_str(&format!(",$branch{index}:String!"));
        body.push_str(&format!("b{index}:pullRequests(first:5,headRefName:$branch{index},states:[OPEN],orderBy:{{field:CREATED_AT,direction:DESC}}){{nodes{{...Status}}}} "));
    }
    for index in 0..previous.len() {
        variables.push_str(&format!(",$number{index}:Int!"));
        body.push_str(&format!("p{index}:pullRequest(number:$number{index}){{...Status}} "));
    }
    format!("query({variables}){{repository(owner:$owner,name:$name){{{body}}}}} fragment Status on PullRequest{{number state isDraft headRefName headRefOid headRepository{{nameWithOwner}} commits(last:1){{nodes{{commit{{statusCheckRollup{{state}}}}}}}}}}")
}

/// The limit of Classic, whose commands go through `cmd.exe`.
const MAX_COMMAND_LENGTH: usize = 8000;
/// Room for the resolved path of `gh`, the fixed arguments and the repository.
const COMMAND_OVERHEAD: usize = 450;
const MAX_TARGETS_PER_REQUEST: usize = 32;

fn command_length(branches: &[String], previous: &[u64]) -> usize {
    let argument = |text: &str| text.encode_utf16().count() + text.matches('"').count() + 3;
    let flag = argument("-f");
    let mut length = COMMAND_OVERHEAD + flag + argument(&format!("query={}", batch_query(branches, previous)));
    for (index, branch) in branches.iter().enumerate() {
        length += flag + argument(&format!("branch{index}={branch}"));
    }
    for (index, number) in previous.iter().enumerate() {
        length += flag + argument(&format!("number{index}={number}"));
    }
    length
}

fn branches_and_numbers(repo: &str, group: &[&Target], old: &Snapshot) -> (Vec<String>, Vec<u64>) {
    let branches = group.iter().map(|t| t.branch.clone()).collect::<BTreeSet<_>>().into_iter().collect();
    let previous = group.iter().filter_map(|t| old.get(&t.path))
        .filter(|o| o.repository == repo && group.iter().any(|t| **t == o.target))
        .filter_map(|o| o.summary.as_ref().map(|s| s.number)).collect::<BTreeSet<_>>().into_iter().collect();
    (branches, previous)
}

/// Targets asked together, by how long their command gets. One that is too long
/// by itself goes alone, so that only it fails.
fn request_groups<'a>(repo: &str, targets: &[&'a Target], old: &Snapshot) -> Vec<Vec<&'a Target>> {
    let mut groups = Vec::new();
    let mut current: Vec<&Target> = Vec::new();
    for &target in targets {
        current.push(target);
        let (branches, previous) = branches_and_numbers(repo, &current, old);
        if current.len() > 1
            && (current.len() > MAX_TARGETS_PER_REQUEST
                || command_length(&branches, &previous) > MAX_COMMAND_LENGTH)
        {
            current.pop();
            groups.push(std::mem::replace(&mut current, vec![target]));
        }
    }
    if !current.is_empty() {
        groups.push(current);
    }
    groups
}

fn keep_as_stale(updates: &mut Snapshot, target: &Target, repo: &str, old: &Snapshot) {
    let Some(prior) = old.get(&target.path).filter(|o| o.target == *target && o.repository == repo) else { return; };
    updates.insert(target.path.clone(), Observation { stale: true, ..prior.clone() });
}

fn run_graphql_query(
    repository: &str,
    query: &str,
    string_vars: &[(&str, &str)],
    int_vars: &[(&str, u64)],
) -> io::Result<Value> {
    let (owner, name) = repository.split_once('/').ok_or_else(|| io::Error::other("Invalid repository"))?;
    let mut command = alera_core::child_process::windowless_command("gh");
    command.args(["api", "graphql", "--hostname", "github.com", "-f"])
        .arg(format!("owner={owner}")).arg("-f").arg(format!("name={name}"))
        .arg("-f").arg(format!("query={query}"))
        .env("GH_PROMPT_DISABLED", "1").env("GH_NO_UPDATE_NOTIFIER", "1")
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    for (key, value) in string_vars { command.arg("-f").arg(format!("{key}={value}")); }
    for (key, value) in int_vars { command.arg("-F").arg(format!("{key}={value}")); }
    let mut child = command.spawn()?;
    let stdout = child.stdout.take().ok_or_else(|| io::Error::other("GitHub CLI pipe missing"))?;
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        stdout.take(2 * 1024 * 1024 + 1).read_to_end(&mut bytes)?;
        Ok::<_, io::Error>(bytes)
    });
    let exit = crate::runtime_bridge::wait_with_timeout(&mut child, Duration::from_secs(15));
    let bytes = reader.join().map_err(|_| io::Error::other("GitHub CLI reader failed"))??;
    if !exit?.success() || bytes.len() > 2 * 1024 * 1024 { return Err(io::Error::other("GitHub status unavailable")); }
    let payload: Value = serde_json::from_slice(&bytes).map_err(io::Error::other)?;
    if payload.get("errors").is_some() || !payload["data"]["repository"].is_object() {
        return Err(io::Error::other("GitHub status incomplete"));
    }
    Ok(payload["data"]["repository"].clone())
}

fn request(repository: &str, branches: &[String], previous: &[u64]) -> io::Result<Value> {
    let query = batch_query(branches, previous);
    let branch_keys: Vec<_> = (0..branches.len()).map(|index| format!("branch{index}")).collect();
    let number_keys: Vec<_> = (0..previous.len()).map(|index| format!("number{index}")).collect();
    let string_vars: Vec<_> = branch_keys
        .iter()
        .zip(branches.iter())
        .map(|(key, value)| (key.as_str(), value.as_str()))
        .collect();
    let int_vars: Vec<_> = number_keys
        .iter()
        .zip(previous.iter())
        .map(|(key, value)| (key.as_str(), *value))
        .collect();
    run_graphql_query(repository, &query, &string_vars, &int_vars)
}

pub fn list_pull_requests(
    root: &Path,
    filter: PullRequestFilter,
) -> Result<PullRequestListResult, String> {
    let repo = repository(root)
        .ok_or_else(|| "No supported GitHub origin remote found.".to_owned())?;
    let data = run_graphql_query(&repo, &list_query(filter), &[], &[]).map_err(|_| {
        "GitHub CLI query failed. Check that gh is installed and authenticated for github.com."
            .to_owned()
    })?;
    let items = parse_pull_request_list(&data, &repo);
    Ok(PullRequestListResult {
        repository: repo,
        items,
    })
}

pub struct Refresh {
    /// A failed read only marks the prior observation as stale.
    pub updates: Snapshot,
    pub errors: usize,
    pub repositories: usize,
}

pub fn refresh(targets: &[Target], old: &Snapshot) -> Refresh {
    let mut result = Refresh { updates: Snapshot::new(), errors: 0, repositories: 0 };
    let mut groups: BTreeMap<PathBuf, Vec<&Target>> = BTreeMap::new();
    for target in targets { groups.entry(target.root.clone()).or_default().push(target); }
    for (root, targets) in groups {
        let Some(repo) = repository(&root) else { continue; };
        result.repositories += 1;
        // Each GraphQL request has bounded aliases and a bounded command line.
        for group in request_groups(&repo, &targets, old) {
            let (branches, previous) = branches_and_numbers(&repo, &group, old);
            let Ok(data) = request(&repo,&branches,&previous) else {
                result.errors += 1;
                for target in &group { keep_as_stale(&mut result.updates, target, &repo, old); }
                continue;
            };
            for target in group {
                let index = branches.iter().position(|branch| *branch == target.branch).unwrap();
                let key = format!("b{index}");
                let Some(nodes) = data[&key]["nodes"].as_array() else {
                    result.errors += 1;
                    keep_as_stale(&mut result.updates, target, &repo, old);
                    continue;
                };
                let mut found = nodes.iter().find_map(|node| summary(node,&repo,&target.branch));
                if found.is_none() {
                    if let Some(prior) = old.get(&target.path).filter(|o| o.target == **target && o.repository == repo)
                        .and_then(|o| o.summary.as_ref()) {
                        if let Some(index) = previous.iter().position(|number| *number == prior.number) {
                            found = summary(&data[format!("p{index}")], &repo, &target.branch);
                        }
                    }
                }
                result.updates.insert(target.path.clone(), Observation { target: (*target).clone(), repository: repo.clone(), summary: found, stale: false });
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn node(state: &str, rollup: &str) -> Value {
        json!({"number":12,"state":state,"isDraft":false,"headRefName":"feature","headRefOid":"0123456789abcdef0123456789abcdef01234567",
            "headRepository":{"nameWithOwner":"owner/repo"},"commits":{"nodes":[{"commit":{"statusCheckRollup":{"state":rollup}}}]}})
    }
    #[test]
    fn compact_states_and_fork_collision() {
        assert_eq!(summary(&node("OPEN","PENDING"),"owner/repo","feature").unwrap().state,State::Running);
        assert_eq!(summary(&node("OPEN","FAILURE"),"owner/repo","feature").unwrap().state,State::Failed);
        assert_eq!(summary(&node("MERGED","FAILURE"),"owner/repo","feature").unwrap().state,State::Merged);
        assert!(!summary(&node("CLOSED","FAILURE"),"owner/repo","feature").unwrap().failed);
        assert!(summary(&node("OPEN","SUCCESS"),"other/repo","feature").is_none());
        assert!(summary(&node("OPEN","SUCCESS"),"owner/repo","other").is_none());
    }
    #[test]
    fn failure_transition_baselines_and_deduplicates() {
        let target = Target { root:"repo".into(),path:"workspace".into(),branch:"feature".into() };
        let observation = |rollup| Observation {target:target.clone(),repository:"owner/repo".into(),summary:summary(&node("OPEN",rollup),"owner/repo","feature"),stale:false};
        let running = observation("PENDING"); let failed = observation("FAILURE");
        assert!(!new_failure(None,&failed));
        assert!(new_failure(Some(&running),&failed));
        assert!(!new_failure(Some(&failed),&failed));
        assert!(new_failure(Some(&running),&failed));
    }
    #[test]
    fn only_exact_github_remotes_and_variable_query() {
        assert_eq!(github_repository("git@github.com:Owner/Repo.git").as_deref(),Some("owner/repo"));
        assert!(github_repository("https://token@github.com/owner/repo").is_none());
        assert!(github_repository("https://github.com/owner/repo?token=x").is_none());
        let query=batch_query(&["feature/injection".into()],&[12]);
        assert!(query.contains("$branch0:String!") && query.contains("$number0:Int!"));
        assert!(!query.contains("feature/injection"));
    }

    #[test]
    fn long_branch_names_are_asked_in_several_commands() {
        let targets: Vec<Target> = (0..80).map(|index| Target {
            root: "repo".into(),
            path: format!("workspace-{index}").into(),
            branch: format!("feat/{}{index}", "long-".repeat(if index % 2 == 0 { 30 } else { 1 })),
        }).collect();
        let all: Vec<&Target> = targets.iter().collect();
        let groups = request_groups("owner/repo", &all, &Snapshot::new());
        assert!(groups.len() > 2);
        assert_eq!(groups.concat(), all);
        for group in &groups {
            let (branches, previous) = branches_and_numbers("owner/repo", group, &Snapshot::new());
            assert!(group.len() <= MAX_TARGETS_PER_REQUEST);
            assert!(command_length(&branches, &previous) <= MAX_COMMAND_LENGTH);
        }
    }

    #[test]
    fn a_failed_read_keeps_the_prior_status_as_stale() {
        let target = Target { root:"repo".into(),path:"workspace".into(),branch:"feature".into() };
        let prior = Observation { target:target.clone(),repository:"owner/repo".into(),
            summary:summary(&node("OPEN","SUCCESS"),"owner/repo","feature"),stale:false };
        let old = Snapshot::from([(target.path.clone(), prior)]);
        let mut updates = Snapshot::new();
        keep_as_stale(&mut updates, &target, "owner/repo", &old);
        assert!(updates[&target.path].stale);
        assert_eq!(updates[&target.path].summary, old[&target.path].summary);
        updates.clear();
        keep_as_stale(&mut updates, &target, "other/repo", &old);
        assert!(updates.is_empty());
    }

    #[test]
    fn list_query_uses_variables_and_requested_states() {
        let open = list_query(PullRequestFilter::Open);
        assert!(open.contains("$owner:String!,$name:String!"));
        assert!(open.contains("states:[OPEN]"));
        assert!(list_query(PullRequestFilter::Closed).contains("states:[CLOSED,MERGED]"));
        assert!(list_query(PullRequestFilter::All).contains("states:[OPEN,CLOSED,MERGED]"));
    }

    #[test]
    fn parse_pull_request_list_validates_states_authors_urls_and_forks() {
        let payload = json!({
            "pullRequests": {
                "nodes": [
                    {
                        "number": 42,
                        "title": "Add\nreview\tlist\u{0007}",
                        "state": "OPEN",
                        "isDraft": false,
                        "headRefName": "feat/pr-list",
                        "baseRefName": "main",
                        "headRepository": {"nameWithOwner": "Owner/Repo"},
                        "author": {"login": "alice"},
                        "commits": {"nodes": [{"commit": {"statusCheckRollup": {"state": "FAILURE"}}}]}
                    },
                    {
                        "number": 43,
                        "title": "Fork draft",
                        "state": "OPEN",
                        "isDraft": true,
                        "headRefName": "patch-1",
                        "baseRefName": "main",
                        "headRepository": {"nameWithOwner": "contrib/repo"},
                        "author": null,
                        "commits": {"nodes": []}
                    },
                    {
                        "number": 0,
                        "title": "Invalid number",
                        "state": "OPEN",
                        "isDraft": false,
                        "headRefName": "bad",
                        "baseRefName": "main"
                    },
                    {
                        "number": 44,
                        "title": "   \n  ",
                        "state": "OPEN",
                        "isDraft": false,
                        "headRefName": "empty-title",
                        "baseRefName": "main"
                    }
                ]
            }
        });
        let items = parse_pull_request_list(&payload, "owner/repo");
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].number, 42);
        assert_eq!(items[0].title, "Add review list");
        assert_eq!(items[0].state, State::Failed);
        assert_eq!(items[0].author, "alice");
        assert_eq!(items[0].url, "https://github.com/owner/repo/pull/42");
        assert!(items[0].head_is_same_repo);
        assert_eq!(items[1].number, 43);
        assert_eq!(items[1].state, State::Draft);
        assert!(items[1].is_draft);
        assert_eq!(items[1].author, "ghost");
        assert!(!items[1].head_is_same_repo);
        assert_eq!(items[1].url, "https://github.com/owner/repo/pull/43");
    }

    #[test]
    fn filter_and_sort_pull_requests_matches_fields_and_pins_current_branch() {
        let make = |number, title: &str, author: &str, head: &str, base: &str, same_repo| {
            PullRequestListItem {
                number,
                title: title.to_owned(),
                state: State::Ready,
                author: author.to_owned(),
                head_ref: head.to_owned(),
                base_ref: base.to_owned(),
                is_draft: false,
                url: format!("https://github.com/owner/repo/pull/{number}"),
                head_is_same_repo: same_repo,
            }
        };
        let items = vec![
            make(10, "Fix sidebar", "alice", "feat/sidebar", "main", true),
            make(11, "Fork polish", "bob", "feat/current", "main", false),
            make(12, "Active work", "carol", "feat/current", "develop", true),
        ];

        let all = filter_and_sort_pull_requests(&items, "", Some("feat/current"));
        assert_eq!(all.iter().map(|(item, _)| item.number).collect::<Vec<_>>(), vec![12, 10, 11]);
        assert!(all[0].1);
        assert!(!all[1].1);
        assert!(!all[2].1);

        let by_number = filter_and_sort_pull_requests(&items, "#10", Some("feat/current"));
        assert_eq!(by_number.iter().map(|(item, _)| item.number).collect::<Vec<_>>(), vec![10]);

        let by_branch = filter_and_sort_pull_requests(&items, "DEVELOP", None);
        assert_eq!(by_branch.iter().map(|(item, _)| item.number).collect::<Vec<_>>(), vec![12]);
        assert!(!by_branch[0].1);
    }
}
