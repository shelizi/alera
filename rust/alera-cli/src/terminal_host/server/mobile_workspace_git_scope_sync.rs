//! Reviewed synchronization for explicitly selected independent nested roots.
//! Transport uses configured Host Git credentials and only generated arguments.
use super::history::{self, remote};
use super::*;
use std::{process::Stdio, time::Duration};
#[path = "mobile_workspace_git_scope_remote_actions.rs"]
mod remote_actions;

fn unavailable() -> HostError {
    HostError::state("Nested synchronization changed or is unsupported. Refresh and review again.")
}
fn git_error(_: git2::Error) -> HostError {
    unavailable()
}

fn optional_string(payload: &Value, key: &str) -> HostResult<Option<String>> {
    match payload.get(key) {
        Some(Value::Null) => Ok(None),
        Some(Value::String(s)) if !s.is_empty() && s.len() <= 240 => Ok(Some(s.clone())),
        _ => Err(unavailable()),
    }
}

// Hash effective Git configuration, including URL rewrites and credential
// settings, without returning configuration values to a phone.
pub(super) fn configuration(repo: &Repository, remote: &str) -> HostResult<String> {
    let config = repo.config().map_err(git_error)?;
    let mut entries = config.entries(None).map_err(git_error)?;
    let mut digest = Sha256::new();
    let mut size = 0usize;
    let mut count = 0usize;
    let mut urls = 0usize;
    let mut push_urls = 0usize;
    let url_key = format!("remote.{remote}.url");
    let push_key = format!("remote.{remote}.pushurl");
    while let Some(entry) = entries.next() {
        let entry = entry.map_err(git_error)?;
        let name = entry.name().map_err(git_error)?;
        let value = if entry.has_value() {
            entry.value_bytes()
        } else {
            &[]
        };
        count += 1;
        size = size.saturating_add(name.len()).saturating_add(value.len());
        if count > 4096 || size > 2 * 1024 * 1024 {
            return Err(unavailable());
        }
        if name == url_key {
            urls += 1;
        }
        if name == push_key {
            push_urls += 1;
        }
        digest.update((name.len() as u64).to_le_bytes());
        digest.update(name.as_bytes());
        digest.update([u8::from(entry.has_value())]);
        digest.update((value.len() as u64).to_le_bytes());
        digest.update(value);
    }
    if urls != 1 || push_urls > 1 {
        return Err(HostError::state(
            "Nested sync requires one configured fetch URL and at most one push URL.",
        ));
    }
    let local = repo.path().join("config");
    let meta = std::fs::metadata(&local).map_err(|_| unavailable())?;
    if !meta.is_file() || meta.len() > 1024 * 1024 {
        return Err(unavailable());
    }
    digest.update(std::fs::read(local).map_err(|_| unavailable())?);
    Ok(hex::encode(digest.finalize()))
}

pub(super) fn check_namespace(git: &Path, relative: &str, count: &mut usize) -> HostResult<()> {
    if relative.len() > 4096 {
        return Err(unavailable());
    }
    branches::metadata_path(git, relative)?;
    let path = git.join(relative);
    let meta = match std::fs::symlink_metadata(&path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(_) => return Err(unavailable()),
    };
    *count += 1;
    if *count > 8192 {
        return Err(unavailable());
    }
    if meta.is_dir() {
        for entry in std::fs::read_dir(path).map_err(|_| unavailable())? {
            let entry = entry.map_err(|_| unavailable())?;
            let name = entry.file_name().into_string().map_err(|_| unavailable())?;
            check_namespace(git, &format!("{relative}/{name}"), count)?;
        }
    } else if !meta.is_file() {
        return Err(unavailable());
    }
    Ok(())
}

