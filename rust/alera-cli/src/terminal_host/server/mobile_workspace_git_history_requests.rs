//! Commit history and the refs it may start from.

use super::*;

pub(super) const MAX_MOBILE_GIT_HISTORY_COMMITS: usize = 100;
pub(super) const MAX_MOBILE_GIT_HISTORY_TOTAL: usize = 1000;
/// Agent worktrees can leave hundreds of branches in an ordinary repository.
/// The limit only keeps a response at a size that a phone can hold.
pub(super) const MAX_MOBILE_GIT_BRANCH_REFS: usize = 4096;
pub(super) const MAX_MOBILE_GIT_GRAPH_PARENTS: usize = 64;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum MobileGitBranchScope {
    Head,
    All,
    Local,
    Remote,
    Favorites,
}

impl MobileGitBranchScope {
    pub(super) fn from_payload(payload: &Value) -> HostResult<Self> {
        match payload.get("branchScope") {
            None => Ok(Self::Head),
            Some(Value::String(value)) => match value.as_str() {
                "head" => Ok(Self::Head),
                "all" => Ok(Self::All),
                "local" => Ok(Self::Local),
                "remote" => Ok(Self::Remote),
                "favorites" => Ok(Self::Favorites),
                _ => Err(HostError::format("Unknown Git branch scope.")),
            },
            _ => Err(HostError::format("Git branch scope must be a string.")),
        }
    }
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::Head => "head",
            Self::All => "all",
            Self::Local => "local",
            Self::Remote => "remote",
            Self::Favorites => "favorites",
        }
    }
}

/// A mobile cursor is a consistency check, not an authorization token.
/// Every page is reconstructed from the current registered repository refs.
/// Its digest binds the requested traversal and the exact already-read prefix.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct MobileGitHistoryCursor {
    pub(super) offset: usize,
    pub(super) fingerprint: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct MobileGitSelectedBranch {
    pub(super) name: String,
    pub(super) remote: bool,
}

/// A visible tag is bound to both its tag object and peeled commit. Renaming,
/// deleting or retargeting it invalidates subsequent history pages and diffs.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct MobileGitSelectedTag {
    pub(super) name: String,
    pub(super) object_oid: String,
    pub(super) commit_oid: String,
}

pub(super) fn mobile_git_selected_tag(payload: &Value) -> HostResult<Option<MobileGitSelectedTag>> {
    let tag: Option<MobileGitSelectedTag> = payload
        .get("selectedTag")
        .map(|value| serde_json::from_value(value.clone()))
        .transpose()
        .map_err(|_| HostError::format("Invalid selected Git tag"))?;
    if let Some(tag) = &tag {
        if tag.name.is_empty()
            || tag.name.len() > 255
            || tag.name.starts_with('-')
            || tag.name.trim() != tag.name
            || !git2::Reference::is_valid_name(&format!("refs/tags/{}", tag.name))
            || [&tag.object_oid, &tag.commit_oid].iter().any(|id| {
                id.len() != 40
                    || !id
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            })
        {
            return Err(HostError::format("Invalid selected Git tag"));
        }
    }
    Ok(tag)
}

pub(super) fn resolve_mobile_git_tag(
    repo: &Repository,
    tag: &MobileGitSelectedTag,
) -> HostResult<Oid> {
    let reference = repo
        .find_reference(&format!("refs/tags/{}", tag.name))
        .map_err(|_| HostError::state("Selected tag changed; refresh tags"))?;
    let object =
        Oid::from_str(&tag.object_oid).map_err(|_| HostError::format("Invalid tag object"))?;
    let expected =
        Oid::from_str(&tag.commit_oid).map_err(|_| HostError::format("Invalid tag commit"))?;
    if reference.target() != Some(object)
        || reference.peel_to_commit().map(|commit| commit.id()).ok() != Some(expected)
    {
        return Err(HostError::state("Selected tag changed; refresh tags"));
    }
    Ok(expected)
}

