//! Hosted reviews scoped to the registered workspace's Git origin.
use super::*;
use alera_core::runtime::WorkspaceStatus;
use serde::Deserialize;
use std::{process::Stdio, time::Duration};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[path = "mobile_workspace_git_hosted_review_binding.rs"]
mod binding;
#[path = "mobile_workspace_git_hosted_review_content.rs"]
mod content;
pub(super) async fn set_binding(store: &RuntimeStore, payload: &Value) -> HostResult<Value> {
    binding::write(store, payload).await
}
pub(super) async fn toggle_task(store: &RuntimeStore, payload: &Value) -> HostResult<Value> {
    content::toggle_task(store, payload).await
}
pub(super) async fn open_native_diff(store: &RuntimeStore, payload: &Value) -> HostResult<Value> {
    content::open_native_diff(store, payload).await
}
pub(super) async fn read_content(store: &RuntimeStore, payload: &Value) -> HostResult<Value> {
    content::read(store, payload).await
}
pub(super) async fn write_comment(store: &RuntimeStore, payload: &Value) -> HostResult<Value> {
    content::write_comment(store, payload).await
}
pub(super) async fn read_comment_page(store: &RuntimeStore, payload: &Value) -> HostResult<Value> {
    content::read_comment_page(store, payload).await
}

const LIMIT: usize = 30;
const CHECK_LIMIT: usize = 100;
const OUTPUT_LIMIT: u64 = 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(25);
const FIELDS: &str = "number,title,state,isDraft,url,author,baseRefName,headRefName,headRefOid,baseRefOid,mergeable,isCrossRepository";
static READ_GATE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(3);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Request {
    workspace_id: String,
    number: Option<u64>,
    expected_repository: Option<String>,
}

fn unavailable() -> HostError {
    HostError::state(
        "Hosted review unavailable. Check the Host GitHub CLI, credentials and network.",
    )
}
fn malformed() -> HostError {
    HostError::state("The Host received an invalid hosted review response.")
}
fn github_repository(remote: &str) -> Option<String> {
    let path = remote
        .strip_prefix("https://github.com/")
        .or_else(|| remote.strip_prefix("git@github.com:"))
        .or_else(|| remote.strip_prefix("ssh://git@github.com/"))?;
    let path = path.strip_suffix(".git").unwrap_or(path);
    let parts: Vec<_> = path.split('/').collect();
    if parts.len() != 2
        || parts.iter().any(|p| {
            p.is_empty()
                || *p == "."
                || *p == ".."
                || p.len() > 100
                || !p
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        })
    {
        return None;
    }
    Some(path.to_ascii_lowercase())
}
#[derive(PartialEq, Eq)]
struct Scope {
    root: PathBuf,
    repository: String,
    branch: Option<String>,
}
async fn scope(store: &RuntimeStore, workspace: &Workspace) -> HostResult<Scope> {
    if workspace.status != WorkspaceStatus::Active || workspace.archived_at.is_some() {
        return Err(HostError::state("Select an active workspace."));
    }
    let path = workspace.path.clone();
    let roots = known_mobile_git_read_roots(store, &path).await?;
    spawn_blocking_workspace("Hosted review repository", move || {
        let root = open_mobile_git_read_root(&path, roots)?;
        let repo = open_mobile_git_repository(root.canonical_path())?;
        let remote = repo
            .find_remote("origin")
            .map_err(|_| HostError::state("The workspace has no Git origin."))?;
        let repository = remote
            .url()
            .ok()
            .and_then(github_repository)
            .ok_or_else(|| {
                HostError::state("Mobile hosted reviews currently support github.com origins only.")
            })?;
        let branch = repo
            .head()
            .ok()
            .filter(|h| h.is_branch())
            .and_then(|h| h.shorthand().ok().map(str::to_owned));
        Ok(Scope {
            root: root.canonical_path().to_path_buf(),
            repository,
            branch,
        })
    })
    .await
}

