//! Exact local tag catalog and reviewed ref-only mutations for nested Git roots.
use super::*;
use git2::{ErrorCode, ObjectType, RepositoryState};
#[path = "mobile_workspace_git_scope_remote_tags.rs"]
pub(in super::super) mod remote_tags;
const MAX_TAGS: usize = 512;
const MAX_SCAN: usize = 4096;

fn unavailable() -> HostError {
    HostError::state("Nested tag state changed or is unsupported. Refresh and review again.")
}
fn git_error(_: git2::Error) -> HostError {
    unavailable()
}

fn refname(root: &WorkspaceNestedGitRoot, name: &str) -> HostResult<String> {
    branches::branch_name(name)?;
    let reference = format!("refs/tags/{name}");
    let git = root.canonical_path().join(".git");
    branches::metadata_path(&git, &reference)?;
    branches::metadata_path(&git, &format!("logs/{reference}"))?;
    Ok(reference)
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Tag {
    pub(super) name: String,
    pub(super) oid: Oid,
    pub(super) commit: Oid,
    annotated: bool,
    summary: String,
}
impl Tag {
    fn json(&self) -> Value {
        json!({"name":self.name,"oid":self.oid.to_string(),"commitOid":self.commit.to_string(),
            "annotated":self.annotated,"summary":self.summary})
    }
}

pub(super) fn exact(
    root: &WorkspaceNestedGitRoot,
    repo: &Repository,
    name: &str,
) -> HostResult<Tag> {
    let reference = repo
        .find_reference(&refname(root, name)?)
        .map_err(git_error)?;
    if reference.symbolic_target().map_err(git_error)?.is_some() {
        return Err(unavailable());
    }
    let oid = reference.target().ok_or_else(unavailable)?;
    let object = repo.find_object(oid, None).map_err(git_error)?;
    let annotated = object.kind() == Some(ObjectType::Tag);
    if !annotated && object.kind() != Some(ObjectType::Commit) {
        return Err(unavailable());
    }
    let commit = object.peel_to_commit().map_err(git_error)?;
    let summary = if annotated {
        let tag = object.as_tag().ok_or_else(unavailable)?;
        tag.message()
            .ok()
            .flatten()
            .unwrap_or("")
            .lines()
            .next()
            .unwrap_or("")
            .chars()
            .take(300)
            .collect()
    } else {
        commit
            .summary()
            .ok()
            .flatten()
            .unwrap_or("")
            .chars()
            .take(300)
            .collect()
    };
    Ok(Tag {
        name: name.into(),
        oid,
        commit: commit.id(),
        annotated,
        summary,
    })
}

fn catalog(root: &WorkspaceNestedGitRoot, repo: &Repository) -> HostResult<Value> {
    branches::independent(root, repo)?;
    let git = root.canonical_path().join(".git");
    for name in ["refs/tags", "logs/refs/tags"] {
        branches::metadata_path(&git, name)?;
    }
    let mut items = Vec::new();
    let mut omitted = 0;
    let mut truncated = false;
    for (i, reference) in repo
        .references_glob("refs/tags/*")
        .map_err(git_error)?
        .enumerate()
    {
        if i == MAX_SCAN || items.len() == MAX_TAGS {
            truncated = true;
            break;
        }
        let reference = reference.map_err(git_error)?;
        let Some(name) = reference
            .name()
            .ok()
            .and_then(|n| n.strip_prefix("refs/tags/"))
        else {
            omitted += 1;
            continue;
        };
        match exact(root, repo, name) {
            Ok(tag) => items.push(tag),
            Err(_) => omitted += 1,
        }
    }
    items.sort_by(|a, b| a.name.cmp(&b.name));
    // Names with platform-dependent case/prefix conflicts are read-only.
    let mut folded = std::collections::BTreeSet::new();
    let ambiguous = items
        .iter()
        .any(|tag| !folded.insert(tag.name.to_lowercase()));
    Ok(
        json!({"items":items.iter().map(Tag::json).collect::<Vec<_>>(),"truncated":truncated,
        "omitted":omitted,"canMutate":repo.state()==RepositoryState::Clean&&!truncated&&omitted==0&&!ambiguous}),
    )
}

fn name_available(state: &Value, name: &str) -> HostResult<()> {
    let folded = name.to_lowercase();
    if state["items"]
        .as_array()
        .ok_or_else(unavailable)?
        .iter()
        .any(|item| {
            item["name"].as_str().is_none_or(|other| {
                let other = other.to_lowercase();
                other == folded
                    || other.starts_with(&format!("{folded}/"))
                    || folded.starts_with(&format!("{other}/"))
            })
        })
    {
        return Err(HostError::state(
            "Tag name already exists or conflicts with another ref.",
        ));
    }
    Ok(())
}

fn prepare(
    root: &WorkspaceNestedGitRoot,
    repo: &Repository,
    state: &Value,
    head: Oid,
    payload: &Value,
) -> HostResult<Value> {
    if state["canMutate"] != true {
        return Err(unavailable());
    }
    let action = require_string_key(payload, "action")?;
    let name = require_string_key(payload, "name")?;
    let reference = refname(root, &name)?;
    let target = history::oid(&require_string_key(payload, "commitOid")?)?;
    match action.as_str() {
        "create" => {
            if !payload["tagOid"].is_null() {
                return Err(unavailable());
            }
            name_available(state, &name)?;
            match repo.find_reference(&reference) {
                Err(e) if e.code() == ErrorCode::NotFound => {}
                _ => return Err(unavailable()),
            }
            // Only an exact commit already reachable from the observed HEAD.
            repo.find_commit(target).map_err(git_error)?;
            if target != head && !repo.graph_descendant_of(head, target).map_err(git_error)? {
                return Err(unavailable());
            }
            let signature = match &payload["message"] {
                Value::Null => Value::Null,
                Value::String(message)
                    if !message.trim().is_empty()
                        && message.len() <= 4096
                        && !message
                            .chars()
                            .any(|c| c.is_control() && c != '\n' && c != '\t') =>
                {
                    let sig=repo.signature().map_err(|_|HostError::state("Configure Git user.name and user.email before creating an annotated tag."))?;
                    json!([sig.name().unwrap_or(""), sig.email().unwrap_or("")])
                }
                _ => return Err(HostError::format("Invalid annotated tag message.")),
            };
            // Signature is included only in the hash, not the review response.
            Ok(json!([
                action,
                name,
                target.to_string(),
                payload["message"],
                signature
            ]))
        }
        "delete" => {
            if !payload["message"].is_null() {
                return Err(unavailable());
            }
            let oid = history::oid(&require_string_key(payload, "tagOid")?)?;
            let tag = exact(root, repo, &name)?;
            if tag.oid != oid
                || tag.commit != target
                || !state["items"]
                    .as_array()
                    .is_some_and(|rows| rows.contains(&tag.json()))
            {
                return Err(unavailable());
            }
            Ok(json!([action, tag.json()]))
        }
        _ => Err(unavailable()),
    }
}

pub(in super::super) async fn handle(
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
    ];
    if operation != WorkspaceGitScopeTagList {
        keys.extend([
            "tagToken",
            "action",
            "name",
            "commitOid",
            "tagOid",
            "message",
        ]);
        if operation == WorkspaceGitScopeTagApply {
            keys.extend(["expectedToken", "confirmed"]);
        }
    }
    if !matches!(
        operation,
        WorkspaceGitScopeTagList | WorkspaceGitScopeTagReview | WorkspaceGitScopeTagApply
    ) || !write::keys_exact(payload, &keys)
        || (operation == WorkspaceGitScopeTagApply && payload["confirmed"] != true)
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
    let roots = known_workspace_paths(store).await?;
    let store = store.clone();
    let payload = payload.clone();
    let runtime = tokio::runtime::Handle::current();
    spawn_blocking_workspace("Reviewed nested tags", move || {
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
        let state = catalog(&root, &repo)?;
        let token = write::token(
            owner,
            &workspace,
            &root,
            &relative,
            "tagCatalog",
            &json!([scope_token, state]),
        )?;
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
                || current_roots.iter().any(|path| !roots.contains(path))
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
            if history::observed_head(&root, &fresh)? != (branch.clone(), head) {
                return Err(unavailable());
            }
            Ok(fresh)
        };
        let fresh = revalidate()?;
        if catalog(&root, &fresh)? != state {
            return Err(unavailable());
        }
        let mut receipt = payload.clone();
        if operation == WorkspaceGitScopeTagList {
            for (key, value) in state.as_object().ok_or_else(unavailable)? {
                receipt[key] = value.clone();
            }
            receipt["tagToken"] = json!(token);
            return Ok(receipt);
        }
        if payload["tagToken"] != token {
            return Err(unavailable());
        }
        let applying = operation == WorkspaceGitScopeTagApply;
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
        let plan = prepare(&root, &fresh, &state, head, &payload)?;
        let review_token = write::token(
            owner,
            &workspace,
            &root,
            &relative,
            "tagMutation",
            &json!([receipt, plan]),
        )?;
        let verified = revalidate()?;
        if catalog(&root, &verified)? != state
            || prepare(&root, &verified, &state, head, &payload)? != plan
        {
            return Err(unavailable());
        }
        let mut result = Value::Null;
        if applying {
            write::check_token(&payload, &review_token)?;
            let name = require_string_key(&payload, "name")?;
            let reference = refname(&root, &name)?;
            let target = history::oid(&require_string_key(&payload, "commitOid")?)?;
            let mut expected = state["items"].as_array().ok_or_else(unavailable)?.clone();
            if payload["action"] == "create" {
                let object = verified.find_commit(target).map_err(git_error)?;
                // libgit2's force=false creation never overwrites an existing ref.
                let oid = if let Some(message) = payload["message"].as_str() {
                    let sig = verified.signature().map_err(git_error)?;
                    verified
                        .tag(&name, object.as_object(), &sig, message, false)
                        .map_err(git_error)?
                } else {
                    verified
                        .tag_lightweight(&name, object.as_object(), false)
                        .map_err(git_error)?
                };
                let actual = exact(&root, &verified, &name)?;
                if actual.oid != oid
                    || actual.commit != target
                    || actual.annotated != payload["message"].is_string()
                {
                    return Err(unavailable());
                }
                result = actual.json();
                expected.push(result.clone());
                expected.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
            } else {
                // Lock the exact tag ref and re-check its direct object OID.
                let mut tx = verified.transaction().map_err(git_error)?;
                tx.lock_ref(&reference).map_err(git_error)?;
                let tag = exact(&root, &verified, &name)?;
                if payload["tagOid"] != tag.oid.to_string() || tag.commit != target {
                    return Err(unavailable());
                }
                tx.remove(&reference).map_err(git_error)?;
                tx.commit().map_err(git_error)?;
                expected.retain(|item| item["name"] != name);
            }
            let after = catalog(&root, &revalidate()?)?;
            if after["items"] != json!(expected)
                || after["omitted"] != 0
                || after["truncated"] != false
            {
                return Err(unavailable());
            }
        }
        receipt["reviewToken"] = json!(review_token);
        receipt["applied"] = json!(applying);
        receipt["createdTag"] = result;
        Ok(receipt)
    })
    .await
}