#[derive(Default, Clone)]
pub(super) struct MobileGitHistoryPage {
    pub(super) enabled: bool,
    pub(super) cursor: Option<MobileGitHistoryCursor>,
    pub(super) selected_branch: Option<MobileGitSelectedBranch>,
    pub(super) saved_branch_ref: Option<String>,
    pub(super) selected_tag: Option<MobileGitSelectedTag>,
    pub(super) known_snapshot: Option<MobileGitHistorySnapshot>,
    pub(super) delta_enabled: bool,
    pub(super) workspace_identity: Option<String>,
}

/// An entire loaded prefix, including the final page, not a paging cursor.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct MobileGitHistorySnapshot {
    pub(super) count: usize,
    pub(super) roots_fingerprint: String,
    pub(super) fingerprint: String,
}

impl MobileGitHistorySnapshot {
    pub(super) fn valid(&self) -> bool {
        (1..=MAX_MOBILE_GIT_HISTORY_TOTAL).contains(&self.count)
            && [&self.roots_fingerprint, &self.fingerprint]
                .iter()
                .all(|hash| {
                    hash.len() == 64
                        && hash
                            .bytes()
                            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
                })
    }

    pub(super) fn new(
        roots_fingerprint: String,
        prefix: &Sha256,
        count: usize,
        truncated: bool,
    ) -> Self {
        let mut digest = prefix.clone();
        digest.update(b"mobile-git-history-snapshot-v1");
        digest.update([u8::from(truncated)]);
        Self {
            count,
            roots_fingerprint,
            fingerprint: hex::encode(digest.finalize()),
        }
    }
}

impl MobileGitHistoryPage {
    pub(super) fn from_payload(payload: &Value, scope: MobileGitBranchScope) -> HostResult<Self> {
        let enabled = match payload.get("paged") {
            None => false,
            Some(Value::Bool(value)) => *value,
            _ => return Err(HostError::format("paged must be a boolean.")),
        };
        if !enabled && (payload.get("cursor").is_some() || payload.get("selectedBranch").is_some())
        {
            return Err(HostError::format(
                "Git history pagination must be explicitly enabled.",
            ));
        }
        let cursor: Option<MobileGitHistoryCursor> = payload
            .get("cursor")
            .map(|value| serde_json::from_value(value.clone()))
            .transpose()
            .map_err(|_| HostError::format("Invalid Git history cursor."))?;
        if cursor.as_ref().is_some_and(|cursor| {
            cursor.offset == 0
                || cursor.offset >= MAX_MOBILE_GIT_HISTORY_TOTAL
                || cursor.fingerprint.len() != 64
                || !cursor
                    .fingerprint
                    .bytes()
                    .all(|byte| byte.is_ascii_hexdigit())
        }) {
            return Err(HostError::format("Invalid Git history cursor."));
        }
        let selected_branch: Option<MobileGitSelectedBranch> = payload
            .get("selectedBranch")
            .map(|value| serde_json::from_value(value.clone()))
            .transpose()
            .map_err(|_| HostError::format("Invalid selected Git branch."))?;
        if selected_branch.as_ref().is_some_and(|branch| {
            scope != MobileGitBranchScope::All
                || branch.name.is_empty()
                || branch.name.len() > 1024
                || branch.name.chars().any(char::is_control)
        }) {
            return Err(HostError::format("Invalid selected Git branch."));
        }
        let selected_tag = mobile_git_selected_tag(payload)?;
        if selected_tag.is_some()
            && (!enabled || scope != MobileGitBranchScope::All || selected_branch.is_some())
        {
            return Err(HostError::format(
                "Tag history requires a paged, exclusive tag selection",
            ));
        }
        let known_snapshot: Option<MobileGitHistorySnapshot> = payload
            .get("knownSnapshot")
            .map(|value| serde_json::from_value(value.clone()))
            .transpose()
            .map_err(|_| HostError::format("Invalid Git history snapshot"))?;
        if known_snapshot
            .as_ref()
            .is_some_and(|snapshot| !enabled || cursor.is_some() || !snapshot.valid())
        {
            return Err(HostError::format("Invalid Git history snapshot"));
        }
        // Resolve only against the same bounded direct branch inventory used
        // for ordinary history. This is an exclusive initial/refresh
        // selection, never an arbitrary revparse or an alternative cursor.
        // A known snapshot is checked only AFTER resolving this name into
        // the exact current local/remote branch and ordinary scope identity.
        let saved_branch_ref = match payload.get("savedBranchRef") {
            None => None,
            Some(Value::String(name))
                if enabled
                    && scope == MobileGitBranchScope::All
                    && cursor.is_none()
                    && selected_branch.is_none()
                    && selected_tag.is_none()
                    && !name.is_empty()
                    && name != "HEAD"
                    && name.len() <= 1037
                    && !name.chars().any(char::is_control) =>
            {
                Some(name.clone())
            }
            _ => return Err(HostError::format("Invalid saved Git branch selection")),
        };
        let delta_enabled = match payload.get("historyDeltaV1") {
            None | Some(Value::Bool(false)) => false,
            Some(Value::Bool(true)) if enabled => true,
            _ => return Err(HostError::format("Git history delta requires paging")),
        };
        Ok(Self {
            enabled,
            cursor,
            selected_branch,
            saved_branch_ref,
            selected_tag,
            known_snapshot,
            delta_enabled,
            workspace_identity: None,
        })
    }
}