fn bounded_text(value: &Value, max: usize) -> HostResult<String> {
    let raw = value.as_str().ok_or_else(malformed)?;
    if raw.len() > max || raw.contains('\0') {
        return Err(malformed());
    }
    Ok(raw.to_owned())
}
fn sha(value: &Value) -> HostResult<String> {
    let raw = bounded_text(value, 40)?;
    if raw.len() != 40 || !raw.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(malformed());
    }
    Ok(raw.to_ascii_lowercase())
}
fn review(value: &Value, repository: &str, detail: bool) -> HostResult<Value> {
    let number = value["number"]
        .as_u64()
        .filter(|n| *n > 0 && *n <= i32::MAX as u64)
        .ok_or_else(malformed)?;
    let url = format!("https://github.com/{repository}/pull/{number}");
    if !value["url"]
        .as_str()
        .is_some_and(|s| s.eq_ignore_ascii_case(&url))
    {
        return Err(malformed());
    }
    let state = match (value["state"].as_str(), value["isDraft"].as_bool()) {
        (Some("OPEN"), Some(true)) => "draft",
        (Some("OPEN"), Some(false)) => "open",
        (Some("MERGED"), Some(_)) => "merged",
        (Some("CLOSED"), Some(_)) => "closed",
        _ => return Err(malformed()),
    };
    let author = value["author"]["login"]
        .as_str()
        .filter(|a| a.len() <= 256)
        .unwrap_or("");
    let mut result = json!({
        "number": number, "url": url, "state": state,
        "title": bounded_text(&value["title"], 4096)?,
        "author": author, "baseBranch": bounded_text(&value["baseRefName"], 1024)?,
        "headBranch": bounded_text(&value["headRefName"], 1024)?,
        "headSha": sha(&value["headRefOid"])?,
        "baseSha": sha(&value["baseRefOid"])?,
        "sameRepository": !value["isCrossRepository"].as_bool().ok_or_else(malformed)?,
        "mergeable": match value["mergeable"].as_str() { Some("MERGEABLE") => "mergeable", Some("CONFLICTING") => "conflicting", _ => "unknown" },
    });
    if detail {
        let body = value["body"].as_str().ok_or_else(malformed)?;
        let clipped: String = body.chars().take(12000).collect();
        result["bodyTruncated"] = json!(clipped.len() < body.len());
        result["body"] = json!(clipped);
        let checks = value["statusCheckRollup"]
            .as_array()
            .ok_or_else(malformed)?;
        let mut rows = Vec::new();
        for check in checks.iter().take(CHECK_LIMIT) {
            let (name, status, conclusion) = match check["__typename"].as_str() {
                Some("CheckRun") => (
                    bounded_text(&check["name"], 1024)?,
                    bounded_text(&check["status"], 64)?,
                    check["conclusion"].as_str().unwrap_or("").to_owned(),
                ),
                Some("StatusContext") => (
                    bounded_text(&check["context"], 1024)?,
                    match check["state"].as_str() {
                        Some("PENDING" | "EXPECTED") => "IN_PROGRESS",
                        Some("SUCCESS" | "FAILURE" | "ERROR") => "COMPLETED",
                        _ => "UNKNOWN",
                    }
                    .to_owned(),
                    bounded_text(&check["state"], 64)?,
                ),
                _ => return Err(malformed()),
            };
            if conclusion.len() > 64 {
                return Err(malformed());
            }
            rows.push(json!({"name": name, "status": status, "conclusion": conclusion}));
        }
        result["checks"] = json!(rows);
        result["checksTruncated"] = json!(checks.len() > CHECK_LIMIT);
    }
    Ok(result)
}

