//! Narrow remote branch mutations on a verified nested Git scope.
use super::*;
use git2::ErrorCode;
use std::collections::HashSet;
use tokio::io::AsyncReadExt;

fn conflict(message: &'static str) -> HostError {
    HostError::state(message)
}

fn protected(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "head" | "main" | "master"
    )
}

fn absent_ref(repo: &Repository, name: &str) -> HostResult<()> {
    // Also reject prefix and case collisions on case-insensitive filesystems.
    let lower = name.to_ascii_lowercase();
    for (i, reference) in repo.references().map_err(git_error)?.enumerate() {
        if i >= 16384 {
            return Err(unavailable());
        }
        let reference = reference.map_err(git_error)?;
        let actual = reference.name().map_err(git_error)?.to_ascii_lowercase();
        if actual == lower
            || actual.starts_with(&format!("{lower}/"))
            || lower.starts_with(&format!("{actual}/"))
        {
            return Err(conflict(
                "A conflicting branch already exists. Refresh and select it separately.",
            ));
        }
    }
    Ok(())
}

fn check_branch_config(repo: &Repository, name: &str) -> HostResult<()> {
    let config = repo.config().map_err(git_error)?;
    let mut entries = config.entries(None).map_err(git_error)?;
    let prefix = format!("branch.{name}.");
    let mut count = 0;
    while let Some(entry) = entries.next() {
        count += 1;
        if count > 4096 {
            return Err(unavailable());
        }
        let entry = entry.map_err(git_error)?;
        if entry
            .name()
            .map_err(git_error)?
            .to_ascii_lowercase()
            .starts_with(&prefix.to_ascii_lowercase())
        {
            return Err(conflict(
                "Existing local branch configuration requires desktop review.",
            ));
        }
    }
    Ok(())
}

fn check_not_tracked(repo: &Repository, remote_name: &str, branch: &str) -> HostResult<()> {
    let config = repo.config().map_err(git_error)?;
    let mut entries = config.entries(None).map_err(git_error)?;
    let mut matching_remote = HashSet::new();
    let mut matching_merge = HashSet::new();
    let merge = format!("refs/heads/{branch}");
    let mut count = 0;
    while let Some(entry) = entries.next() {
        count += 1;
        if count > 4096 {
            return Err(unavailable());
        }
        let entry = entry.map_err(git_error)?;
        let name = entry.name().map_err(git_error)?;
        if !name.starts_with("branch.") || !entry.has_value() {
            continue;
        }
        let value = entry.value().map_err(git_error)?;
        if let Some(prefix) = name.strip_suffix(".remote") {
            if value == remote_name {
                matching_remote.insert(prefix.to_owned());
            }
        }
        if let Some(prefix) = name.strip_suffix(".merge") {
            if value == merge {
                matching_merge.insert(prefix.to_owned());
            }
        }
    }
    if !matching_remote.is_disjoint(&matching_merge) {
        return Err(conflict(
            "A local branch tracks this remote branch. Change its upstream before deleting.",
        ));
    }
    Ok(())
}