pub(super) struct MobileGitBranchRef {
    pub(super) name: String,
    pub(super) oid: Oid,
    pub(super) remote: bool,
}

pub(super) fn resolve_mobile_git_saved_branch(
    refs: &[MobileGitBranchRef],
    saved: &str,
) -> HostResult<MobileGitSelectedBranch> {
    let mut matches = refs.iter().filter(|reference| {
        reference.name == saved
            || saved.strip_prefix(if reference.remote {
                "refs/remotes/"
            } else {
                "refs/heads/"
            }) == Some(reference.name.as_str())
    });
    let reference = matches
        .next()
        .filter(|_| matches.next().is_none())
        .ok_or_else(|| {
            HostError::state("Saved Git branch is missing or ambiguous. Refresh branch selection.")
        })?;
    Ok(MobileGitSelectedBranch {
        name: reference.name.clone(),
        remote: reference.remote,
    })
}

/// Enumerate only direct local/remote-tracking branches of this exact repo.
/// Never resolve a mobile-provided ref, tag, reflog entry or arbitrary object.
/// Fail rather than silently discard part of a very wide reference inventory.
pub(super) fn mobile_git_branch_refs(repo: &Repository) -> HostResult<Vec<MobileGitBranchRef>> {
    let mut peels = mobile_workspace_git_ref_scan::CommitPeels::default();
    mobile_git_branch_refs_with_peels(repo, &mut peels)
}

pub(super) fn mobile_git_branch_refs_with_peels(
    repo: &Repository,
    peels: &mut mobile_workspace_git_ref_scan::CommitPeels,
) -> HostResult<Vec<MobileGitBranchRef>> {
    // One libgit2 iterator covers both branch namespaces. Two separate
    // iterators repeat the reference inventory scan before filtering.
    mobile_git_branch_refs_with_filters(repo, peels, &[None])
}