async fn query(scope: &Scope, number: Option<u64>) -> HostResult<Value> {
    let mut args = vec!["pr".to_owned()];
    if let Some(number) = number {
        args.extend(["view".to_owned(), number.to_string()]);
    } else {
        args.extend([
            "list".to_owned(),
            "--state".into(),
            "open".into(),
            "--limit".into(),
            LIMIT.to_string(),
        ]);
    }
    let fields = if number.is_some() {
        format!("{FIELDS},body,statusCheckRollup")
    } else {
        FIELDS.to_owned()
    };
    args.extend([
        "--repo".to_owned(),
        format!("github.com/{}", scope.repository),
        "--json".into(),
        fields,
    ]);
    run_gh_json(scope, args).await
}

async fn run_gh_json(scope: &Scope, args: Vec<String>) -> HostResult<Value> {
    run_gh_json_input(scope, args, None).await
}

async fn run_gh_json_input(
    scope: &Scope,
    args: Vec<String>,
    input: Option<Vec<u8>>,
) -> HostResult<Value> {
    let _permit = READ_GATE
        .try_acquire()
        .map_err(|_| HostError::state("Hosted review reads are busy. Try again."))?;
    let mut command = alera_core::child_process::windowless_async_command("gh");
    command
        .args(args)
        .current_dir(&scope.root)
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .env("GH_NO_EXTENSION_UPDATE_NOTIFIER", "1")
        .kill_on_drop(true);
    #[cfg(unix)]
    command.process_group(0);
    let mut child = command
        .spawn()
        .map_err(|_| HostError::state("GitHub CLI is unavailable on the Host."))?;
    let mut stdout = child
        .stdout
        .take()
        .ok_or_else(unavailable)?
        .take(OUTPUT_LIMIT + 1);
    let operation = async {
        if let Some(input) = input {
            let mut stdin = child.stdin.take().ok_or_else(unavailable)?;
            stdin.write_all(&input).await.map_err(|_| unavailable())?;
            stdin.shutdown().await.map_err(|_| unavailable())?;
        }
        let mut bytes = Vec::new();
        stdout
            .read_to_end(&mut bytes)
            .await
            .map_err(|_| unavailable())?;
        if bytes.len() as u64 > OUTPUT_LIMIT {
            return Err(HostError::state(
                "Hosted review response exceeded its size limit.",
            ));
        }
        if !child.wait().await.map_err(|_| unavailable())?.success() {
            return Err(unavailable());
        }
        serde_json::from_slice(&bytes).map_err(|_| malformed())
    };
    match tokio::time::timeout(TIMEOUT, operation).await {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(error)) => {
            crate::ai_commit_commands::terminate_agent_process_tree(&mut child).await;
            Err(error)
        }
        Err(_) => {
            crate::ai_commit_commands::terminate_agent_process_tree(&mut child).await;
            Err(HostError::timeout("Hosted review query timed out."))
        }
    }
}