pub(super) fn preflight(
    root: &WorkspaceNestedGitRoot,
    repo: &Repository,
    catalog: &Value,
    branch: &str,
    head: Oid,
    action: &str,
    remote_name: &str,
    remote_branch: Option<&str>,
    target: Option<Oid>,
    boundary: &impl Fn(&str) -> HostResult<()>,
) -> HostResult<()> {
    let dest = remote_branch.ok_or_else(unavailable)?;
    branches::branch_name(dest)?;
    if dest.eq_ignore_ascii_case("HEAD") {
        return Err(unavailable());
    }
    let tracking_name = format!("{remote_name}/{dest}");
    let tracking = format!("refs/remotes/{tracking_name}");
    let git = root.canonical_path().join(".git");
    branches::metadata_path(&git, &tracking)?;
    branches::metadata_path(&git, &format!("logs/{tracking}"))?;
    if action == "publish" {
        if target.is_some() || dest != branch || catalog["upstreamState"] != "noUpstream" {
            return Err(conflict(
                "Publish requires the current local branch without an upstream.",
            ));
        }
        absent_ref(repo, &tracking)?;
        repo.find_commit(head).map_err(git_error)?;
        return Ok(());
    }
    let target = target.ok_or_else(unavailable)?;
    if remote::tracking_oid(root, repo, &tracking_name)? != target
        || !catalog["items"].as_array().is_some_and(|items| {
            items
                .iter()
                .any(|item| item["name"] == tracking_name && item["oid"] == target.to_string())
        })
    {
        return Err(unavailable());
    }
    match action {
        "checkoutRemote" => {
            branches::metadata_branch(&git, dest)?;
            absent_ref(repo, &format!("refs/heads/{dest}"))?;
            check_branch_config(repo, dest)?;
            branches::checkout_preflight(
                root,
                repo,
                &repo.find_commit(target).map_err(git_error)?,
                boundary,
            )?;
        }
        "deleteRemote" => {
            if protected(dest) {
                return Err(conflict(
                    "The remote default or protected branch cannot be deleted here.",
                ));
            }
            let symbolic = format!("refs/remotes/{remote_name}/HEAD");
            match repo.find_reference(&symbolic) {
                Ok(reference) => {
                    if reference.symbolic_target().map_err(git_error)? == Some(tracking.as_str()) {
                        return Err(conflict(
                            "The remote default branch cannot be deleted here.",
                        ));
                    }
                }
                Err(e) if e.code() == ErrorCode::NotFound => {}
                Err(_) => return Err(unavailable()),
            }
            check_not_tracked(repo, remote_name, dest)?;
        }
        _ => return Err(unavailable()),
    }
    Ok(())
}

// Read only bounded private command output. Remote URLs can contain secrets:
// no command output or error text is included in a mobile response.
async fn capture(root: &Path, args: Vec<String>) -> HostResult<Vec<u8>> {
    let mut command = super::command(root, args);
    command.stdout(Stdio::piped());
    let mut child = command.spawn().map_err(|_| unavailable())?;
    let Some(stdout) = child.stdout.take() else {
        return Err(unavailable());
    };
    let result = tokio::time::timeout(Duration::from_secs(90), async {
        let mut bytes = Vec::new();
        stdout
            .take(8193)
            .read_to_end(&mut bytes)
            .await
            .map_err(|_| ())?;
        if bytes.len() > 8192 {
            return Err(());
        }
        let status = child.wait().await.map_err(|_| ())?;
        if !status.success() {
            return Err(());
        }
        Ok(bytes)
    })
    .await;
    match result {
        Ok(Ok(bytes)) => Ok(bytes),
        _ => {
            crate::ai_commit_commands::terminate_agent_process_tree(&mut child).await;
            Err(conflict(
                "Cannot verify the live remote state. Refresh before retrying.",
            ))
        }
    }
}

async fn same_endpoint(root: &Path, remote: &str) -> HostResult<()> {
    let fetch = capture(
        root,
        vec![
            "remote".into(),
            "get-url".into(),
            "--".into(),
            remote.into(),
        ],
    )
    .await?;
    let push = capture(
        root,
        vec![
            "remote".into(),
            "get-url".into(),
            "--push".into(),
            "--".into(),
            remote.into(),
        ],
    )
    .await?;
    if fetch.is_empty() || fetch != push || fetch.iter().filter(|b| **b == b'\n').count() != 1 {
        return Err(conflict(
            "Publishing or deleting requires matching configured fetch and push destinations.",
        ));
    }
    Ok(())
}

