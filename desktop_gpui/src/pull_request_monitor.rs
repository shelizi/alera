//! Compact read-only GitHub PR snapshots for the workspace sidebar.
//! A repository batch uses GraphQL variables for branch names, not query text.
use std::{collections::{BTreeMap, BTreeSet, HashMap}, io::{self, Read}, path::{Path, PathBuf}, process::Stdio, time::Duration};
use serde_json::Value;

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
}

pub type Snapshot = HashMap<PathBuf, Observation>;

/// First observation is a baseline. Never notify repeatedly on the same failed
/// head, and never treat a failed network request as a successful recovery.
pub fn new_failure(previous: Option<&Observation>, current: &Observation) -> bool {
    let Some(old) = previous.filter(|old| old.target == current.target && old.repository == current.repository) else { return false; };
    let Some(new) = current.summary.as_ref().filter(|s| s.failed) else { return false; };
    !old.summary.as_ref().is_some_and(|s| s.failed && s.number == new.number && s.sha == new.sha)
}

fn github_repository(remote: &str) -> Option<String> {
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
    let open = node["state"] == "OPEN";
    let failed = open && matches!(rollup, Some("FAILURE" | "ERROR"));
    let state = match node["state"].as_str()? {
        "MERGED" => State::Merged, "CLOSED" => State::Closed,
        "OPEN" if failed => State::Failed,
        "OPEN" if matches!(rollup, Some("PENDING" | "EXPECTED")) => State::Running,
        "OPEN" if node["isDraft"] == true => State::Draft,
        "OPEN" if matches!(rollup, None | Some("SUCCESS")) => State::Ready,
        "OPEN" => State::Unknown,
        _ => return None,
    };
    Some(Summary { number, sha, state, failed, url: format!("https://github.com/{repository}/pull/{number}") })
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

fn request(repository: &str, branches: &[String], previous: &[u64]) -> io::Result<Value> {
    let (owner, name) = repository.split_once('/').ok_or_else(|| io::Error::other("Invalid repository"))?;
    let mut command = alera_core::child_process::windowless_command("gh");
    command.args(["api", "graphql", "--hostname", "github.com", "-f"])
        .arg(format!("owner={owner}")).arg("-f").arg(format!("name={name}"))
        .arg("-f").arg(format!("query={}",batch_query(branches,previous)))
        .env("GH_PROMPT_DISABLED", "1").env("GH_NO_UPDATE_NOTIFIER", "1")
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    for (index, branch) in branches.iter().enumerate() { command.arg("-f").arg(format!("branch{index}={branch}")); }
    for (index, number) in previous.iter().enumerate() { command.arg("-F").arg(format!("number{index}={number}")); }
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

pub struct Refresh {
    /// Only successful reads replace prior observations.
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
        // Each GraphQL request has bounded aliases. Normally one per repo.
        for group in targets.chunks(32) {
            let branches: Vec<String> = group.iter().map(|t| t.branch.clone()).collect::<BTreeSet<_>>().into_iter().collect();
            let previous: Vec<u64> = group.iter().filter_map(|t| old.get(&t.path))
                .filter(|o| o.repository == repo && group.iter().any(|t| **t == o.target))
                .filter_map(|o| o.summary.as_ref().map(|s| s.number)).collect::<BTreeSet<_>>().into_iter().collect();
            let Ok(data) = request(&repo,&branches,&previous) else { result.errors += 1; continue; };
            for target in group {
                let index = branches.iter().position(|branch| *branch == target.branch).unwrap();
                let key = format!("b{index}");
                let Some(nodes) = data[&key]["nodes"].as_array() else { result.errors += 1; continue; };
                let mut found = nodes.iter().find_map(|node| summary(node,&repo,&target.branch));
                if found.is_none() {
                    if let Some(prior) = old.get(&target.path).filter(|o| o.target == **target && o.repository == repo)
                        .and_then(|o| o.summary.as_ref()) {
                        if let Some(index) = previous.iter().position(|number| *number == prior.number) {
                            found = summary(&data[format!("p{index}")], &repo, &target.branch);
                        }
                    }
                }
                result.updates.insert(target.path.clone(), Observation { target: (*target).clone(), repository: repo.clone(), summary: found });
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
        let observation = |rollup| Observation {target:target.clone(),repository:"owner/repo".into(),summary:summary(&node("OPEN",rollup),"owner/repo","feature")};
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
}