pub(super) fn mobile_git_branch_refs_with_filters(
    repo: &Repository,
    peels: &mut mobile_workspace_git_ref_scan::CommitPeels,
    filters: &[Option<git2::BranchType>],
) -> HostResult<Vec<MobileGitBranchRef>> {
    let mut refs = Vec::new();
    for &filter in filters {
        let branches = repo
            .branches(filter)
            .map_err(|error| HostError::state(format!("Git branches failed: {error}")))?;
        for item in branches {
            let (branch, kind) =
                item.map_err(|error| HostError::state(format!("Git branches failed: {error}")))?;
            let reference = branch.get();
            // origin/HEAD is usually a symbolic alias, not another branch.
            if reference.symbolic_target_bytes().is_some() {
                continue;
            }
            let name = branch
                .name()
                .map_err(|error| HostError::state(format!("Git branch name failed: {error}")))?
                .ok_or_else(|| HostError::state("Git branch name is not Unicode."))?;
            if name.len() > 1024 {
                return Err(HostError::state(
                    "Git branch name is too long for mobile history.",
                ));
            }
            let oid = peels
                .peel(reference)
                .map_err(|error| HostError::state(format!("Git branch tip failed: {error}")))?;
            refs.push(MobileGitBranchRef {
                name: name.to_owned(),
                oid,
                remote: kind == git2::BranchType::Remote,
            });
            if refs.len() > MAX_MOBILE_GIT_BRANCH_REFS {
                return Err(HostError::state(format!(
                    "This repository has more than {MAX_MOBILE_GIT_BRANCH_REFS} branches. Use HEAD to see its history."
                )));
            }
        }
    }
    refs.sort_by(|a, b| (a.remote, &a.name).cmp(&(b.remote, &b.name)));
    Ok(refs)
}

pub(super) fn mobile_git_include_branches(payload: &Value) -> HostResult<bool> {
    match payload.get("includeBranches") {
        None => Ok(false),
        Some(Value::Bool(value)) => Ok(*value),
        _ => Err(HostError::format("includeBranches must be a boolean.")),
    }
}