async fn require_absent_remote(root: &Path, remote: &str, branch: &str) -> HostResult<()> {
    let output = capture(
        root,
        vec![
            "ls-remote".into(),
            "--refs".into(),
            "--".into(),
            remote.into(),
            format!("refs/heads/{branch}"),
        ],
    )
    .await?;
    if !output.is_empty() {
        return Err(conflict(
            "The remote branch already exists. Fetch it and review the existing branch.",
        ));
    }
    Ok(())
}

fn live_delete_tip(output: &[u8], branch: &str, target: Oid) -> HostResult<(String, Oid)> {
    let output = std::str::from_utf8(output).map_err(|_| unavailable())?;
    let mut default = None;
    let mut default_oid = None;
    let mut observed_target = None;
    let target_ref = format!("refs/heads/{branch}");
    for line in output.lines() {
        let (value, name) = line.split_once('\t').ok_or_else(unavailable)?;
        if name == "HEAD" {
            if let Some(name) = value.strip_prefix("ref: refs/heads/") {
                branches::branch_name(name)?;
                if default.replace(name.to_owned()).is_some() {
                    return Err(unavailable());
                }
            } else if default_oid.replace(history::oid(value)?).is_some() {
                return Err(unavailable());
            }
        } else if name == target_ref {
            if observed_target.replace(history::oid(value)?).is_some() {
                return Err(unavailable());
            }
        } else {
            return Err(unavailable());
        }
    }
    let default = default.ok_or_else(|| conflict("Cannot verify the remote default branch."))?;
    if default.eq_ignore_ascii_case(branch) || observed_target != Some(target) {
        return Err(conflict(
            "The remote branch is protected or changed; fetch and review again.",
        ));
    }
    Ok((default, default_oid.ok_or_else(unavailable)?))
}

fn push_args(
    remote_name: &str,
    branch: &str,
    expected: Option<Oid>,
    source: Option<Oid>,
) -> Vec<String> {
    // Empty expected OID is a create-only lease. Deletion is a compare-and-
    // delete lease on the exact reviewed tip. Neither can overwrite another ref.
    vec![
        "-c".into(),
        format!("remote.{remote_name}.mirror=false"),
        "-c".into(),
        "push.followTags=false".into(),
        "push".into(),
        "--no-follow-tags".into(),
        "--recurse-submodules=no".into(),
        format!(
            "--force-with-lease=refs/heads/{branch}:{}",
            expected.map(|oid| oid.to_string()).unwrap_or_default()
        ),
        "--".into(),
        remote_name.into(),
        format!(
            "{}:refs/heads/{branch}",
            source.map(|oid| oid.to_string()).unwrap_or_default()
        ),
    ]
}

fn unchanged(
    root: &WorkspaceNestedGitRoot,
    repo: &Repository,
    plan: &Plan,
    branch: &str,
    head: Oid,
) -> HostResult<()> {
    if history::observed_head(root, repo)? != (Some(branch.to_owned()), head)
        || repo.state() != git2::RepositoryState::Clean
        || configuration(repo, &plan.remote)? != plan.config
    {
        return Err(unavailable());
    }
    Ok(())
}

fn set_upstream(
    runtime: &tokio::runtime::Handle,
    root: &WorkspaceNestedGitRoot,
    plan: &Plan,
    local: &str,
    dest: &str,
) -> HostResult<()> {
    runtime.block_on(run(
        root.canonical_path(),
        vec![
            "branch".into(),
            format!("--set-upstream-to=refs/remotes/{}/{dest}", plan.remote),
            "--".into(),
            local.into(),
        ],
        "Set reviewed upstream",
    ))
}