pub(super) fn validate_remote(
    root: &WorkspaceNestedGitRoot,
    repo: &Repository,
    catalog: &Value,
    name: &str,
) -> HostResult<()> {
    branches::branch_name(name)?;
    // Prevent overlapping tracking namespaces (including case-insensitive
    // collisions on Windows). Ordinary named remotes only for writes.
    if name.contains('/')
        || !catalog["remotes"]
            .as_array()
            .is_some_and(|items| items.iter().any(|r| r == name))
    {
        return Err(unavailable());
    }
    let lower = name.to_ascii_lowercase();
    if catalog["remotes"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .any(|other| {
            let other_lower = other.to_ascii_lowercase();
            other != name && (other_lower == lower || other_lower.starts_with(&format!("{lower}/")))
        })
    {
        return Err(unavailable());
    }
    let handle = repo.find_remote(name).map_err(git_error)?;
    let specs = handle.fetch_refspecs().map_err(git_error)?;
    let wildcard = format!("refs/heads/*:refs/remotes/{name}/*");
    let specs = specs
        .iter()
        .map(|item| {
            item.map_err(git_error)
                .and_then(|s| s.ok_or_else(unavailable))
        })
        .collect::<HostResult<Vec<_>>>()?;
    if specs.len() != 1 || specs[0].strip_prefix('+').unwrap_or(specs[0]) != wildcard {
        return Err(HostError::state(
            "Custom remote refspecs require desktop synchronization.",
        ));
    }
    let git = root.canonical_path().join(".git");
    let mut count = 0;
    for path in [
        format!("refs/remotes/{name}"),
        format!("logs/refs/remotes/{name}"),
    ] {
        check_namespace(&git, &path, &mut count)?;
    }
    for path in [
        "shallow",
        "FETCH_HEAD",
        "config",
        "logs",
        "objects/info",
        "objects/pack",
    ] {
        branches::metadata_path(&git, path)?;
    }
    // Existing loose-object directories must not redirect writes elsewhere.
    for (i, entry) in std::fs::read_dir(git.join("objects"))
        .map_err(|_| unavailable())?
        .enumerate()
    {
        if i >= 1024 {
            return Err(unavailable());
        }
        let entry = entry.map_err(|_| unavailable())?;
        let name = entry.file_name().into_string().map_err(|_| unavailable())?;
        branches::metadata_path(&git, &format!("objects/{name}"))?;
    }
    check_namespace(&git, "objects/pack", &mut count)?;
    check_namespace(&git, "objects/info", &mut count)?;
    // A symbolic tracking ref may never point outside the selected namespace.
    let prefix = format!("refs/remotes/{name}/");
    for (i, reference) in repo.references().map_err(git_error)?.enumerate() {
        if i >= 16384 {
            return Err(unavailable());
        }
        let reference = reference.map_err(git_error)?;
        let ref_name = reference.name().map_err(git_error)?;
        if ref_name.starts_with(&prefix) {
            if let Some(target) = reference.symbolic_target().map_err(git_error)? {
                if ref_name != format!("{prefix}HEAD") || !target.starts_with(&prefix) {
                    return Err(unavailable());
                }
            }
        }
    }
    Ok(())
}

#[derive(PartialEq, Eq)]
struct Plan {
    action: String,
    remote: String,
    remote_branch: Option<String>,
    branch: String,
    head: Oid,
    target: Option<Oid>,
    config: String,
    catalog: Value,
}

fn prepare(
    root: &WorkspaceNestedGitRoot,
    repo: &Repository,
    payload: &Value,
    boundary: &impl Fn(&str) -> HostResult<()>,
) -> HostResult<Plan> {
    let (branch, head) = history::observed_head(root, repo)?;
    let branch = branch.ok_or_else(unavailable)?;
    if repo.state() != git2::RepositoryState::Clean
        || payload["expectedBranch"] != branch
        || payload["expectedHeadOid"] != head.to_string()
    {
        return Err(unavailable());
    }
    let catalog = remote::catalog(root, repo, Some(&branch), head)?;
    for (expected, actual) in [
        ("expectedUpstreamState", "upstreamState"),
        ("expectedUpstreamName", "upstreamName"),
        ("expectedUpstreamOid", "upstreamOid"),
    ] {
        if payload[expected] != catalog[actual] {
            return Err(unavailable());
        }
    }
    let action = require_string_key(payload, "action")?;
    let remote_name = require_string_key(payload, "remote")?;
    validate_remote(root, repo, &catalog, &remote_name)?;
    let remote_branch = optional_string(payload, "remoteBranch")?;
    let target = optional_string(payload, "expectedTargetOid")?
        .map(|value| history::oid(&value))
        .transpose()?;
    match action.as_str() {
        "fetch" if remote_branch.is_none() && target.is_none() => (),
        "checkoutRemote" | "publish" | "deleteRemote" => {
            remote_actions::preflight(
                root,
                repo,
                &catalog,
                &branch,
                head,
                &action,
                &remote_name,
                remote_branch.as_deref(),
                target,
                boundary,
            )?;
        }
        "pull" | "push" | "setUpstream" => {
            let remote_branch = remote_branch.as_deref().ok_or_else(unavailable)?;
            branches::branch_name(remote_branch)?;
            let name = format!("{remote_name}/{remote_branch}");
            let target = target.ok_or_else(unavailable)?;
            if remote::tracking_oid(root, repo, &name)? != target
                || !catalog["items"].as_array().is_some_and(|items| {
                    items
                        .iter()
                        .any(|item| item["name"] == name && item["oid"] == target.to_string())
                })
            {
                return Err(unavailable());
            }
            if action != "setUpstream" {
                if catalog["upstreamState"] != "tracking"
                    || catalog["upstreamName"] != name
                    || catalog["upstreamOid"] != target.to_string()
                {
                    return Err(unavailable());
                }
                if action == "pull" {
                    if catalog["ahead"] != 0
                        || catalog["behind"].as_u64().unwrap_or(0) == 0
                        || !repo.graph_descendant_of(target, head).map_err(git_error)?
                    {
                        return Err(HostError::state(
                            "Pull requires a clean, strictly fast-forward upstream.",
                        ));
                    }
                    branches::checkout_preflight(
                        root,
                        repo,
                        &repo.find_commit(target).map_err(git_error)?,
                        boundary,
                    )?;
                } else if catalog["behind"] != 0
                    || catalog["ahead"].as_u64().unwrap_or(0) == 0
                    || !repo.graph_descendant_of(head, target).map_err(git_error)?
                {
                    return Err(HostError::state(
                        "Push requires a local-ahead branch with a fetched upstream.",
                    ));
                }
            } else if !matches!(
                catalog["upstreamState"].as_str(),
                Some("noUpstream" | "tracking" | "missing")
            ) {
                return Err(unavailable());
            }
        }
        _ => return Err(unavailable()),
    }
    Ok(Plan {
        action,
        remote: remote_name.clone(),
        remote_branch,
        branch,
        head,
        target,
        config: configuration(repo, &remote_name)?,
        catalog,
    })
}

fn fetch_args(remote: &str) -> Vec<String> {
    vec![
        "-c".into(),
        "fetch.pruneTags=false".into(),
        "-c".into(),
        format!("remote.{remote}.pruneTags=false"),
        "-c".into(),
        "fetch.writeCommitGraph=false".into(),
        "fetch".into(),
        "--atomic".into(),
        "--no-prune".into(),
        "--no-tags".into(),
        "--no-recurse-submodules".into(),
        "--no-write-fetch-head".into(),
        "--no-auto-maintenance".into(),
        "--refmap=".into(),
        "--".into(),
        remote.into(),
        format!("+refs/heads/*:refs/remotes/{remote}/*"),
        "^refs/heads/HEAD".into(),
    ]
}

pub(super) fn command(root: &Path, args: Vec<String>) -> tokio::process::Command {
    let mut command = alera_core::child_process::windowless_async_command("git");
    command
        .arg("--git-dir")
        .arg(root.join(".git"))
        .arg("--work-tree")
        .arg(root)
        .args([
            "-c",
            "protocol.allow=never",
            "-c",
            "protocol.https.allow=always",
            "-c",
            "protocol.ssh.allow=always",
            "-c",
            "protocol.file.allow=always",
            "-c",
            "core.fsmonitor=false",
        ])
        .args(args)
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .kill_on_drop(true);
    for key in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_COMMON_DIR",
        "GIT_INDEX_FILE",
        "GIT_OBJECT_DIRECTORY",
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
        "GIT_NAMESPACE",
        "GIT_CONFIG",
        "GIT_CONFIG_COUNT",
        "GIT_CONFIG_PARAMETERS",
        "GIT_REPLACE_REF_BASE",
        "GIT_QUARANTINE_PATH",
        "GIT_SHALLOW_FILE",
        "GIT_PROTOCOL_FROM_USER",
        "GIT_ALLOW_PROTOCOL",
    ] {
        command.env_remove(key);
    }
    #[cfg(unix)]
    command.process_group(0);
    command
}

