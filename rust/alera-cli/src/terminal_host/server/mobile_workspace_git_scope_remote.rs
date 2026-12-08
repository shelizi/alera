//! Read-only remote-tracking refs for an independent nested repository.
//! Never returns remote URLs, invokes transport, or accepts a raw refspec.
use super::super::super::mobile_workspace_git_branch_remote as remote_rules;
use super::*;
use git2::ErrorCode;

const MAX_REMOTES: usize = 64;
const MAX_REFS: usize = 512;

fn remotes(repo: &Repository) -> HostResult<Vec<String>> {
    let mut names = remote_rules::configured_remotes(repo)?;
    for name in &names {
        branches::branch_name(name)?;
    }
    names.sort();
    names.dedup();
    if names.len() > MAX_REMOTES {
        return Err(HostError::state(
            "Too many configured remotes; inspect on desktop.",
        ));
    }
    Ok(names)
}

fn split_tracking<'a>(names: &'a [String], name: &'a str) -> HostResult<(&'a str, &'a str)> {
    branches::branch_name(name)?;
    let remote = names
        .iter()
        .filter(|remote| {
            name.strip_prefix(remote.as_str())
                .is_some_and(|tail| tail.starts_with('/'))
        })
        .max_by_key(|remote| remote.len())
        .ok_or_else(unavailable)?;
    let branch = &name[remote.len() + 1..];
    branches::branch_name(branch)?;
    Ok((remote.as_str(), branch))
}

fn checked_tracking(
    root: &WorkspaceNestedGitRoot,
    repo: &Repository,
    names: &[String],
    name: &str,
) -> HostResult<Option<Oid>> {
    let (remote, branch) = split_tracking(names, name)?;
    remote_rules::standard_tracking(repo, remote, branch)?;
    let reference_name = format!("refs/remotes/{name}");
    let git = root.canonical_path().join(".git");
    branches::metadata_path(&git, &reference_name)?;
    let reference = match repo.find_reference(&reference_name) {
        Ok(reference) => reference,
        Err(error) if error.code() == ErrorCode::NotFound => return Ok(None),
        Err(_) => return Err(unavailable()),
    };
    if reference.symbolic_target().map_err(git_error)?.is_some() {
        return Err(unavailable());
    }
    let target = reference.target().ok_or_else(unavailable)?;
    repo.find_commit(target).map_err(git_error)?;
    Ok(Some(target))
}

pub(in super::super) fn tracking_oid(
    root: &WorkspaceNestedGitRoot,
    repo: &Repository,
    name: &str,
) -> HostResult<Oid> {
    checked_tracking(root, repo, &remotes(repo)?, name)?.ok_or_else(unavailable)
}

fn config_string(config: &git2::Config, key: &str) -> HostResult<Option<String>> {
    match config.get_string(key) {
        Ok(value) => Ok(Some(value)),
        Err(error) if error.code() == ErrorCode::NotFound => Ok(None),
        Err(_) => Err(unavailable()),
    }
}

pub(in super::super) fn catalog(
    root: &WorkspaceNestedGitRoot,
    repo: &Repository,
    branch: Option<&str>,
    head: Oid,
) -> HostResult<Value> {
    let names = remotes(repo)?;
    let mut items = Vec::new();
    let mut truncated = false;
    let mut omitted = 0usize;
    // Bound both the displayed rows and work spent on unsupported refs.
    for (i, item) in repo
        .branches(Some(BranchType::Remote))
        .map_err(git_error)?
        .enumerate()
    {
        if items.len() == MAX_REFS || i == SCAN_LIMIT {
            truncated = true;
            break;
        }
        let (reference, _) = item.map_err(git_error)?;
        if reference
            .get()
            .symbolic_target()
            .map_err(git_error)?
            .is_some()
        {
            continue;
        }
        let Some(name) = reference.name().ok().flatten() else {
            omitted += 1;
            continue;
        };
        match checked_tracking(root, repo, &names, name) {
            Ok(Some(oid)) if reference.get().target() == Some(oid) => {
                let (remote, branch) = split_tracking(&names, name)?;
                items.push(
                    json!({"name":name,"remote":remote,"branch":branch,"oid":oid.to_string()}),
                );
            }
            _ => {
                omitted += 1;
            }
        }
    }
    items.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    let mut upstream_name = None;
    let mut upstream_oid = None;
    let mut counts = None;
    let state = if let Some(branch) = branch {
        branches::metadata_branch(&root.canonical_path().join(".git"), branch)?;
        let config = repo.config().map_err(git_error)?;
        match (
            config_string(&config, &format!("branch.{branch}.remote"))?,
            config_string(&config, &format!("branch.{branch}.merge"))?,
        ) {
            (None, None) => "noUpstream",
            (Some(remote), Some(merge)) => {
                if let Some(target_branch) = merge.strip_prefix("refs/heads/") {
                    let name = format!("{remote}/{target_branch}");
                    // A longest-prefix match must resolve the exact configured remote.
                    if split_tracking(&names, &name).ok() != Some((remote.as_str(), target_branch))
                    {
                        "unsupported"
                    } else {
                        match checked_tracking(root, repo, &names, &name) {
                            Ok(Some(oid)) => {
                                upstream_name = Some(name);
                                upstream_oid = Some(oid.to_string());
                                counts =
                                    Some(repo.graph_ahead_behind(head, oid).map_err(git_error)?);
                                "tracking"
                            }
                            Ok(None) => {
                                upstream_name = Some(name);
                                "missing"
                            }
                            Err(_) => "unsupported",
                        }
                    }
                } else {
                    "unsupported"
                }
            }
            _ => "unsupported",
        }
    } else {
        "detached"
    };
    Ok(json!({
        "remotes":names, "items":items,"truncated":truncated,"omitted":omitted,
        "upstreamState":state, "upstreamName":upstream_name,"upstreamOid":upstream_oid,
        "ahead":counts.map(|(ahead,_)|ahead),"behind":counts.map(|(_,behind)|behind),
    }))
}