pub(super) async fn read_mobile_workspace_git_history(
    runtime_store: &RuntimeStore,
    payload: &Value,
) -> HostResult<Value> {
    let workspace = workspace_for_mobile_git_read(runtime_store, payload).await?;
    let limit = payload
        .get("limit")
        .and_then(Value::as_u64)
        .and_then(|n| usize::try_from(n).ok())
        .unwrap_or(40);
    if limit == 0 || limit > MAX_MOBILE_GIT_HISTORY_COMMITS {
        return Err(HostError::format(
            "Git history limit must be between 1 and 100",
        ));
    }
    let scope = MobileGitBranchScope::from_payload(payload)?;
    let mut page = MobileGitHistoryPage::from_payload(payload, scope)?;
    page.workspace_identity =
        Some(json!([workspace.id, workspace.project_id, workspace.instance_id]).to_string());
    let favorites: Vec<String> = if scope == MobileGitBranchScope::Favorites {
        runtime_store
            .git_favorite_branches_for_workspace(&workspace.path)
            .await
            .map_err(|_| {
                HostError::state("Shared favorites are unavailable for this registered workspace.")
            })?
    } else if mobile_workspace_git_history_identity::needs_optional_favorites(scope, &page) {
        // Favorites are optional decorations outside the strict Favorites view.
        runtime_store
            .git_favorite_branches_for_workspace(&workspace.path)
            .await
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let roots = known_mobile_git_read_roots(runtime_store, &workspace.path).await?;
    spawn_blocking_workspace("Workspace Git history", move || {
        let root = open_mobile_git_read_root(&workspace.path, roots)?;
        let repo = open_mobile_git_repository(root.canonical_path())?;
        let mut result = workspace_git_history_page_in_repository(
            &repo,
            root.canonical_path(),
            limit,
            scope,
            &favorites,
            &page,
        )?;
        result["detachedHead"] = json!(repo.head_detached().unwrap_or(false));
        result["checkoutSupported"] = json!(true);
        Ok(result)
    })
    .await
}

#[cfg(test)]
pub(super) fn workspace_git_history(root: &Path, limit: usize) -> HostResult<Value> {
    workspace_git_history_scoped(root, limit, MobileGitBranchScope::Head, &[])
}

#[cfg(test)]
pub(super) fn workspace_git_history_scoped(
    root: &Path,
    limit: usize,
    scope: MobileGitBranchScope,
    favorites: &[String],
) -> HostResult<Value> {
    workspace_git_history_page(
        root,
        limit,
        scope,
        favorites,
        &MobileGitHistoryPage::default(),
    )
}

#[cfg(test)]
pub(super) fn workspace_git_history_page(
    root: &Path,
    limit: usize,
    scope: MobileGitBranchScope,
    favorites: &[String],
    page: &MobileGitHistoryPage,
) -> HostResult<Value> {
    let repo = open_mobile_git_repository(root)?;
    workspace_git_history_page_in_repository(&repo, root, limit, scope, favorites, page)
}

pub(super) fn workspace_git_history_page_in_repository(
    repo: &Repository,
    root: &Path,
    limit: usize,
    scope: MobileGitBranchScope,
    favorites: &[String],
    page: &MobileGitHistoryPage,
) -> HostResult<Value> {
    let favorites: std::collections::HashSet<&str> = favorites.iter().map(String::as_str).collect();
    let reference = repo
        .head()
        .map_err(|_| HostError::state("Workspace has no Git commits."))?;
    let branch = reference.shorthand().unwrap_or("HEAD").to_string();
    let mut peels = mobile_workspace_git_ref_scan::CommitPeels::default();
    let tag_tip = page
        .selected_tag
        .as_ref()
        .map(|tag| resolve_mobile_git_tag(repo, tag))
        .transpose()?;
    let refs = if scope == MobileGitBranchScope::Head || tag_tip.is_some() {
        Vec::new()
    } else {
        mobile_git_branch_refs_with_peels(repo, &mut peels)?
    };
    // Normalize the saved name into the ordinary exact branch selection
    // before constructing the cursor/snapshot identity. Subsequent pages,
    // refresh and comparison use the same selectedBranch as legacy clients.
    let resolved_page;
    let page = if let Some(saved) = &page.saved_branch_ref {
        let mut resolved = page.clone();
        resolved.selected_branch = Some(resolve_mobile_git_saved_branch(&refs, saved)?);
        resolved.saved_branch_ref = None;
        resolved_page = resolved;
        &resolved_page
    } else {
        page
    };
    let selected = refs
        .iter()
        .filter(|reference| match scope {
            MobileGitBranchScope::Head => false,
            MobileGitBranchScope::All => true,
            MobileGitBranchScope::Local => !reference.remote,
            MobileGitBranchScope::Remote => reference.remote,
            // Classic stores branch shorthand names. A matching local and remote
            // shorthand is not silently resolved into a different arbitrary ref.
            MobileGitBranchScope::Favorites => {
                !reference.remote && favorites.contains(reference.name.as_str())
            }
        })
        .filter(|reference| {
            page.selected_branch.as_ref().is_none_or(|branch| {
                branch.name == reference.name && branch.remote == reference.remote
            })
        })
        .collect::<Vec<_>>();
    if page.selected_branch.is_some() && selected.len() != 1 {
        return Err(HostError::state(
            "Selected Git branch no longer exists. Refresh branch selection.",
        ));
    }
    let include_head = page.selected_branch.is_none()
        && tag_tip.is_none()
        && matches!(
            scope,
            MobileGitBranchScope::Head | MobileGitBranchScope::All
        );
    let head_oid = if include_head {
        Some(
            peels
                .peel(&reference)
                .map_err(|error| HostError::state(format!("Git HEAD failed: {error}")))?,
        )
    } else {
        None
    };
    let mut response = json!({"branch":branch, "branchScope":scope.as_str(),
        "commits":[], "truncated":false});
    let mut fingerprint = mobile_workspace_git_history_identity::populate(
        &mut response,
        root,
        scope,
        head_oid,
        &selected,
        &favorites,
        page,
    )?;
    if selected.is_empty() && !include_head && tag_tip.is_none() {
        if page.cursor.is_some() {
            return Err(HostError::state(
                "Git history changed. Refresh before loading more.",
            ));
        }
        return Ok(response);
    }
    let offset = page.cursor.as_ref().map_or(0, |cursor| cursor.offset);
    let limit = if page.enabled {
        limit.min(MAX_MOBILE_GIT_HISTORY_TOTAL - offset)
    } else {
        limit
    };
    let roots_digest = fingerprint.clone().finalize();
    let roots_fingerprint = hex::encode(roots_digest);
    let snapshot_eligible = page.enabled && mobile_workspace_git_history_cache::eligible(repo);
    // Stable scope excludes moving tips but includes the exact registered
    // workspace instance and selected branch/tag. An old proof never grants
    // access to objects; all reused IDs must be in the fresh traversal.
    let delta_scope = (snapshot_eligible && page.delta_enabled).then(|| json!({
        "root": root, "workspace": page.workspace_identity, "scope": scope.as_str(),
        "branch": page.selected_branch.as_ref().map(|branch| json!({"name":branch.name,"remote":branch.remote})),
        "tag": page.selected_tag,
    }).to_string());
    let known = page
        .known_snapshot
        .as_ref()
        .filter(|snapshot| snapshot_eligible && snapshot.roots_fingerprint == roots_fingerprint);
    let previous = delta_scope
        .as_ref()
        .zip(page.known_snapshot.as_ref())
        .filter(|(_, proof)| proof.roots_fingerprint != roots_fingerprint)
        .and_then(|(key, proof)| mobile_workspace_git_history_delta::get(key, proof));
    let target = previous.as_ref().map_or(0, |ids| {
        (ids.len() + limit).min(MAX_MOBILE_GIT_HISTORY_TOTAL) + 1
    });
    let required = (offset + limit + 1)
        .max(known.map_or(0, |snapshot| snapshot.count + 1))
        .max(target);
    let cache_key = snapshot_eligible.then(|| roots_digest.into());
    let make_walk = || {
        mobile_workspace_git_history_cache::build_walk(
            repo,
            head_oid,
            selected.iter().map(|reference| reference.oid),
            tag_tip,
        )
    };
    // Only a single branch/HEAD root admits a linear proof. The cache
    // eligibility check excludes shallow/grafted/replacement histories.
    let single_root = if snapshot_eligible && tag_tip.is_none() {
        match (head_oid, selected.as_slice()) {
            (Some(id), []) => Some(id),
            (None, [reference]) => Some(reference.oid),
            _ => None,
        }
    } else {
        None
    };
    let ids = match (cache_key, single_root) {
        // Prove current history from Git, then reuse the fresh traversal for
        // later pages. Never use an old cached prefix as a fresh receipt.
        (Some(key), Some(tip)) if known.is_some() || previous.is_some() => {
            mobile_workspace_git_history_cache::revalidate_single_root_history_ids(
                key, required, repo, tip,
            )?
        }
        (Some(key), None) if known.is_some() || previous.is_some() => {
            mobile_workspace_git_history_cache::revalidate_history_ids(key, required, make_walk)?
        }
        (Some(key), Some(tip)) if offset == 0 => {
            mobile_workspace_git_history_cache::single_root_first_page_ids(
                key, required, repo, tip,
            )?
        }
        _ => mobile_workspace_git_history_cache::history_ids(
            cache_key,
            required,
            offset > 0,
            make_walk,
        )?,
    };
    if let Some(known) = known {
        if ids.len() >= known.count {
            let mut prefix = fingerprint.clone();
            for id in &ids[..known.count] {
                prefix.update(id.as_bytes());
            }
            let truncated = ids.len() > known.count;
            let current = MobileGitHistorySnapshot::new(
                roots_fingerprint.clone(),
                &prefix,
                known.count,
                truncated,
            );
            if &current == known {
                if let Some(key) = &delta_scope {
                    mobile_workspace_git_history_delta::remember(
                        key,
                        &current,
                        &ids[..known.count],
                    );
                }
                response["snapshot"] = json!(current);
                response["unchanged"] = json!(true);
                response["truncated"] = json!(truncated);
                if truncated && known.count < MAX_MOBILE_GIT_HISTORY_TOTAL {
                    response["nextCursor"] = json!({"offset":known.count,
                        "fingerprint":hex::encode(prefix.finalize())});
                }
                return Ok(response);
            }
        }
    }
    if let Some((old, base)) = previous.as_ref().zip(page.known_snapshot.as_ref()) {
        if let Some((count, edits)) = mobile_workspace_git_history_delta::plan(old, &ids, limit) {
            let truncated = ids.len() > count;
            let mut prefix = fingerprint.clone();
            for id in &ids[..count] {
                prefix.update(id.as_bytes());
            }
            let proof =
                MobileGitHistorySnapshot::new(roots_fingerprint.clone(), &prefix, count, truncated);
            let mut rows = Vec::with_capacity(edits.len());
            for edit in edits {
                rows.push(match edit {
                    mobile_workspace_git_history_delta::Edit::Reuse(start, len) => {
                        json!([start, len])
                    }
                    mobile_workspace_git_history_delta::Edit::New(id) => {
                        mobile_git_history_commit(repo, id, true)?
                    }
                });
            }
            let order = mobile_workspace_git_history_delta::order_fingerprint(
                &proof,
                truncated,
                &ids[..count],
            );
            response["historyDelta"] = json!({"base":base,"rows":rows,"orderFingerprint":order});
            response["snapshot"] = json!(proof);
            response["truncated"] = json!(truncated);
            if truncated && count < MAX_MOBILE_GIT_HISTORY_TOTAL {
                response["nextCursor"] =
                    json!({"offset":count,"fingerprint":hex::encode(prefix.finalize())});
            }
            if let Some(key) = &delta_scope {
                mobile_workspace_git_history_delta::remember(key, &proof, &ids[..count]);
            }
            return Ok(response);
        }
    }
    if ids.len() < offset {
        return Err(HostError::state(
            "Git history changed. Refresh before loading more.",
        ));
    }
    for id in &ids[..offset] {
        fingerprint.update(id.as_bytes());
    }
    if let Some(cursor) = &page.cursor {
        if hex::encode(fingerprint.clone().finalize()) != cursor.fingerprint {
            return Err(HostError::state(
                "Git history changed. Refresh before loading more.",
            ));
        }
    }
    let mut commits = Vec::new();
    let truncated = ids.len() > offset + limit;
    for &id in ids.iter().skip(offset).take(limit) {
        if page.enabled {
            fingerprint.update(id.as_bytes());
        }
        commits.push(mobile_git_history_commit(
            repo,
            id,
            page.enabled || scope != MobileGitBranchScope::Head,
        )?);
    }
    let loaded = offset + commits.len();
    response["commits"] = Value::Array(commits);
    response["truncated"] = json!(truncated);
    if snapshot_eligible && loaded > 0 {
        let proof =
            MobileGitHistorySnapshot::new(roots_fingerprint, &fingerprint, loaded, truncated);
        if let Some(key) = &delta_scope {
            mobile_workspace_git_history_delta::remember(key, &proof, &ids[..loaded]);
        }
        response["snapshot"] = json!(proof);
    }
    if page.enabled && truncated && loaded < MAX_MOBILE_GIT_HISTORY_TOTAL {
        response["nextCursor"] =
            json!({"offset":loaded, "fingerprint":hex::encode(fingerprint.finalize())});
    }
    Ok(response)
}

pub(super) fn mobile_git_history_commit(
    repo: &Repository,
    id: Oid,
    graph: bool,
) -> HostResult<Value> {
    let commit = repo
        .find_commit(id)
        .map_err(|error| HostError::state(format!("Git history failed: {error}")))?;
    if graph && commit.parent_count() > MAX_MOBILE_GIT_GRAPH_PARENTS {
        return Err(HostError::state(
            "Git merge exceeds the mobile 64-parent topology limit.",
        ));
    }
    Ok(json!({
        "id": id.to_string(),
        "summary": commit.summary().ok().flatten().unwrap_or("").chars().take(240).collect::<String>(),
        "message": commit.message().unwrap_or("").chars().take(8192).collect::<String>(),
        "author": commit.author().name().unwrap_or("").chars().take(180).collect::<String>(),
        "timestamp": commit.time().seconds(),
        "parents": commit.parent_ids().map(|parent| parent.to_string()).take(if graph {MAX_MOBILE_GIT_GRAPH_PARENTS} else {8}).collect::<Vec<_>>(),
    }))
}

#[cfg(test)]
#[path = "mobile_workspace_git_history_requests_tests.rs"]
mod tests;