pub(super) async fn run(root: &Path, args: Vec<String>, label: &'static str) -> HostResult<()> {
    let mut command = command(root, args);
    let mut child = command
        .spawn()
        .map_err(|_| HostError::state("Could not start Host Git."))?;
    match tokio::time::timeout(Duration::from_secs(90), child.wait()).await {
        Ok(Ok(status)) if status.success() => Ok(()),
        Ok(_) => Err(HostError::state(format!(
            "{label} failed. Check Host Git credentials and refresh state."
        ))),
        Err(_) => {
            crate::ai_commit_commands::terminate_agent_process_tree(&mut child).await;
            Err(HostError::timeout(format!(
                "{label} timed out. Refresh before retrying."
            )))
        }
    }
}

pub(in super::super) async fn handle(
    owner: u64,
    store: &RuntimeStore,
    operation: MobileWorkspaceFileOperation,
    payload: &Value,
) -> HostResult<Value> {
    use MobileWorkspaceFileOperation::*;
    let applying = match operation {
        WorkspaceGitScopeSyncReview => false,
        WorkspaceGitScopeSyncApply => true,
        _ => return Err(unavailable()),
    };
    let mut keys = vec![
        "workspaceId",
        "gitRoot",
        "expectedBranch",
        "expectedHeadOid",
        "scopeToken",
        "action",
        "remote",
        "remoteBranch",
        "expectedTargetOid",
        "expectedUpstreamState",
        "expectedUpstreamName",
        "expectedUpstreamOid",
    ];
    if applying {
        keys.extend(["expectedToken", "confirmed"]);
    }
    if !write::keys_exact(payload, &keys) || (applying && payload["confirmed"] != true) {
        return Err(HostError::format(
            "Review and confirm the exact nested sync operation.",
        ));
    }
    let workspace = workspace_for_mobile_file_request(store, payload).await?;
    if workspace.status != WorkspaceStatus::Active || workspace.archived_at.is_some() {
        return Err(unavailable());
    }
    let relative = require_string_key(payload, "gitRoot")?;
    if !portable_path(&relative) {
        return Err(unavailable());
    }
    let roots = known_workspace_paths(store).await?;
    let store = store.clone();
    let payload = payload.clone();
    let runtime = tokio::runtime::Handle::current();
    spawn_blocking_workspace("Reviewed nested synchronization", move || {
        let _guard = SCOPE_GATE.try_lock().map_err(|_|unavailable())?;
        let workspace_root = open_validated_mobile_workspace_root(&workspace.path,roots.clone())?;
        mobile_workspace_directory_relocate::check_registered_boundaries(&workspace_root,&roots,&relative,"")?;
        let root = open_workspace_nested_git_root(&workspace_root,&relative).map_err(workspace_file_error)?;
        let repo = verify_repository(&root)?;
        let boundary = |path:&str| mobile_workspace_directory_relocate::check_registered_boundaries(
            &workspace_root,&roots,&format!("{relative}/{path}"),"");
        let plan = prepare(&root,&repo,&payload,&boundary)?;
        let scope_token = write::token(owner,&workspace,&root,&relative,"history",&json!([Some(&plan.branch),plan.head.to_string()]))?;
        if payload["scopeToken"] != scope_token { return Err(unavailable()); }
        let mut receipt = payload.clone();
        if applying {
            receipt.as_object_mut().ok_or_else(unavailable)?.remove("expectedToken");
            receipt.as_object_mut().ok_or_else(unavailable)?.remove("confirmed");
        }
        let token = write::token(owner,&workspace,&root,&relative,"sync",
            &json!([receipt,plan.config,plan.catalog]))?;
        let revalidate = || -> HostResult<Repository> {
            let current = runtime.block_on(store.find_workspace(&workspace.id)).map_err(|_|unavailable())?.ok_or_else(unavailable)?;
            if current.instance_id != workspace.instance_id || current.path != workspace.path ||
                current.project_id != workspace.project_id || current.status != WorkspaceStatus::Active ||
                current.archived_at.is_some() { return Err(unavailable()); }
            let current_roots = runtime.block_on(known_workspace_paths(&store))?;
            if current_roots.len() != roots.len() || current_roots.iter().any(|path| !roots.contains(path)) {
                return Err(unavailable());
            }
            let current_workspace = open_validated_mobile_workspace_root(&current.path,current_roots.clone())?;
            mobile_workspace_directory_relocate::check_registered_boundaries(&current_workspace,&current_roots,&relative,"")?;
            write::ensure_same_root(&current_workspace,&root,&relative)
        };
        let fresh = revalidate()?;
        if prepare(&root,&fresh,&payload,&boundary)? != plan { return Err(unavailable()); }
        let mut result_head = plan.head;
        let mut result_branch = plan.branch.clone();
        if applying {
            write::check_token(&payload,&token)?;
            if matches!(plan.action.as_str(),"fetch"|"pull") {
                runtime.block_on(run(root.canonical_path(),fetch_args(&plan.remote),"Fetch"))?;
            }
            if plan.action == "pull" {
                // Fetch is allowed to move tracking refs, never to silently
                // select a different commit to merge into this worktree.
                let checked = revalidate()?;
                let current = prepare(&root,&checked,&payload,&boundary).map_err(|_|HostError::state(
                    "Fetch completed but upstream or local state changed. Refresh and review before pulling."))?;
                if current.config != plan.config { return Err(unavailable()); }
                let target = plan.target.ok_or_else(unavailable)?;
                runtime.block_on(run(root.canonical_path(),vec!["merge".into(),"--ff-only".into(),
                    "--no-autostash".into(),"--no-edit".into(),"--no-overwrite-ignore".into(),target.to_string()],"Fast-forward pull"))?;
                result_head = target;
            } else if plan.action == "push" {
                let branch = plan.remote_branch.as_deref().ok_or_else(unavailable)?;
                runtime.block_on(run(root.canonical_path(),vec!["-c".into(),format!("remote.{}.mirror=false",plan.remote),
                    "-c".into(),"push.followTags=false".into(),"push".into(),"--no-force".into(),
                    "--no-follow-tags".into(),"--recurse-submodules=no".into(),"--".into(),plan.remote.clone(),
                    format!("{}:refs/heads/{branch}",plan.head)],"Push"))?;
            } else if plan.action == "setUpstream" {
                let branch = plan.remote_branch.as_deref().ok_or_else(unavailable)?;
                runtime.block_on(run(root.canonical_path(),vec!["branch".into(),
                    format!("--set-upstream-to=refs/remotes/{}/{branch}",plan.remote),"--".into(),plan.branch.clone()],"Set upstream"))?;
            } else if matches!(plan.action.as_str(),"checkoutRemote"|"publish"|"deleteRemote") {
                let verify_plan = || -> HostResult<Repository> {
                    let checked = revalidate()?;
                    if prepare(&root,&checked,&payload,&boundary)? != plan { return Err(unavailable()); }
                    Ok(checked)
                };
                (result_branch,result_head) = remote_actions::execute(
                    &runtime,&root,&plan,&verify_plan,&revalidate)?;
            }
            let observed = revalidate()?;
            if history::observed_head(&root,&observed)? != (Some(result_branch.clone()),result_head) { return Err(unavailable()); }
            if matches!(plan.action.as_str(),"setUpstream"|"checkoutRemote"|"publish") {
                let status = remote::catalog(&root,&observed,Some(&result_branch),result_head)?;
                let expected_target = if plan.action == "publish" { plan.head } else { plan.target.ok_or_else(unavailable)? };
                if status["upstreamState"] != "tracking" || status["upstreamName"] != format!("{}/{}",plan.remote,plan.remote_branch.as_deref().ok_or_else(unavailable)?) ||
                    status["upstreamOid"] != expected_target.to_string() { return Err(unavailable()); }
            } else if configuration(&observed,&plan.remote)? != plan.config { return Err(unavailable()); }
        }
        receipt["reviewToken"] = json!(token);
        receipt["applied"] = json!(applying);
        receipt["resultHeadOid"] = json!(result_head.to_string());
        receipt["resultBranch"] = json!(result_branch);
        Ok(receipt)
    }).await
}
