//! Live remote tag catalog and exact reviewed ref-only operations.
use super::*;
use std::{
    collections::{BTreeMap, BTreeSet},
    process::Stdio,
    time::Duration,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const MAX_OUTPUT: usize = 256 * 1024;

async fn capture(root: &Path, args: Vec<String>, limit: usize) -> HostResult<Vec<u8>> {
    let mut command = sync::command(root, args);
    command.stdout(Stdio::piped());
    let mut child = command.spawn().map_err(|_| unavailable())?;
    let Some(stdout) = child.stdout.take() else {
        return Err(unavailable());
    };
    let result = tokio::time::timeout(Duration::from_secs(90), async {
        let mut bytes = Vec::new();
        stdout
            .take((limit + 1) as u64)
            .read_to_end(&mut bytes)
            .await
            .map_err(|_| ())?;
        if bytes.len() > limit || !child.wait().await.map_err(|_| ())?.success() {
            return Err(());
        }
        Ok(bytes)
    })
    .await;
    match result {
        Ok(Ok(bytes)) => Ok(bytes),
        _ => {
            crate::ai_commit_commands::terminate_agent_process_tree(&mut child).await;
            Err(HostError::state(
                "Cannot verify the live remote tags. Refresh or inspect on desktop.",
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
        8192,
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
        8192,
    )
    .await?;
    if fetch.is_empty() || fetch != push || fetch.iter().filter(|b| **b == b'\n').count() != 1 {
        return Err(HostError::state(
            "Remote tag writes require matching fetch and push destinations.",
        ));
    }
    Ok(())
}

type Refs = BTreeMap<String, String>;

fn compatible_names(names: impl Iterator<Item = String>) -> bool {
    let mut seen = BTreeSet::new();
    for name in names {
        let folded = name.to_lowercase();
        if !seen.insert(folded.clone())
            || seen.iter().any(|other| {
                other != &folded
                    && (other.starts_with(&format!("{folded}/"))
                        || folded.starts_with(&format!("{other}/")))
            })
        {
            return false;
        }
    }
    true
}

fn parse_live(bytes: &[u8]) -> HostResult<Refs> {
    let text = std::str::from_utf8(bytes).map_err(|_| unavailable())?;
    let mut refs = BTreeMap::new();
    for line in text.lines() {
        let (oid, reference) = line.split_once('\t').ok_or_else(unavailable)?;
        let name = reference
            .strip_prefix("refs/tags/")
            .ok_or_else(unavailable)?;
        branches::branch_name(name)?;
        history::oid(oid)?;
        if refs.len() >= MAX_TAGS || refs.insert(name.to_owned(), oid.to_owned()).is_some() {
            return Err(HostError::state(
                "Too many or ambiguous remote tags. Inspect on desktop.",
            ));
        }
    }
    if !compatible_names(refs.keys().cloned()) {
        return Err(unavailable());
    }
    Ok(refs)
}

async fn live(root: &Path, remote: &str) -> HostResult<Refs> {
    parse_live(
        &capture(
            root,
            vec![
                "ls-remote".into(),
                "--refs".into(),
                "--tags".into(),
                "--".into(),
                remote.into(),
            ],
            MAX_OUTPUT,
        )
        .await?,
    )
}

fn local_refs(state: &Value) -> HostResult<Refs> {
    state["items"]
        .as_array()
        .ok_or_else(unavailable)?
        .iter()
        .map(|tag| {
            Ok((
                tag["name"].as_str().ok_or_else(unavailable)?.to_owned(),
                tag["oid"].as_str().ok_or_else(unavailable)?.to_owned(),
            ))
        })
        .collect()
}

fn rows(refs: &Refs) -> Value {
    json!(
        refs.iter()
            .map(|(name, oid)| json!({"name":name,"oid":oid}))
            .collect::<Vec<_>>()
    )
}

fn absent_compatible(refs: &Refs, name: &str) -> bool {
    !refs.contains_key(name)
        && compatible_names(refs.keys().cloned().chain(std::iter::once(name.to_owned())))
}

fn validate(
    root: &WorkspaceNestedGitRoot,
    repo: &Repository,
    branch: Option<&str>,
    head: Oid,
    remote: &str,
) -> HostResult<String> {
    branches::independent(root, repo)?;
    let remotes = history::remote::catalog(root, repo, branch, head)?;
    sync::validate_remote(root, repo, &remotes, remote)?;
    let git = root.canonical_path().join(".git");
    let mut count = 0;
    for name in ["refs/tags", "logs/refs/tags"] {
        sync::check_namespace(&git, name, &mut count)?;
    }
    branches::metadata_path(&git, "packed-refs")?;
    sync::configuration(repo, remote)
}

#[derive(Debug, PartialEq, Eq)]
struct Plan {
    action: String,
    changes: Value,
    local: Refs,
    remote: Refs,
}
impl Plan {
    fn json(&self) -> Value {
        json!({"action":self.action,"changes":self.changes})
    }
}

fn prepare(
    root: &WorkspaceNestedGitRoot,
    local_state: &Value,
    remote: &Refs,
    payload: &Value,
) -> HostResult<Plan> {
    if local_state["canMutate"] != true {
        return Err(unavailable());
    }
    let local = local_refs(local_state)?;
    if !compatible_names(local.keys().cloned()) {
        return Err(unavailable());
    }
    let action = require_string_key(payload, "action")?;
    let mut after_local = local.clone();
    let mut after_remote = remote.clone();
    let mut changes = Vec::new();
    if action == "fetchTags" {
        if ["name", "localOid", "remoteOid"]
            .iter()
            .any(|key| !payload[*key].is_null())
        {
            return Err(unavailable());
        }
        for (name, oid) in remote {
            if absent_compatible(&after_local, name) {
                refname(root, name)?;
                after_local.insert(name.clone(), oid.clone());
                changes.push(json!({"name":name,"oldOid":null,"newOid":oid}));
            }
        }
    } else {
        let name = require_string_key(payload, "name")?;
        refname(root, &name)?;
        if payload["localOid"] != json!(local.get(&name))
            || payload["remoteOid"] != json!(remote.get(&name))
        {
            return Err(unavailable());
        }
        match action.as_str() {
            "fetchTag" if absent_compatible(&local, &name) => {
                let oid = remote.get(&name).ok_or_else(unavailable)?;
                after_local.insert(name.clone(), oid.clone());
                changes.push(json!({"name":name,"oldOid":null,"newOid":oid}));
            }
            "pushTag" if absent_compatible(remote, &name) => {
                let oid = local.get(&name).ok_or_else(unavailable)?;
                after_remote.insert(name.clone(), oid.clone());
                changes.push(json!({"name":name,"oldOid":null,"newOid":oid}));
            }
            "deleteRemoteTag" => {
                let oid = remote.get(&name).ok_or_else(unavailable)?;
                after_remote.remove(&name);
                changes.push(json!({"name":name,"oldOid":oid,"newOid":null}));
            }
            _ => return Err(unavailable()),
        }
    }
    if changes.is_empty() || after_local.len() > MAX_TAGS || after_remote.len() > MAX_TAGS {
        return Err(HostError::state(
            "No eligible remote tag changes, or the catalog exceeds mobile limits.",
        ));
    }
    Ok(Plan {
        action,
        changes: json!(changes),
        local: after_local,
        remote: after_remote,
    })
}

async fn fetch_objects(root: &Path, remote: &str, oids: &BTreeSet<String>) -> HostResult<()> {
    // Fetch only the reviewed advertised object IDs into the object database;
    // no destination refs. Verify object types before creating any tags.
    let mut command = sync::command(
        root,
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
            "--stdin".into(),
            "--".into(),
            remote.into(),
        ],
    );
    command.stdin(Stdio::piped());
    let mut child = command.spawn().map_err(|_| unavailable())?;
    let Some(mut stdin) = child.stdin.take() else {
        return Err(unavailable());
    };
    let input = oids
        .iter()
        .map(|oid| format!("{oid}\n"))
        .collect::<String>();
    let result = tokio::time::timeout(Duration::from_secs(90), async {
        stdin.write_all(input.as_bytes()).await?;
        drop(stdin);
        child.wait().await
    })
    .await;
    match result {
        Ok(Ok(status)) if status.success() => Ok(()),
        _ => {
            crate::ai_commit_commands::terminate_agent_process_tree(&mut child).await;
            Err(HostError::state(
                "Could not fetch the exact reviewed tag objects. Refresh before retrying.",
            ))
        }
    }
}

fn create_fetched(
    root: &WorkspaceNestedGitRoot,
    repo: &Repository,
    before: &Value,
    plan: &Plan,
) -> HostResult<()> {
    let changes = plan.changes.as_array().ok_or_else(unavailable)?;
    let mut tx = repo.transaction().map_err(git_error)?;
    for row in changes {
        let reference = refname(root, row["name"].as_str().ok_or_else(unavailable)?)?;
        tx.lock_ref(&reference).map_err(git_error)?;
    }
    if catalog(root, repo)? != *before {
        return Err(unavailable());
    }
    for row in changes {
        let name = row["name"].as_str().ok_or_else(unavailable)?;
        let reference = refname(root, name)?;
        match repo.find_reference(&reference) {
            Err(e) if e.code() == ErrorCode::NotFound => {}
            _ => return Err(unavailable()),
        }
        let oid = history::oid(row["newOid"].as_str().ok_or_else(unavailable)?)?;
        let object = repo.find_object(oid, None).map_err(git_error)?;
        if !matches!(object.kind(), Some(ObjectType::Tag | ObjectType::Commit))
            || object.peel_to_commit().is_err()
        {
            return Err(HostError::state("Non-commit tags require desktop review."));
        }
        tx.set_target(&reference, oid, None, "alera: fetch reviewed remote tag")
            .map_err(git_error)?;
    }
    tx.commit().map_err(git_error)
}

fn push_args(remote: &str, plan: &Plan) -> HostResult<Vec<String>> {
    let row = plan
        .changes
        .as_array()
        .filter(|rows| rows.len() == 1)
        .and_then(|rows| rows.first())
        .ok_or_else(unavailable)?;
    let name = row["name"].as_str().ok_or_else(unavailable)?;
    let old = row["oldOid"].as_str().unwrap_or("");
    let new = row["newOid"].as_str().unwrap_or("");
    Ok(vec![
        "-c".into(),
        format!("remote.{remote}.mirror=false"),
        "-c".into(),
        "push.followTags=false".into(),
        "push".into(),
        "--no-follow-tags".into(),
        "--recurse-submodules=no".into(),
        format!("--force-with-lease=refs/tags/{name}:{old}"),
        "--".into(),
        remote.into(),
        format!("{new}:refs/tags/{name}"),
    ])
}

pub(in super::super::super) async fn handle(
    owner: u64,
    store: &RuntimeStore,
    operation: MobileWorkspaceFileOperation,
    payload: &Value,
) -> HostResult<Value> {
    use MobileWorkspaceFileOperation::*;
    let mut keys = vec![
        "workspaceId",
        "gitRoot",
        "expectedBranch",
        "expectedHeadOid",
        "scopeToken",
        "remote",
    ];
    if operation != WorkspaceGitScopeRemoteTagList {
        keys.extend(["remoteTagToken", "action", "name", "localOid", "remoteOid"]);
        if operation == WorkspaceGitScopeRemoteTagApply {
            keys.extend(["expectedToken", "confirmed"]);
        }
    }
    if !matches!(
        operation,
        WorkspaceGitScopeRemoteTagList
            | WorkspaceGitScopeRemoteTagReview
            | WorkspaceGitScopeRemoteTagApply
    ) || !write::keys_exact(payload, &keys)
        || (operation == WorkspaceGitScopeRemoteTagApply && payload["confirmed"] != true)
    {
        return Err(unavailable());
    }
    let workspace = workspace_for_mobile_file_request(store, payload).await?;
    if workspace.status != WorkspaceStatus::Active || workspace.archived_at.is_some() {
        return Err(unavailable());
    }
    let relative = require_string_key(payload, "gitRoot")?;
    if !portable_path(&relative) {
        return Err(unavailable());
    }
    let remote = require_string_key(payload, "remote")?;
    let roots = known_workspace_paths(store).await?;
    let store = store.clone();
    let payload = payload.clone();
    let runtime = tokio::runtime::Handle::current();
    spawn_blocking_workspace("Reviewed nested remote tags", move || {
        let _guard = SCOPE_GATE.try_lock().map_err(|_| unavailable())?;
        let workspace_root = open_validated_mobile_workspace_root(&workspace.path, roots.clone())?;
        mobile_workspace_directory_relocate::check_registered_boundaries(
            &workspace_root,
            &roots,
            &relative,
            "",
        )?;
        let root = open_workspace_nested_git_root(&workspace_root, &relative)
            .map_err(workspace_file_error)?;
        let repo = verify_repository(&root)?;
        let (branch, head) = history::observed_head(&root, &repo)?;
        if payload["expectedBranch"] != json!(branch)
            || payload["expectedHeadOid"] != head.to_string()
        {
            return Err(unavailable());
        }
        let scope_token = write::token(
            owner,
            &workspace,
            &root,
            &relative,
            "history",
            &json!([branch, head.to_string()]),
        )?;
        if payload["scopeToken"] != scope_token {
            return Err(unavailable());
        }
        let config = validate(&root, &repo, branch.as_deref(), head, &remote)?;
        let local = catalog(&root, &repo)?;
        let revalidate = || -> HostResult<Repository> {
            let current = runtime
                .block_on(store.find_workspace(&workspace.id))
                .map_err(|_| unavailable())?
                .ok_or_else(unavailable)?;
            if current.instance_id != workspace.instance_id
                || current.path != workspace.path
                || current.project_id != workspace.project_id
                || current.status != WorkspaceStatus::Active
                || current.archived_at.is_some()
            {
                return Err(unavailable());
            }
            let current_roots = runtime.block_on(known_workspace_paths(&store))?;
            if current_roots.len() != roots.len()
                || current_roots.iter().any(|p| !roots.contains(p))
            {
                return Err(unavailable());
            }
            let current_workspace =
                open_validated_mobile_workspace_root(&current.path, current_roots.clone())?;
            mobile_workspace_directory_relocate::check_registered_boundaries(
                &current_workspace,
                &current_roots,
                &relative,
                "",
            )?;
            let fresh = write::ensure_same_root(&current_workspace, &root, &relative)?;
            if history::observed_head(&root, &fresh)? != (branch.clone(), head)
                || validate(&root, &fresh, branch.as_deref(), head, &remote)? != config
            {
                return Err(unavailable());
            }
            Ok(fresh)
        };
        let remote_refs = runtime.block_on(live(root.canonical_path(), &remote))?;
        let fresh = revalidate()?;
        if catalog(&root, &fresh)? != local {
            return Err(unavailable());
        }
        let token = write::token(
            owner,
            &workspace,
            &root,
            &relative,
            "remoteTagCatalog",
            &json!([scope_token, remote, config, local, remote_refs]),
        )?;
        let mut receipt = payload.clone();
        if operation == WorkspaceGitScopeRemoteTagList {
            receipt["remoteTagToken"] = json!(token);
            receipt["local"] = local;
            receipt["remoteItems"] = rows(&remote_refs);
            return Ok(receipt);
        }
        if payload["remoteTagToken"] != token {
            return Err(unavailable());
        }
        let applying = operation == WorkspaceGitScopeRemoteTagApply;
        if applying {
            receipt
                .as_object_mut()
                .ok_or_else(unavailable)?
                .remove("expectedToken");
            receipt
                .as_object_mut()
                .ok_or_else(unavailable)?
                .remove("confirmed");
        }
        let plan = prepare(&root, &local, &remote_refs, &payload)?;
        let network_write = matches!(plan.action.as_str(), "pushTag" | "deleteRemoteTag");
        if network_write {
            runtime.block_on(same_endpoint(root.canonical_path(), &remote))?;
        }
        let review = write::token(
            owner,
            &workspace,
            &root,
            &relative,
            "remoteTagMutation",
            &json!([receipt, token, plan.json()]),
        )?;
        let verified = revalidate()?;
        if catalog(&root, &verified)? != local {
            return Err(unavailable());
        }
        if applying {
            write::check_token(&payload, &review)?;
            if network_write {
                // The exact lease guards the final race between live listing
                // and remote receive-pack. No force or wildcard tag writes.
                runtime.block_on(sync::run(
                    root.canonical_path(),
                    push_args(&remote, &plan)?,
                    "Remote tag mutation",
                ))?;
            } else {
                let oids = plan
                    .changes
                    .as_array()
                    .ok_or_else(unavailable)?
                    .iter()
                    .map(|row| {
                        row["newOid"]
                            .as_str()
                            .map(str::to_owned)
                            .ok_or_else(unavailable)
                    })
                    .collect::<HostResult<BTreeSet<_>>>()?;
                runtime.block_on(fetch_objects(root.canonical_path(), &remote, &oids))?;
                let fresh = revalidate()?;
                if catalog(&root, &fresh)? != local {
                    return Err(unavailable());
                }
                create_fetched(&root, &fresh, &local, &plan)?;
            }
            let after = catalog(&root, &revalidate()?)?;
            if after["canMutate"] != true || local_refs(&after)? != plan.local {
                return Err(unavailable());
            }
            // Confirm live result for writes. Fetch pins the advertised objects
            // locally and does not modify the remote at all.
            if network_write
                && runtime.block_on(live(root.canonical_path(), &remote))? != plan.remote
            {
                return Err(unavailable());
            }
        }
        receipt["reviewToken"] = json!(review);
        receipt["applied"] = json!(applying);
        receipt["plan"] = plan.json();
        Ok(receipt)
    })
    .await
}