pub(super) fn execute(
    runtime: &tokio::runtime::Handle,
    root: &WorkspaceNestedGitRoot,
    plan: &Plan,
    verify_plan: &impl Fn() -> HostResult<Repository>,
    revalidate: &impl Fn() -> HostResult<Repository>,
) -> HostResult<(String, Oid)> {
    let dest = plan.remote_branch.as_deref().ok_or_else(unavailable)?;
    let path = root.canonical_path();
    let name = format!("{}/{dest}", plan.remote);
    let tracking = format!("refs/remotes/{name}");
    match plan.action.as_str() {
        "checkoutRemote" => {
            let target = plan.target.ok_or_else(unavailable)?;
            verify_plan()?;
            runtime.block_on(run(
                path,
                vec![
                    "checkout".into(),
                    "--no-guess".into(),
                    "--no-track".into(),
                    "--no-merge".into(),
                    "--no-overwrite-ignore".into(),
                    "--no-recurse-submodules".into(),
                    "-b".into(),
                    dest.into(),
                    target.to_string(),
                ],
                "Checkout reviewed remote branch",
            ))?;
            let repo = revalidate()?;
            unchanged(root, &repo, plan, dest, target)?;
            if remote::tracking_oid(root, &repo, &name)? != target {
                return Err(unavailable());
            }
            set_upstream(runtime, root, plan, dest, dest)?;
            Ok((dest.to_owned(), target))
        }
        "publish" => {
            runtime.block_on(same_endpoint(path, &plan.remote))?;
            verify_plan()?;
            runtime.block_on(require_absent_remote(path, &plan.remote, dest))?;
            verify_plan()?;
            runtime.block_on(run(
                path,
                push_args(&plan.remote, dest, None, Some(plan.head)),
                "Publish new branch",
            ))?;
            let repo = revalidate()?;
            unchanged(root, &repo, plan, &plan.branch, plan.head)?;
            if remote::tracking_oid(root, &repo, &name)? != plan.head {
                return Err(unavailable());
            }
            set_upstream(runtime, root, plan, &plan.branch, dest)?;
            Ok((plan.branch.clone(), plan.head))
        }
        "deleteRemote" => {
            let target = plan.target.ok_or_else(unavailable)?;
            runtime.block_on(same_endpoint(path, &plan.remote))?;
            verify_plan()?;
            let output = runtime.block_on(capture(
                path,
                vec![
                    "ls-remote".into(),
                    "--symref".into(),
                    "--".into(),
                    plan.remote.clone(),
                    "HEAD".into(),
                    format!("refs/heads/{dest}"),
                ],
            ))?;
            let (default, default_oid) = live_delete_tip(&output, dest, target)?;
            let repo = verify_plan()?;
            if remote::tracking_oid(root, &repo, &format!("{}/{default}", plan.remote))?
                != default_oid
                || (target != default_oid
                    && !repo
                        .graph_descendant_of(default_oid, target)
                        .map_err(git_error)?)
            {
                return Err(conflict(
                    "Only branches fully merged into the freshly verified remote default branch can be deleted.",
                ));
            }
            runtime.block_on(run(
                path,
                push_args(&plan.remote, dest, Some(target), None),
                "Delete reviewed remote branch",
            ))?;
            let repo = revalidate()?;
            unchanged(root, &repo, plan, &plan.branch, plan.head)?;
            check_not_tracked(&repo, &plan.remote, dest)?;
            match repo.find_reference(&tracking) {
                Err(e) if e.code() == ErrorCode::NotFound => {}
                Err(_) => return Err(unavailable()),
                Ok(_) => {
                    // If Git left a tracking ref, remove only the exact old
                    // direct ref with a ref lock, never a newer observation.
                    let mut tx = repo.transaction().map_err(git_error)?;
                    tx.lock_ref(&tracking).map_err(git_error)?;
                    if remote::tracking_oid(root, &repo, &name)? != target {
                        return Err(unavailable());
                    }
                    tx.remove(&tracking).map_err(git_error)?;
                    tx.commit().map_err(git_error)?;
                }
            }
            match repo.find_reference(&tracking) {
                Err(e) if e.code() == ErrorCode::NotFound => {}
                _ => return Err(unavailable()),
            }
            Ok((plan.branch.clone(), plan.head))
        }
        _ => Err(unavailable()),
    }
}