pub(super) async fn read(store: &RuntimeStore, payload: &Value) -> HostResult<Value> {
    let request: Request = serde_json::from_value(payload.clone())
        .map_err(|_| HostError::format("Invalid hosted review request."))?;
    if request.workspace_id.is_empty()
        || request.workspace_id.len() > 1024
        || request.number.is_some() != request.expected_repository.is_some()
        || request
            .number
            .is_some_and(|n| n == 0 || n > i32::MAX as u64)
    {
        return Err(HostError::format("Invalid hosted review selection."));
    }
    let workspace = workspace_for_mobile_file_request(store, payload).await?;
    let initial = scope(store, &workspace).await?;
    if request
        .expected_repository
        .as_ref()
        .is_some_and(|r| r != &initial.repository)
    {
        return Err(HostError::state(
            "Repository changed. Refresh hosted reviews.",
        ));
    }
    let raw = query(&initial, request.number).await?;
    let current = workspace_for_mobile_file_request(store, payload).await?;
    if current.instance_id != workspace.instance_id || scope(store, &current).await? != initial {
        return Err(HostError::state(
            "Workspace changed. Refresh hosted reviews.",
        ));
    }
    let mut result = json!({"workspaceId": workspace.id, "repository": initial.repository, "branch": initial.branch});
    if let Some(number) = request.number {
        let value = review(&raw, &initial.repository, true)?;
        if value["number"].as_u64() != Some(number) {
            return Err(malformed());
        }
        result["review"] = value;
    } else {
        let items = raw.as_array().ok_or_else(malformed)?;
        if items.len() > LIMIT {
            return Err(malformed());
        }
        let reviews: Vec<_> = items
            .iter()
            .map(|v| review(v, &initial.repository, false))
            .collect::<HostResult<_>>()?;
        let linked = store
            .find_linked_review(&workspace.id)
            .await
            .map_err(|_| unavailable())?;
        let linked_number = linked
            .as_ref()
            .filter(|link| !link.dismissed)
            .and_then(|link| binding::number_for(link, &initial.repository));
        let candidate = if linked_number.is_none() {
            binding::detect(&initial).await?
        } else {
            None
        };
        let (detected, dismissed) =
            binding::detected_number(candidate.as_ref(), linked.as_ref(), &initial);
        let current = workspace_for_mobile_file_request(store, payload).await?;
        if current.instance_id != workspace.instance_id
            || scope(store, &current).await? != initial
            || store
                .find_linked_review(&workspace.id)
                .await
                .map_err(|_| unavailable())?
                != linked
        {
            return Err(HostError::state(
                "Workspace or linked review changed. Refresh pull requests.",
            ));
        }
        result["binding"] = json!(linked);
        result["detectedNumber"] = json!(detected);
        result["dismissedNumber"] = json!(dismissed);
        result["reviews"] = json!(reviews);
        result["limited"] = json!(items.len() == LIMIT);
        result["linkedNumber"] = json!(linked_number);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosted_review_repository_rejects_untrusted_remote_forms() {
        for url in [
            "https://github.com/Owner/Repo.git",
            "git@github.com:Owner/Repo",
            "ssh://git@github.com/Owner/Repo.git",
        ] {
            assert_eq!(github_repository(url).as_deref(), Some("owner/repo"));
        }
        for url in [
            "https://github.com.evil.test/a/b",
            "https://user:secret@github.com/a/b",
            "https://github.com/a/b?x=1",
            "git@github.com:../repo",
            "https://gitlab.com/a/b",
            "https://github.com/a/b/c",
        ] {
            assert!(github_repository(url).is_none());
        }
    }

    fn fixture() -> Value {
        json!({"number":7,"url":"https://github.com/owner/repo/pull/7","state":"OPEN","isDraft":true,
            "title":"Review","author":{"login":"author"},"baseRefName":"main","headRefName":"feature",
            "headRefOid":"a".repeat(40),"baseRefOid":"b".repeat(40),"mergeable":"MERGEABLE","isCrossRepository":false,"body":"Details",
            "statusCheckRollup":[{"__typename":"CheckRun","name":"build","status":"COMPLETED","conclusion":"SUCCESS"},
                {"__typename":"StatusContext","context":"test","state":"PENDING"}]})
    }

    #[test]
    fn hosted_review_projection_checks_exact_identity_and_ci() {
        let mut raw = fixture();
        let value = review(&raw, "owner/repo", true).unwrap();
        assert_eq!(value["state"], "draft");
        assert_eq!(value["sameRepository"], true);
        raw["isCrossRepository"] = json!(true);
        assert_eq!(
            review(&raw, "owner/repo", true).unwrap()["sameRepository"],
            false
        );
        assert_eq!(value["checks"][0]["conclusion"], "SUCCESS");
        assert_eq!(value["checks"][1]["status"], "IN_PROGRESS");
        assert!(review(&raw, "other/repo", true).is_err());
        raw["headRefOid"] = json!("bad");
        assert!(review(&raw, "owner/repo", false).is_err());
        let mut raw = fixture();
        raw["statusCheckRollup"] = json!([{"__typename":"Unknown"}]);
        assert!(review(&raw, "owner/repo", true).is_err());
    }
}
