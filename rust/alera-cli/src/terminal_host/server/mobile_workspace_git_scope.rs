//! Read-only nested source-control scope. No legacy mutation route accepts
//! this scope; every status and patch request revalidates its exact root.
use super::*;
use alera_core::runtime::WorkspaceStatus;
use alera_core::workspace_files::{
    WorkspaceNestedGitKind, WorkspaceNestedGitRoot, open_workspace_nested_git_inspection_root,
    open_workspace_nested_git_root,
};

#[path = "mobile_workspace_git_scope_branches.rs"]
pub(super) mod branches;
#[path = "mobile_workspace_git_scope_history.rs"]
pub(super) mod history;
#[path = "mobile_workspace_git_scope_read.rs"]
mod inspection;
#[path = "mobile_workspace_git_scope_integrate.rs"]
pub(super) mod integrate;
#[path = "mobile_workspace_git_scope_stash.rs"]
pub(super) mod stash;
#[path = "mobile_workspace_git_scope_sync.rs"]
pub(super) mod sync;
#[path = "mobile_workspace_git_scope_tags.rs"]
pub(super) mod tags;
#[path = "mobile_workspace_git_scope_write.rs"]
pub(super) mod write;

static SCOPE_GATE: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn portable_path(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= 4096
        && !path.contains('\u{fffd}')
        && !is_protected_workspace_path(Path::new(path))
        && path.split('/').all(|part| {
            !matches!(part, "" | "." | "..")
                && part.len() <= 255
                && !part.chars().any(|c| {
                    c.is_control() || matches!(c, '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
                })
        })
}

fn verify_repository(root: &WorkspaceNestedGitRoot) -> HostResult<Repository> {
    let git_dir = root.canonical_path().join(".git");
    for name in [
        "objects",
        "objects/info",
        "objects/pack",
        "refs",
        "HEAD",
        "config",
        "index",
        "packed-refs",
    ] {
        let path = git_dir.join(name);
        match std::fs::symlink_metadata(&path) {
            Ok(metadata)
                if metadata.file_type().is_symlink()
                    || dunce::canonicalize(&path).ok().as_ref() != Some(&path) =>
            {
                return Err(HostError::state(
                    "Nested Git metadata contains a redirected path.",
                ));
            }
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Err(HostError::state("Nested Git metadata cannot be verified.")),
        }
    }
    let repo = open_mobile_git_repository(root.canonical_path())?;
    if dunce::canonicalize(repo.path()).ok().as_ref() != Some(&git_dir)
        || repo.is_bare()
        || repo.is_worktree()
    {
        return Err(HostError::state(
            "Select an independent nested Git repository.",
        ));
    }
    // Reject external Git directory redirection and alternate object stores
    // instead of following another repository's metadata.
    for name in [
        "commondir",
        "objects/info/alternates",
        "objects/info/http-alternates",
    ] {
        match std::fs::symlink_metadata(git_dir.join(name)) {
            Ok(_) => {
                return Err(HostError::state(
                    "Nested Git metadata uses an unsupported external store.",
                ));
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Err(HostError::state("Nested Git metadata cannot be verified.")),
        }
    }
    Ok(repo)
}

fn scope_status(root: &WorkspaceNestedGitRoot, repo: &Repository) -> HostResult<Value> {
    let linked = root.kind() != WorkspaceNestedGitKind::Independent;
    let mut status = workspace_git_status_in_repository(repo, linked)?;
    let items = status["items"].as_array_mut().expect("status items");
    items.retain(|item| {
        item["relativePath"].as_str().is_some_and(|path| {
            portable_path(path) && (!linked || root.validate_regular_path(path).is_ok())
        })
    });
    status["branch"] = json!(
        repo.head()
            .ok()
            .filter(|head| head.is_branch())
            .and_then(|head| head.shorthand().ok().map(str::to_owned))
    );
    status["detachedHead"] = json!(repo.head_detached().unwrap_or(false));
    status["checkoutSupported"] = json!(false);
    Ok(status)
}

// Bounded local refs only: no network requests or linked worktree lookup.
fn local_branch_catalog(repo: &Repository) -> HostResult<Value> {
    const LIMIT: usize = 512;
    let head = repo.head().ok();
    let current = head
        .as_ref()
        .filter(|r| r.is_branch())
        .and_then(|r| r.shorthand().ok())
        .map(str::to_owned);
    let head_oid = head
        .as_ref()
        .and_then(|r| r.peel_to_commit().ok())
        .map(|commit| commit.id().to_string());
    let mut items = Vec::new();
    let mut truncated = false;
    for result in repo
        .branches(Some(git2::BranchType::Local))
        .map_err(|_| HostError::state("Local branches unavailable."))?
    {
        let (branch, _) = result.map_err(|_| HostError::state("Local branches unavailable."))?;
        if items.len() == LIMIT {
            truncated = true;
            break;
        }
        let name = branch
            .name()
            .ok()
            .flatten()
            .ok_or_else(|| HostError::state("Invalid local branch name."))?;
        let oid = branch
            .get()
            .peel_to_commit()
            .map_err(|_| HostError::state("Local branch commit unavailable."))?
            .id();
        items.push(json!({"name": name, "oid": oid.to_string(),
            "current": current.as_deref() == Some(name)}));
    }
    items.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    Ok(json!({"branch": current, "headOid": head_oid, "items": items, "truncated": truncated}))
}

pub(super) async fn handle(
    store: &RuntimeStore,
    operation: MobileWorkspaceFileOperation,
    payload: &Value,
) -> HostResult<Value> {
    let patch = operation == MobileWorkspaceFileOperation::WorkspaceGitScopePatch;
    let mut keys = if patch {
        vec!["workspaceId", "gitRoot", "relativePath", "area"]
    } else {
        vec!["workspaceId", "gitRoot"]
    };
    if patch && payload.get("inspectionToken").is_some() {
        keys.push("inspectionToken");
    } else if !patch && payload.get("inspectLinked").is_some() {
        if payload["inspectLinked"] != true {
            return Err(HostError::format("Invalid linked Git opt-in."));
        }
        keys.push("inspectLinked");
    }
    if !payload.as_object().is_some_and(|object| {
        object.len() == keys.len() && object.keys().all(|key| keys.contains(&key.as_str()))
    }) {
        return Err(HostError::format("Invalid scoped Git arguments."));
    }
    let workspace = workspace_for_mobile_file_request(store, payload).await?;
    if workspace.status != WorkspaceStatus::Active || workspace.archived_at.is_some() {
        return Err(HostError::state("Select an active workspace."));
    }
    let relative_root = require_string_key(payload, "gitRoot")?;
    if !portable_path(&relative_root) {
        return Err(HostError::format("Invalid Git root."));
    }
    let file = if patch {
        Some(require_string_key(payload, "relativePath")?)
    } else {
        None
    };
    if file.as_deref().is_some_and(|path| !portable_path(path)) {
        return Err(HostError::format("Invalid scoped Git file."));
    }
    let area = MobileGitDiffArea::from_payload(payload)?;
    if patch && area.is_none() {
        return Err(HostError::format("Select a Git change area."));
    }
    let roots = known_workspace_paths(store).await?;
    let allow_linked = if patch {
        payload.get("inspectionToken").is_some()
    } else {
        payload["inspectLinked"] == true
    };
    let expected_inspection = payload.get("inspectionToken").cloned();
    spawn_blocking_workspace("Nested Git inspection", move || {
        let _guard = SCOPE_GATE
            .try_lock()
            .map_err(|_| HostError::state("Another nested Git inspection is running."))?;
        let workspace_root = open_validated_mobile_workspace_root(&workspace.path, roots.clone())?;
        mobile_workspace_directory_relocate::check_registered_boundaries(
            &workspace_root,
            &roots,
            &relative_root,
            "",
        )?;
        let root = if allow_linked {open_workspace_nested_git_inspection_root(&workspace_root, &relative_root)}
            else{open_workspace_nested_git_root(&workspace_root,&relative_root)}.map_err(workspace_file_error)?;
        let inspection = inspection::open(&root,&workspace_root,&roots)?;
        let repo=&inspection.repo;
        let linked=root.kind()!=WorkspaceNestedGitKind::Independent;
        let inspection_token=if linked{
            let token=inspection::token(&workspace,&root,&relative_root,&inspection)?;
            if patch&&expected_inspection.as_ref()!=Some(&json!(token)){return Err(HostError::state("Linked Git scope changed; refresh."));}
            Some(token)
        }else{
            if expected_inspection.is_some(){return Err(HostError::state("Linked Git scope changed; refresh."));}
            None
        };
        let mut status = scope_status(&root,repo)?;
        if linked {
            status["linkedCommitSupported"] = json!(write::linked::eligible(&root,repo).is_ok());
            status["linkedIndexSupported"] = json!(write::linked::index_eligible(&root,repo).is_ok());
            if !patch && root.kind()==WorkspaceNestedGitKind::Submodule {
                if let Ok(info)=write::linked::gitlink::unstage_info(&root,&inspection) {
                    status["parentGitlinkUnstage"]=info;
                }
                status["submoduleCheckoutSupported"]=json!(write::linked::gitlink::checkout::eligible(&root,&inspection).is_ok());
            }
        }
        for (key,value) in inspection.info.as_object().expect("inspection info") {
            status[key]=value.clone();
        }
        if !patch {
            // Older clients ignore this optional field. Do not block
            // staging and commit review if branch inspection fails.
            if let Ok(catalog) = if linked {
                inspection::observed_head(&root,repo).map(|(branch,head)|
                    json!({"branch":branch,"headOid":head.to_string(),"truncated":false,
                        "items":branch.as_ref().map(|name|vec![json!({"name":name,"oid":head.to_string(),"current":true})]).unwrap_or_default()}))
            }else{local_branch_catalog(repo)} {
                if catalog["branch"] == status["branch"] {
                    status["localBranches"] = catalog;
                }
            }
            // Keep the legacy checkout identity projection separate from
            // the optional, display-only inventory of shared local refs.
            if linked {
                if let Ok(catalog) = local_branch_catalog(repo) {
                    if catalog["branch"] == status["branch"]
                        && catalog["headOid"] == status["localBranches"]["headOid"]
                        && !catalog["headOid"].is_null()
                    {
                        status["linkedLocalBranches"] = catalog;
                    }
                }
            }
        }
        let mut response = if let Some(file) = file {
            let combined = format!("{relative_root}/{file}");
            mobile_workspace_directory_relocate::check_registered_boundaries(
                &workspace_root,
                &roots,
                &combined,
                "",
            )?;
            // Only a freshly verified changed file in the selected area can
            // be diffed. Never use a path from the outer repository.
            let area = area.expect("validated area");
            let eligible = status["items"].as_array().is_some_and(|items| {
                items.iter().any(|item| {
                    item["relativePath"] == file
                        && match area {
                            MobileGitDiffArea::Staged => item["staged"] == true,
                            MobileGitDiffArea::Unstaged => {
                                item["unstaged"] == true && item["untracked"] == false
                            }
                            MobileGitDiffArea::Untracked => item["untracked"] == true,
                        }
                })
            });
            if !eligible {
                return Err(HostError::state(
                    "Git change area changed; refresh the selected root.",
                ));
            }
            if linked {
                root.validate_regular_path(&file).map_err(workspace_file_error)?;
            }
            if linked{workspace_git_patch_in_repository(repo, &file, false, Some(area))?}
            else{workspace_git_patch_scoped(root.canonical_path(),&file,false,Some(area))?}
        } else {
            std::mem::take(&mut status)
        };
        // Refuse a root that was replaced/redirected during Git inspection.
        let fresh = open_workspace_nested_git_inspection_root(&workspace_root, &relative_root)
            .map_err(workspace_file_error)?;
        if !root.same_identity(&fresh).map_err(workspace_file_error)? {
            return Err(HostError::state("Nested Git repository changed; refresh."));
        }
        let observed=inspection::open(&fresh,&workspace_root,&roots)?;
        if observed.info!=inspection.info {
            return Err(HostError::state("Nested Git ownership changed; refresh."));
        }
        if let Some(token)=inspection_token {
            if inspection::token(&workspace,&fresh,&relative_root,&observed)?!=token{
                return Err(HostError::state("Linked Git scope changed; refresh."));
            }
            if response.get("linkedLocalBranches").is_some()
                && local_branch_catalog(&observed.repo).ok().as_ref()
                    != response.get("linkedLocalBranches")
            {
                response.as_object_mut().expect("scope response").remove("linkedLocalBranches");
            }
            if response["linkedLocalBranches"]["truncated"] == false
                && write::linked::index_eligible(&fresh, &observed.repo).is_ok()
            {
                response["linkedBranchCreateSupported"] = json!(true);
                if let Ok(occupied) = write::linked::branch_checkout::availability(&fresh, &observed.repo) {
                    response["linkedBranchCheckoutOccupied"] = occupied;
                    response["linkedBranchEditSupported"] = json!(true);
                }
            }
            response["inspectionToken"]=json!(token);
        }
        response["workspaceId"] = json!(workspace.id);
        response["gitRoot"] = json!(relative_root);
        Ok(response)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use alera_core::runtime::{LOCAL_HOST_ID, Project, ProjectKind, Workspace, WorkspaceKind};

    fn init_repo(path: &Path, original: &str) -> Repository {
        std::fs::create_dir_all(path).unwrap();
        let repo = Repository::init(path).unwrap();
        // Fixture byte assertions must not inherit the Windows user's
        // global core.autocrlf; production checkout retains Git settings.
        repo.config()
            .unwrap()
            .set_bool("core.autocrlf", false)
            .unwrap();
        std::fs::write(path.join("note.txt"), original).unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(Path::new("note.txt")).unwrap();
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let sig = git2::Signature::now("Test", "test@example.invalid").unwrap();
        repo.commit(Some("HEAD"), &sig, &sig, "Initial", &tree, &[])
            .unwrap();
        drop(tree);
        repo
    }

    /// SCOPE_GATE refuses a second operation instead of waiting for the first.
    static TEST_GATE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    #[tokio::test]
    async fn reviewed_nested_integration_resolves_before_checkout_and_preserves_outer() {
        let _alone = TEST_GATE.lock().await;
        use MobileWorkspaceFileOperation::*;
        let dir = tempfile::tempdir().unwrap();
        let workspace = dir.path().join("workspace");
        let outer = init_repo(&workspace, "outer\n");
        let outer_head = outer.head().unwrap().target().unwrap();
        let outer_index = std::fs::read(outer.path().join("index")).unwrap();
        let nested = workspace.join("packages/inner");
        let inner = init_repo(&nested, "original\n");
        let base = inner.head().unwrap().target().unwrap();
        let branch = inner.head().unwrap().shorthand().unwrap().to_owned();
        let mut cfg = inner.config().unwrap();
        cfg.set_str("user.name", "Integration Test").unwrap();
        cfg.set_str("user.email", "integration@example.invalid")
            .unwrap();
        drop(cfg);
        fn commit_file(
            repo: &Repository,
            parent: Oid,
            path: &str,
            contents: &[u8],
            subject: &str,
        ) -> Oid {
            let parent = repo.find_commit(parent).unwrap();
            let old = parent.tree().unwrap();
            let mut builder = repo.treebuilder(Some(&old)).unwrap();
            builder
                .insert(path, repo.blob(contents).unwrap(), 0o100644)
                .unwrap();
            let tree = repo.find_tree(builder.write().unwrap()).unwrap();
            let sig = git2::Signature::now("Test", "test@example.invalid").unwrap();
            repo.commit(None, &sig, &sig, subject, &tree, &[&parent])
                .unwrap()
        }
        let ff = commit_file(&inner, base, "note.txt", b"fast forward\n", "Fast forward");
        let pick = commit_file(&inner, base, "extra.txt", b"picked\n", "Pick me");
        let conflict = commit_file(
            &inner,
            base,
            "note.txt",
            b"incoming\n",
            "Conflicting change",
        );
        let independent = commit_file(&inner, base, "other.txt", b"merge clean\n", "Other branch");
        for (name, id) in [
            ("topic/ff", ff),
            ("topic/pick", pick),
            ("topic/conflict", conflict),
            ("topic/clean", independent),
        ] {
            inner
                .branch(name, &inner.find_commit(id).unwrap(), false)
                .unwrap();
        }
        let store = RuntimeStore::open_for_test(&dir.path().join("runtime"))
            .await
            .unwrap();
        let now = chrono::Utc::now();
        store
            .upsert_project(Project {
                id: "p".into(),
                name: "Project".into(),
                repo_path: workspace.to_string_lossy().into_owned(),
                created_at: now,
                updated_at: now,
                kind: ProjectKind::GitRepository,
            })
            .await
            .unwrap();
        store
            .upsert_workspace(Workspace {
                id: "ws".into(),
                instance_id: "instance".into(),
                host_id: LOCAL_HOST_ID.into(),
                project_id: "p".into(),
                name: "Workspace".into(),
                branch: None,
                path: workspace.to_string_lossy().into_owned(),
                created_at: now,
                updated_at: now,
                kind: WorkspaceKind::Main,
                status: WorkspaceStatus::Active,
                source_branch: None,
                reuses_existing_branch: false,
                is_pinned: false,
                tag_ids: vec![],
                tag_names: vec![],
                section_id: None,
                parent_workspace_id: None,
                child_count: 0,
                archived_at: None,
            })
            .await
            .unwrap();
        async fn request(
            store: &RuntimeStore,
            branch: &str,
            head: Oid,
            action: &str,
            source: Option<&str>,
            target: Oid,
            resolutions: Value,
        ) -> Value {
            let mut anchor = json!({"workspaceId":"ws","gitRoot":"packages/inner","expectedBranch":branch,
                "expectedHeadOid":head.to_string(),"scopeToken":null,"offset":0});
            let page = history::handle(10, store, WorkspaceGitScopeHistory, &anchor)
                .await
                .unwrap();
            anchor.as_object_mut().unwrap().remove("offset");
            anchor["scopeToken"] = page["scopeToken"].clone();
            let state = integrate::handle(10, store, WorkspaceGitScopeIntegrateTargets, &anchor)
                .await
                .unwrap();
            assert_eq!(state["canReset"], true);
            anchor["integrationToken"] = state["integrationToken"].clone();
            anchor["action"] = json!(action);
            anchor["sourceBranch"] = json!(source);
            anchor["targetOid"] = json!(target.to_string());
            anchor["mainline"] = Value::Null;
            anchor["resolutions"] = resolutions;
            anchor
        }
        async fn review(store: &RuntimeStore, mut req: Value) -> (Value, Value) {
            let result = integrate::handle(10, store, WorkspaceGitScopeIntegrateReview, &req)
                .await
                .unwrap();
            assert_eq!(result["applied"], false);
            req["expectedToken"] = result["reviewToken"].clone();
            req["confirmed"] = json!(true);
            (req, result)
        }
        let req = request(
            &store,
            &branch,
            base,
            "merge",
            Some("topic/ff"),
            ff,
            json!([]),
        )
        .await;
        let (req, preview) = review(&store, req).await;
        assert_eq!(preview["plan"]["result"], "fastForward");
        assert_eq!(preview["plan"]["canApply"], true);
        assert_eq!(
            std::fs::read(nested.join("note.txt")).unwrap(),
            b"original\n"
        );
        assert!(
            integrate::handle(11, &store, WorkspaceGitScopeIntegrateApply, &req)
                .await
                .is_err()
        );
        std::fs::write(nested.join("note.txt"), "dirty\n").unwrap();
        assert!(
            integrate::handle(10, &store, WorkspaceGitScopeIntegrateApply, &req)
                .await
                .is_err()
        );
        assert_eq!(std::fs::read(nested.join("note.txt")).unwrap(), b"dirty\n");
        std::fs::write(nested.join("note.txt"), "original\n").unwrap();
        let (req, _) = review(
            &store,
            request(
                &store,
                &branch,
                base,
                "merge",
                Some("topic/ff"),
                ff,
                json!([]),
            )
            .await,
        )
        .await;
        let receipt = integrate::handle(10, &store, WorkspaceGitScopeIntegrateApply, &req)
            .await
            .unwrap();
        assert_eq!(receipt["resultHeadOid"], ff.to_string());
        assert_eq!(
            std::fs::read(nested.join("note.txt")).unwrap(),
            b"fast forward\n"
        );

        let (req, preview) = review(
            &store,
            request(
                &store,
                &branch,
                ff,
                "cherryPick",
                Some("topic/pick"),
                pick,
                json!([]),
            )
            .await,
        )
        .await;
        assert_eq!(preview["plan"]["result"], "cherryPick");
        let receipt = integrate::handle(10, &store, WorkspaceGitScopeIntegrateApply, &req)
            .await
            .unwrap();
        let picked = Oid::from_str(receipt["resultHeadOid"].as_str().unwrap()).unwrap();
        let picked_commit = inner.find_commit(picked).unwrap();
        assert_eq!(picked_commit.parent_id(0).unwrap(), ff);
        assert_eq!(
            std::fs::read(nested.join("extra.txt")).unwrap(),
            b"picked\n"
        );

        let (req, preview) = review(
            &store,
            request(&store, &branch, picked, "revert", None, picked, json!([])).await,
        )
        .await;
        assert_eq!(preview["plan"]["result"], "revert");
        let receipt = integrate::handle(10, &store, WorkspaceGitScopeIntegrateApply, &req)
            .await
            .unwrap();
        let reverted = Oid::from_str(receipt["resultHeadOid"].as_str().unwrap()).unwrap();
        assert!(!nested.join("extra.txt").exists());
        assert_eq!(
            inner.find_commit(reverted).unwrap().parent_id(0).unwrap(),
            picked
        );

        let (req, preview) = review(
            &store,
            request(
                &store,
                &branch,
                reverted,
                "merge",
                Some("topic/clean"),
                independent,
                json!([]),
            )
            .await,
        )
        .await;
        assert_eq!(preview["plan"]["result"], "mergeCommit");
        let receipt = integrate::handle(10, &store, WorkspaceGitScopeIntegrateApply, &req)
            .await
            .unwrap();
        let merged = Oid::from_str(receipt["resultHeadOid"].as_str().unwrap()).unwrap();
        let merge_commit = inner.find_commit(merged).unwrap();
        assert_eq!(merge_commit.parent_count(), 2);
        assert_eq!(merge_commit.parent_id(0).unwrap(), reverted);
        assert_eq!(merge_commit.parent_id(1).unwrap(), independent);
        assert_eq!(
            std::fs::read(nested.join("other.txt")).unwrap(),
            b"merge clean\n"
        );

        let original_index = std::fs::read(inner.path().join("index")).unwrap();
        let (req, preview) = review(
            &store,
            request(
                &store,
                &branch,
                merged,
                "merge",
                Some("topic/conflict"),
                conflict,
                json!([]),
            )
            .await,
        )
        .await;
        assert_eq!(preview["plan"]["result"], "conflict");
        assert_eq!(preview["plan"]["canApply"], false);
        assert_eq!(
            preview["plan"]["conflicts"][0],
            json!({"path":"note.txt","resolvable":true,
            "base":"original\n","ours":"fast forward\n","theirs":"incoming\n","choice":null,"manualEditable":true})
        );
        assert!(
            integrate::handle(10, &store, WorkspaceGitScopeIntegrateApply, &req)
                .await
                .is_err()
        );
        assert_eq!(inner.state(), git2::RepositoryState::Clean);
        assert_eq!(
            std::fs::read(inner.path().join("index")).unwrap(),
            original_index
        );
        assert_eq!(
            std::fs::read(nested.join("note.txt")).unwrap(),
            b"fast forward\n"
        );
        let choices = json!([{"path":"note.txt","choice":"theirs"}]);
        let (req, preview) = review(
            &store,
            request(
                &store,
                &branch,
                merged,
                "merge",
                Some("topic/conflict"),
                conflict,
                choices.clone(),
            )
            .await,
        )
        .await;
        assert_eq!(preview["plan"]["canApply"], true);
        assert_eq!(preview["plan"]["result"], "mergeCommit");
        assert_eq!(preview["plan"]["conflicts"][0]["choice"], "theirs");
        inner
            .reference("refs/heads/topic/conflict", base, true, "fixture moved")
            .unwrap();
        assert!(
            integrate::handle(10, &store, WorkspaceGitScopeIntegrateApply, &req)
                .await
                .is_err()
        );
        assert_eq!(inner.head().unwrap().target(), Some(merged));
        inner
            .reference(
                "refs/heads/topic/conflict",
                conflict,
                true,
                "fixture restore",
            )
            .unwrap();
        let (req, _) = review(
            &store,
            request(
                &store,
                &branch,
                merged,
                "merge",
                Some("topic/conflict"),
                conflict,
                json!([{"path":"note.txt","choice":"manual","content":"combined\n"}]),
            )
            .await,
        )
        .await;
        let receipt = integrate::handle(10, &store, WorkspaceGitScopeIntegrateApply, &req)
            .await
            .unwrap();
        let final_head = Oid::from_str(receipt["resultHeadOid"].as_str().unwrap()).unwrap();
        let final_commit = inner.find_commit(final_head).unwrap();
        assert_eq!(final_commit.parent_id(0).unwrap(), merged);
        assert_eq!(final_commit.parent_id(1).unwrap(), conflict);
        assert_eq!(
            std::fs::read(nested.join("note.txt")).unwrap(),
            b"combined\n"
        );
        assert_eq!(inner.state(), git2::RepositoryState::Clean);
        // Exercise real Git's persisted operation markers, not a fabricated
        // conflict index. A reviewed abort must reject changed working bytes.
        async fn recovery_state(store: &RuntimeStore, branch: &str, head: Oid) -> Value {
            let mut anchor = json!({"workspaceId":"ws","gitRoot":"packages/inner","expectedBranch":branch,
                "expectedHeadOid":head.to_string(),"scopeToken":null,"offset":0});
            let page = history::handle(10, store, WorkspaceGitScopeHistory, &anchor)
                .await
                .unwrap();
            anchor.as_object_mut().unwrap().remove("offset");
            anchor["scopeToken"] = page["scopeToken"].clone();
            integrate::recovery::handle(10, store, WorkspaceGitScopeRecoveryState, &anchor)
                .await
                .unwrap()
        }
        async fn recovery_review(
            store: &RuntimeStore,
            branch: &str,
            head: Oid,
            action: &str,
            path: Option<&str>,
            choice: Option<&str>,
            content: Option<&str>,
            message: Option<&str>,
        ) -> Value {
            let mut req = recovery_state(store, branch, head).await;
            req.as_object_mut().unwrap().remove("state");
            req["action"] = json!(action);
            req["path"] = json!(path);
            req["choice"] = json!(choice);
            req["content"] = json!(content);
            req["message"] = json!(message);
            let review =
                integrate::recovery::handle(10, store, WorkspaceGitScopeRecoveryReview, &req)
                    .await
                    .unwrap();
            assert_eq!(review["applied"], false);
            req["expectedToken"] = review["reviewToken"].clone();
            req["confirmed"] = json!(true);
            req
        }
        let later = commit_file(
            &inner,
            conflict,
            "note.txt",
            b"later incoming\n",
            "Later incoming",
        );
        assert!(
            sync::run(
                &nested,
                vec![
                    "merge".into(),
                    "--no-commit".into(),
                    "--no-edit".into(),
                    "--no-autostash".into(),
                    later.to_string()
                ],
                "Fixture merge"
            )
            .await
            .is_err()
        );
        assert_eq!(inner.state(), git2::RepositoryState::Merge);
        let state = recovery_state(&store, &branch, final_head).await;
        assert_eq!(state["state"]["operation"], "merge");
        assert_eq!(state["state"]["canContinue"], false);
        assert_eq!(state["state"]["canAbort"], true);
        assert_eq!(state["state"]["conflicts"][0]["editable"], true);
        let stale =
            recovery_review(&store, &branch, final_head, "abort", None, None, None, None).await;
        std::fs::write(nested.join("note.txt"), "edited while reviewing\n").unwrap();
        assert!(
            integrate::recovery::handle(10, &store, WorkspaceGitScopeRecoveryApply, &stale)
                .await
                .is_err()
        );
        let resolve = recovery_review(
            &store,
            &branch,
            final_head,
            "resolve",
            Some("note.txt"),
            Some("manual"),
            Some("recovered\n"),
            None,
        )
        .await;
        assert!(
            integrate::recovery::handle(11, &store, WorkspaceGitScopeRecoveryApply, &resolve)
                .await
                .is_err()
        );
        let result =
            integrate::recovery::handle(10, &store, WorkspaceGitScopeRecoveryApply, &resolve)
                .await
                .unwrap();
        assert_eq!(result["state"]["canContinue"], true);
        assert_eq!(result["state"]["conflicts"], json!([]));
        assert_eq!(inner.state(), git2::RepositoryState::Merge);
        assert_eq!(
            std::fs::read(nested.join("note.txt")).unwrap(),
            b"recovered\n"
        );
        let finish = recovery_review(
            &store,
            &branch,
            final_head,
            "continue",
            None,
            None,
            None,
            Some("Finish recovered merge"),
        )
        .await;
        let result =
            integrate::recovery::handle(10, &store, WorkspaceGitScopeRecoveryApply, &finish)
                .await
                .unwrap();
        let recovered = Oid::from_str(result["resultHeadOid"].as_str().unwrap()).unwrap();
        let c = inner.find_commit(recovered).unwrap();
        assert_eq!(c.parent_count(), 2);
        assert_eq!(c.parent_id(0).unwrap(), final_head);
        assert_eq!(c.parent_id(1).unwrap(), later);
        assert_eq!(inner.state(), git2::RepositoryState::Clean);

        let abort_target = commit_file(
            &inner,
            later,
            "note.txt",
            b"abort incoming\n",
            "Abort incoming",
        );
        assert!(
            sync::run(
                &nested,
                vec![
                    "merge".into(),
                    "--no-commit".into(),
                    "--no-edit".into(),
                    "--no-autostash".into(),
                    abort_target.to_string()
                ],
                "Fixture merge"
            )
            .await
            .is_err()
        );
        assert_eq!(inner.state(), git2::RepositoryState::Merge);
        let abort =
            recovery_review(&store, &branch, recovered, "abort", None, None, None, None).await;
        let result =
            integrate::recovery::handle(10, &store, WorkspaceGitScopeRecoveryApply, &abort)
                .await
                .unwrap();
        assert_eq!(result["state"]["operation"], "clean");
        assert_eq!(inner.head().unwrap().target(), Some(recovered));
        assert_eq!(
            std::fs::read(nested.join("note.txt")).unwrap(),
            b"recovered\n"
        );
        assert_eq!(inner.state(), git2::RepositoryState::Clean);

        // Reset modes keep their distinct HEAD/index/worktree semantics, even
        // when mixed reset selects the same HEAD to unstage an existing index.
        let recovered_tree = c.tree_id();
        let (soft, preview) = review(
            &store,
            request(
                &store,
                &branch,
                recovered,
                "resetSoft",
                None,
                final_head,
                json!([]),
            )
            .await,
        )
        .await;
        assert_eq!(preview["plan"]["rewrite"]["preservesIndex"], true);
        assert_eq!(preview["plan"]["rewrite"]["preservesWorkingFiles"], true);
        assert_eq!(
            preview["plan"]["rewrite"]["newHeadOid"],
            final_head.to_string()
        );
        std::fs::write(nested.join("note.txt"), "late edit\n").unwrap();
        assert!(
            integrate::handle(10, &store, WorkspaceGitScopeIntegrateApply, &soft)
                .await
                .is_err()
        );
        let (soft, _) = review(
            &store,
            request(
                &store,
                &branch,
                recovered,
                "resetSoft",
                None,
                final_head,
                json!([]),
            )
            .await,
        )
        .await;
        let receipt = integrate::handle(10, &store, WorkspaceGitScopeIntegrateApply, &soft)
            .await
            .unwrap();
        assert_eq!(receipt["resultHeadOid"], final_head.to_string());
        assert_eq!(
            inner.find_reference("ORIG_HEAD").unwrap().target(),
            Some(recovered)
        );
        let mut index = inner.index().unwrap();
        index.read(true).unwrap();
        assert_eq!(index.write_tree().unwrap(), recovered_tree);
        assert_eq!(
            std::fs::read(nested.join("note.txt")).unwrap(),
            b"late edit\n"
        );

        let (mixed, preview) = review(
            &store,
            request(
                &store,
                &branch,
                final_head,
                "resetMixed",
                None,
                final_head,
                json!([]),
            )
            .await,
        )
        .await;
        assert_eq!(preview["plan"]["canApply"], true);
        assert_eq!(preview["plan"]["rewrite"]["preservesWorkingFiles"], true);
        assert_eq!(
            preview["plan"]["rewrite"]["indexChanges"][0]["path"],
            "note.txt"
        );
        let receipt = integrate::handle(10, &store, WorkspaceGitScopeIntegrateApply, &mixed)
            .await
            .unwrap();
        assert_eq!(receipt["resultHeadOid"], final_head.to_string());
        index.read(true).unwrap();
        assert_eq!(index.write_tree().unwrap(), final_commit.tree_id());
        assert_eq!(
            std::fs::read(nested.join("note.txt")).unwrap(),
            b"late edit\n"
        );
        let dirty_hard = request(
            &store,
            &branch,
            final_head,
            "resetHard",
            None,
            base,
            json!([]),
        )
        .await;
        assert!(
            integrate::handle(10, &store, WorkspaceGitScopeIntegrateReview, &dirty_hard)
                .await
                .is_err()
        );
        std::fs::write(nested.join("note.txt"), "combined\n").unwrap();
        let (hard, preview) = review(
            &store,
            request(
                &store,
                &branch,
                final_head,
                "resetHard",
                None,
                base,
                json!([]),
            )
            .await,
        )
        .await;
        assert_eq!(preview["plan"]["rewrite"]["preservesWorkingFiles"], false);
        let receipt = integrate::handle(10, &store, WorkspaceGitScopeIntegrateApply, &hard)
            .await
            .unwrap();
        assert_eq!(receipt["resultHeadOid"], base.to_string());
        assert_eq!(
            std::fs::read(nested.join("note.txt")).unwrap(),
            b"original\n"
        );
        assert!(!nested.join("other.txt").exists());

        // Two actual linear commits rebased onto a divergent local branch.
        let first = commit_file(&inner, base, "linear1.txt", b"one\n", "Linear one");
        let second = commit_file(&inner, first, "linear2.txt", b"two\n", "Linear two");
        inner
            .branch("topic/linear", &inner.find_commit(second).unwrap(), false)
            .unwrap();
        // Ignored collisions must not be overwritten even on a clean status.
        let exclude = inner.path().join("info/exclude");
        std::fs::write(&exclude, "linear1.txt\n").unwrap();
        std::fs::write(nested.join("linear1.txt"), "ignored user bytes\n").unwrap();
        let req = request(
            &store,
            &branch,
            base,
            "resetHard",
            Some("topic/linear"),
            second,
            json!([]),
        )
        .await;
        assert!(
            integrate::handle(10, &store, WorkspaceGitScopeIntegrateReview, &req)
                .await
                .is_err()
        );
        assert_eq!(
            std::fs::read(nested.join("linear1.txt")).unwrap(),
            b"ignored user bytes\n"
        );
        std::fs::remove_file(nested.join("linear1.txt")).unwrap();
        std::fs::write(&exclude, "").unwrap();
        let (req, _) = review(
            &store,
            request(
                &store,
                &branch,
                base,
                "resetHard",
                Some("topic/linear"),
                second,
                json!([]),
            )
            .await,
        )
        .await;
        integrate::handle(10, &store, WorkspaceGitScopeIntegrateApply, &req)
            .await
            .unwrap();
        let (req, preview) = review(
            &store,
            request(
                &store,
                &branch,
                second,
                "rebase",
                Some("topic/clean"),
                independent,
                json!([]),
            )
            .await,
        )
        .await;
        let rows = preview["plan"]["rewrite"]["replayed"].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["oldOid"], first.to_string());
        assert_eq!(rows[1]["oldOid"], second.to_string());
        let replay_first = Oid::from_str(rows[0]["newOid"].as_str().unwrap()).unwrap();
        let replay_second = Oid::from_str(rows[1]["newOid"].as_str().unwrap()).unwrap();
        assert_eq!(inner.head().unwrap().target(), Some(second));
        assert!(!nested.join("other.txt").exists());
        let receipt = integrate::handle(10, &store, WorkspaceGitScopeIntegrateApply, &req)
            .await
            .unwrap();
        assert_eq!(receipt["resultHeadOid"], replay_second.to_string());
        assert_eq!(
            inner
                .find_commit(replay_first)
                .unwrap()
                .parent_id(0)
                .unwrap(),
            independent
        );
        assert_eq!(
            inner
                .find_commit(replay_second)
                .unwrap()
                .parent_id(0)
                .unwrap(),
            replay_first
        );
        assert_eq!(
            inner.find_reference("ORIG_HEAD").unwrap().target(),
            Some(second)
        );
        assert_eq!(
            std::fs::read(nested.join("other.txt")).unwrap(),
            b"merge clean\n"
        );
        let (req, preview) = review(
            &store,
            request(
                &store,
                &branch,
                replay_second,
                "dropCommit",
                None,
                replay_first,
                json!([]),
            )
            .await,
        )
        .await;
        assert_eq!(
            preview["plan"]["rewrite"]["droppedOid"],
            replay_first.to_string()
        );
        assert_eq!(
            preview["plan"]["rewrite"]["replayed"][0]["oldOid"],
            replay_second.to_string()
        );
        let receipt = integrate::handle(10, &store, WorkspaceGitScopeIntegrateApply, &req)
            .await
            .unwrap();
        let dropped = Oid::from_str(receipt["resultHeadOid"].as_str().unwrap()).unwrap();
        assert_eq!(
            inner.find_commit(dropped).unwrap().parent_id(0).unwrap(),
            independent
        );
        assert!(!nested.join("linear1.txt").exists());
        assert_eq!(std::fs::read(nested.join("linear2.txt")).unwrap(), b"two\n");

        // A conflicting replay remains a review-only result, with no
        // on-disk sequencer, index changes or conflict markers.
        let divergent = commit_file(&inner, base, "note.txt", b"divergent\n", "Divergent");
        inner
            .branch(
                "topic/divergent",
                &inner.find_commit(divergent).unwrap(),
                false,
            )
            .unwrap();
        let (req, _) = review(
            &store,
            request(
                &store,
                &branch,
                dropped,
                "resetHard",
                Some("topic/divergent"),
                divergent,
                json!([]),
            )
            .await,
        )
        .await;
        integrate::handle(10, &store, WorkspaceGitScopeIntegrateApply, &req)
            .await
            .unwrap();
        let index_before = std::fs::read(inner.path().join("index")).unwrap();
        let (req, preview) = review(
            &store,
            request(
                &store,
                &branch,
                divergent,
                "rebase",
                Some("topic/conflict"),
                conflict,
                json!([]),
            )
            .await,
        )
        .await;
        assert_eq!(preview["plan"]["result"], "rewriteBlocked");
        assert_eq!(
            preview["plan"]["rewrite"]["blocked"]["commitOid"],
            divergent.to_string()
        );
        assert_eq!(
            preview["plan"]["rewrite"]["blocked"]["paths"],
            json!(["note.txt"])
        );
        assert_eq!(preview["plan"]["canApply"], false);
        assert!(
            integrate::handle(10, &store, WorkspaceGitScopeIntegrateApply, &req)
                .await
                .is_err()
        );
        assert_eq!(inner.state(), git2::RepositoryState::Clean);
        assert_eq!(inner.head().unwrap().target(), Some(divergent));
        assert_eq!(
            std::fs::read(inner.path().join("index")).unwrap(),
            index_before
        );
        assert_eq!(
            std::fs::read(nested.join("note.txt")).unwrap(),
            b"divergent\n"
        );
        assert_eq!(outer.head().unwrap().target(), Some(outer_head));
        assert_eq!(
            std::fs::read(outer.path().join("index")).unwrap(),
            outer_index
        );
        assert_eq!(
            std::fs::read(workspace.join("note.txt")).unwrap(),
            b"outer\n"
        );
    }

    #[tokio::test]
    async fn reviewed_nested_stash_and_discard_preserve_index_and_outer_repo() {
        let _alone = TEST_GATE.lock().await;
        use MobileWorkspaceFileOperation::*;
        let dir = tempfile::tempdir().unwrap();
        let workspace = dir.path().join("workspace");
        let outer = init_repo(&workspace, "outer\n");
        let outer_head = outer.head().unwrap().target().unwrap();
        let outer_index = std::fs::read(outer.path().join("index")).unwrap();
        let nested = workspace.join("packages/inner");
        let inner = init_repo(&nested, "original\n");
        let head = inner.head().unwrap().target().unwrap();
        let branch = inner.head().unwrap().shorthand().unwrap().to_owned();
        let store = RuntimeStore::open_for_test(&dir.path().join("runtime"))
            .await
            .unwrap();
        let now = chrono::Utc::now();
        store
            .upsert_project(Project {
                id: "p".into(),
                name: "Project".into(),
                repo_path: workspace.to_string_lossy().into_owned(),
                created_at: now,
                updated_at: now,
                kind: ProjectKind::GitRepository,
            })
            .await
            .unwrap();
        store
            .upsert_workspace(Workspace {
                id: "ws".into(),
                instance_id: "instance".into(),
                host_id: LOCAL_HOST_ID.into(),
                project_id: "p".into(),
                name: "Workspace".into(),
                branch: None,
                path: workspace.to_string_lossy().into_owned(),
                created_at: now,
                updated_at: now,
                kind: WorkspaceKind::Main,
                status: WorkspaceStatus::Active,
                source_branch: None,
                reuses_existing_branch: false,
                is_pinned: false,
                tag_ids: vec![],
                tag_names: vec![],
                section_id: None,
                parent_workspace_id: None,
                child_count: 0,
                archived_at: None,
            })
            .await
            .unwrap();
        let anchor = json!({"workspaceId":"ws","gitRoot":"packages/inner","expectedBranch":branch,"expectedHeadOid":head.to_string()});
        async fn list(store: &RuntimeStore, anchor: &Value) -> Value {
            stash::handle(10, store, WorkspaceGitScopeStashList, anchor)
                .await
                .unwrap()
        }
        async fn request(
            store: &RuntimeStore,
            anchor: &Value,
            action: &str,
            oid: Option<&str>,
            message: Option<&str>,
            path: Option<&str>,
        ) -> Value {
            let state = list(store, anchor).await;
            let mut req = anchor.clone();
            req["stashToken"] = state["stashToken"].clone();
            req["action"] = json!(action);
            req["stashOid"] = json!(oid);
            req["message"] = json!(message);
            req["relativePath"] = json!(path);
            req
        }
        async fn review(store: &RuntimeStore, mut req: Value) -> Value {
            let preview = stash::handle(10, store, WorkspaceGitScopeStashReview, &req)
                .await
                .unwrap();
            assert_eq!(preview["applied"], false);
            req["expectedToken"] = preview["reviewToken"].clone();
            req["confirmed"] = json!(true);
            req
        }
        let file = nested.join("note.txt");
        // A staged deletion may be followed by a newly recreated untracked
        // file at the same path. Stash save must not overwrite that file.
        let mut deletion = inner.index().unwrap();
        deletion.remove_path(Path::new("note.txt")).unwrap();
        deletion.write().unwrap();
        std::fs::write(&file, "untracked recreation\n").unwrap();
        let overlap = request(&store, &anchor, "save", None, Some("overlap"), None).await;
        assert!(
            stash::handle(10, &store, WorkspaceGitScopeStashReview, &overlap)
                .await
                .is_err()
        );
        assert_eq!(std::fs::read(&file).unwrap(), b"untracked recreation\n");
        deletion
            .read_tree(&inner.find_commit(head).unwrap().tree().unwrap())
            .unwrap();
        deletion.write().unwrap();
        std::fs::write(&file, "staged\n").unwrap();
        let mut index = inner.index().unwrap();
        index.add_path(Path::new("note.txt")).unwrap();
        index.write().unwrap();
        let staged = index.get_path(Path::new("note.txt"), 0).unwrap().id;
        std::fs::write(&file, "working\n").unwrap();
        std::fs::write(nested.join("untracked.txt"), "keep\n").unwrap();
        let save_request = request(&store, &anchor, "save", None, Some("selected"), None).await;
        let stale = review(&store, save_request.clone()).await;
        assert!(
            stash::handle(11, &store, WorkspaceGitScopeStashApply, &stale)
                .await
                .is_err()
        );
        std::fs::write(&file, "newer working\n").unwrap();
        assert!(
            stash::handle(10, &store, WorkspaceGitScopeStashApply, &stale)
                .await
                .is_err()
        );
        assert_eq!(std::fs::read(&file).unwrap(), b"newer working\n");
        std::fs::write(&file, "working\n").unwrap();
        let save = review(&store, save_request).await;
        let first = stash::handle(10, &store, WorkspaceGitScopeStashApply, &save)
            .await
            .unwrap();
        let first = first["savedOid"].as_str().unwrap().to_owned();
        assert_eq!(std::fs::read(&file).unwrap(), b"original\n");
        assert_eq!(
            std::fs::read(nested.join("untracked.txt")).unwrap(),
            b"keep\n"
        );
        let state = list(&store, &anchor).await;
        assert_eq!(state["items"][0]["oid"], first);
        let mut preview = anchor.clone();
        preview["stashToken"] = state["stashToken"].clone();
        preview["stashOid"] = json!(first);
        let patch = stash::handle(10, &store, WorkspaceGitScopeStashPreview, &preview)
            .await
            .unwrap();
        assert!(patch["stagedPatch"].as_str().unwrap().contains("+staged"));
        assert!(
            patch["unstagedPatch"]
                .as_str()
                .unwrap()
                .contains("+working")
        );
        assert!(
            !patch["unstagedPatch"]
                .as_str()
                .unwrap()
                .contains("untracked.txt")
        );
        std::fs::write(&file, "second stash\n").unwrap();
        let save = review(
            &store,
            request(&store, &anchor, "save", None, Some("second"), None).await,
        )
        .await;
        let second = stash::handle(10, &store, WorkspaceGitScopeStashApply, &save)
            .await
            .unwrap();
        let second = second["savedOid"].as_str().unwrap().to_owned();
        assert!(
            stash::handle(10, &store, WorkspaceGitScopeStashPreview, &preview)
                .await
                .is_err()
        );
        let apply = review(
            &store,
            request(&store, &anchor, "apply", Some(&first), None, None).await,
        )
        .await;
        stash::handle(10, &store, WorkspaceGitScopeStashApply, &apply)
            .await
            .unwrap();
        assert_eq!(
            list(&store, &anchor).await["items"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        assert_eq!(std::fs::read(&file).unwrap(), b"working\n");
        index.read(true).unwrap();
        assert_eq!(index.get_path(Path::new("note.txt"), 0).unwrap().id, staged);
        let blocked = request(&store, &anchor, "pop", Some(&second), None, None).await;
        assert!(
            stash::handle(10, &store, WorkspaceGitScopeStashReview, &blocked)
                .await
                .is_err()
        );
        // Discard only the reviewed working copy, preserving the staged blob.
        let discard = request(&store, &anchor, "discard", None, None, Some("note.txt")).await;
        let stale = review(&store, discard.clone()).await;
        std::fs::write(&file, "changed after review\n").unwrap();
        assert!(
            stash::handle(10, &store, WorkspaceGitScopeStashApply, &stale)
                .await
                .is_err()
        );
        assert_eq!(std::fs::read(&file).unwrap(), b"changed after review\n");
        let discard = review(&store, discard).await;
        stash::handle(10, &store, WorkspaceGitScopeStashApply, &discard)
            .await
            .unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"staged\n");
        index.read(true).unwrap();
        assert_eq!(index.get_path(Path::new("note.txt"), 0).unwrap().id, staged);
        let unsafe_discard = request(
            &store,
            &anchor,
            "discard",
            None,
            None,
            Some("untracked.txt"),
        )
        .await;
        assert!(
            stash::handle(10, &store, WorkspaceGitScopeStashReview, &unsafe_discard)
                .await
                .is_err()
        );
        let save = review(
            &store,
            request(&store, &anchor, "save", None, Some("third"), None).await,
        )
        .await;
        let third = stash::handle(10, &store, WorkspaceGitScopeStashApply, &save)
            .await
            .unwrap();
        let third = third["savedOid"].as_str().unwrap().to_owned();
        let pop = review(
            &store,
            request(&store, &anchor, "pop", Some(&first), None, None).await,
        )
        .await;
        stash::handle(10, &store, WorkspaceGitScopeStashApply, &pop)
            .await
            .unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"working\n");
        let state = list(&store, &anchor).await;
        assert_eq!(state["items"].as_array().unwrap().len(), 2);
        assert_eq!(state["items"][0]["oid"], third);
        assert_eq!(state["items"][1]["oid"], second);
        let drop_request = review(
            &store,
            request(&store, &anchor, "drop", Some(&second), None, None).await,
        )
        .await;
        stash::handle(10, &store, WorkspaceGitScopeStashApply, &drop_request)
            .await
            .unwrap();
        let state = list(&store, &anchor).await;
        assert_eq!(state["items"].as_array().unwrap().len(), 1);
        assert_eq!(state["items"][0]["oid"], third);
        assert_eq!(std::fs::read(&file).unwrap(), b"working\n");
        index.read(true).unwrap();
        assert_eq!(index.get_path(Path::new("note.txt"), 0).unwrap().id, staged);
        assert_eq!(
            std::fs::read(nested.join("untracked.txt")).unwrap(),
            b"keep\n"
        );
        assert_eq!(inner.head().unwrap().target(), Some(head));
        // Batch drop pins the whole catalog. Hidden/unselected entries,
        // the current staged snapshot, and all worktree bytes survive.
        let save_extra = |message: &'static str| {
            let store = &store;
            let anchor = &anchor;
            async move {
                let req = review(
                    store,
                    request(store, anchor, "save", None, Some(message), None).await,
                )
                .await;
                stash::handle(10, store, WorkspaceGitScopeStashApply, &req)
                    .await
                    .unwrap()["savedOid"]
                    .as_str()
                    .unwrap()
                    .to_owned()
            }
        };
        let fourth = save_extra("fourth").await;
        std::fs::write(&file, "fifth stash\n").unwrap();
        let fifth = save_extra("fifth").await;
        let mut batch = request(&store, &anchor, "dropBatch", None, None, None).await;
        batch["stashOids"] = json!([fifth, fourth]);
        let stale_batch = review(&store, batch.clone()).await;
        std::fs::write(&file, "sixth stash\n").unwrap();
        let sixth = save_extra("sixth").await;
        assert!(
            stash::handle(10, &store, WorkspaceGitScopeStashApply, &stale_batch)
                .await
                .is_err()
        );
        let apply = review(
            &store,
            request(&store, &anchor, "apply", Some(&fourth), None, None).await,
        )
        .await;
        stash::handle(10, &store, WorkspaceGitScopeStashApply, &apply)
            .await
            .unwrap();
        let mut batch = request(&store, &anchor, "dropBatch", None, None, None).await;
        batch["stashOids"] = json!([sixth, fifth, fourth]);
        let mut duplicate = batch.clone();
        duplicate["stashOids"] = json!([sixth, sixth]);
        assert!(
            stash::handle(10, &store, WorkspaceGitScopeStashReview, &duplicate)
                .await
                .is_err()
        );
        let mut reordered = batch.clone();
        reordered["stashOids"] = json!([fourth, fifth, sixth]);
        assert!(
            stash::handle(10, &store, WorkspaceGitScopeStashReview, &reordered)
                .await
                .is_err()
        );
        let batch = review(&store, batch).await;
        let removed = stash::handle(10, &store, WorkspaceGitScopeStashApply, &batch)
            .await
            .unwrap();
        assert_eq!(removed["removedOids"], json!([sixth, fifth, fourth]));
        let state = list(&store, &anchor).await;
        assert_eq!(state["items"].as_array().unwrap().len(), 1);
        assert_eq!(state["items"][0]["oid"], third);
        assert_eq!(std::fs::read(&file).unwrap(), b"working\n");
        index.read(true).unwrap();
        assert_eq!(index.get_path(Path::new("note.txt"), 0).unwrap().id, staged);

        // Literal ignore must be scoped to the nested .gitignore, preserve
        // BOM/CRLF and never overwrite a concurrently edited rule file.
        std::fs::create_dir(nested.join("logs")).unwrap();
        let target = "logs/[temp] #!.txt";
        std::fs::write(nested.join(target), "keep ignored bytes\n").unwrap();
        std::fs::write(nested.join("logs/temp.txt"), "keep visible\n").unwrap();
        let ignore_file = nested.join(".gitignore");
        std::fs::write(&ignore_file, b"\xef\xbb\xbf# existing\r\n").unwrap();
        let ignore = request(&store, &anchor, "ignore", None, None, Some(target)).await;
        let stale_ignore = review(&store, ignore.clone()).await;
        std::fs::write(&ignore_file, b"\xef\xbb\xbf# newer\r\n").unwrap();
        assert!(
            stash::handle(10, &store, WorkspaceGitScopeStashApply, &stale_ignore)
                .await
                .is_err()
        );
        assert_eq!(
            std::fs::read(&ignore_file).unwrap(),
            b"\xef\xbb\xbf# newer\r\n"
        );
        let ignore = review(&store, ignore).await;
        let result = stash::handle(10, &store, WorkspaceGitScopeStashApply, &ignore)
            .await
            .unwrap();
        assert_eq!(result["ignorePattern"], r"/logs/\[temp\]\ \#\!.txt");
        assert_eq!(result["added"], true);
        assert_eq!(result["ignored"], true);
        assert_eq!(
            std::fs::read(&ignore_file).unwrap(),
            b"\xef\xbb\xbf# newer\r\n/logs/\\[temp\\]\\ \\#\\!.txt\r\n"
        );
        assert_eq!(
            std::fs::read(nested.join(target)).unwrap(),
            b"keep ignored bytes\n"
        );
        assert!(
            !inner
                .status_should_ignore(Path::new("logs/temp.txt"))
                .unwrap()
        );
        assert!(!workspace.join(".gitignore").exists());
        let tracked = request(&store, &anchor, "ignore", None, None, Some("note.txt")).await;
        assert!(
            stash::handle(10, &store, WorkspaceGitScopeStashReview, &tracked)
                .await
                .is_err()
        );
        index.read(true).unwrap();
        assert_eq!(index.get_path(Path::new("note.txt"), 0).unwrap().id, staged);
        // A conflicting pop on a different commit never removes its stash.
        std::fs::write(&file, "competing committed change\n").unwrap();
        index.add_path(Path::new("note.txt")).unwrap();
        index.write().unwrap();
        let tree = inner.find_tree(index.write_tree().unwrap()).unwrap();
        let sig = git2::Signature::now("Test", "test@example.invalid").unwrap();
        let changed = inner
            .commit(
                Some("HEAD"),
                &sig,
                &sig,
                "Competing commit",
                &tree,
                &[&inner.find_commit(head).unwrap()],
            )
            .unwrap();
        let mut conflict_anchor = anchor.clone();
        conflict_anchor["expectedHeadOid"] = json!(changed.to_string());
        let conflict = review(
            &store,
            request(&store, &conflict_anchor, "pop", Some(&third), None, None).await,
        )
        .await;
        assert!(
            stash::handle(10, &store, WorkspaceGitScopeStashApply, &conflict)
                .await
                .is_err()
        );
        assert_eq!(
            list(&store, &conflict_anchor).await["items"][0]["oid"],
            third
        );
        assert_eq!(inner.head().unwrap().target(), Some(changed));
        assert_eq!(outer.head().unwrap().target(), Some(outer_head));
        assert_eq!(
            std::fs::read(outer.path().join("index")).unwrap(),
            outer_index
        );
        assert_eq!(
            std::fs::read(workspace.join("note.txt")).unwrap(),
            b"outer\n"
        );
    }

    #[tokio::test]
    async fn reviewed_nested_sync_round_trip_preserves_outer_and_rejects_stale_pull() {
        let _alone = TEST_GATE.lock().await;
        use MobileWorkspaceFileOperation::*;
        let dir = tempfile::tempdir().unwrap();
        let workspace = dir.path().join("workspace");
        let outer = init_repo(&workspace, "outer\n");
        let outer_head = outer.head().unwrap().target().unwrap();
        let outer_index = std::fs::read(outer.path().join("index")).unwrap();
        let nested = workspace.join("packages/inner");
        let inner = init_repo(&nested, "initial\n");
        let local_head = inner.head().unwrap().target().unwrap();
        let local_branch = inner.head().unwrap().shorthand().unwrap().to_owned();
        let bare_path = dir.path().join("remote.git");
        let bare = Repository::init_bare(&bare_path).unwrap();
        inner.remote("origin", bare_path.to_str().unwrap()).unwrap();
        let mut config = inner.config().unwrap();
        config.set_bool("push.gpgsign", false).unwrap();
        config.set_str("user.name", "Sync Test").unwrap();
        config.set_str("user.email", "sync@example.invalid").unwrap();
        drop(config);
        let seeded = std::process::Command::new("git")
            .current_dir(&nested)
            .args([
                "push",
                "--no-force",
                "--no-follow-tags",
                "--",
                "origin",
                "HEAD:refs/heads/main",
            ])
            .output()
            .unwrap();
        assert!(
            seeded.status.success(),
            "could not seed local fixture remote"
        );
        if let Ok(mut reference) = inner.find_reference("refs/remotes/origin/main") {
            reference.delete().unwrap();
        }
        inner
            .reference("refs/remotes/origin/obsolete", local_head, true, "fixture")
            .unwrap();
        let advance = |parent: Oid, body: &str| -> Oid {
            let parent = bare.find_commit(parent).unwrap();
            let mut tree = bare.treebuilder(Some(&parent.tree().unwrap())).unwrap();
            tree.insert("note.txt", bare.blob(body.as_bytes()).unwrap(), 0o100644)
                .unwrap();
            let tree = bare.find_tree(tree.write().unwrap()).unwrap();
            let sig = git2::Signature::now("Remote Test", "remote@example.invalid").unwrap();
            bare.commit(
                Some("refs/heads/main"),
                &sig,
                &sig,
                "Remote update",
                &tree,
                &[&parent],
            )
            .unwrap()
        };
        let remote_head = advance(local_head, "remote update\n");
        bare.reference("refs/tags/no-fetch", remote_head, true, "fixture")
            .unwrap();
        let store = RuntimeStore::open_for_test(&dir.path().join("runtime"))
            .await
            .unwrap();
        let now = chrono::Utc::now();
        store
            .upsert_project(Project {
                id: "p".into(),
                name: "Project".into(),
                repo_path: workspace.to_string_lossy().into_owned(),
                created_at: now,
                updated_at: now,
                kind: ProjectKind::GitRepository,
            })
            .await
            .unwrap();
        store
            .upsert_workspace(Workspace {
                id: "ws".into(),
                instance_id: "instance".into(),
                host_id: LOCAL_HOST_ID.into(),
                project_id: "p".into(),
                name: "Workspace".into(),
                branch: None,
                path: workspace.to_string_lossy().into_owned(),
                created_at: now,
                updated_at: now,
                kind: WorkspaceKind::Main,
                status: WorkspaceStatus::Active,
                source_branch: None,
                reuses_existing_branch: false,
                is_pinned: false,
                tag_ids: vec![],
                tag_names: vec![],
                section_id: None,
                parent_workspace_id: None,
                child_count: 0,
                archived_at: None,
            })
            .await
            .unwrap();
        async fn request(
            store: &RuntimeStore,
            branch: &str,
            head: Oid,
            action: &str,
            target: Option<Oid>,
        ) -> Value {
            let page = history::handle(
                10,
                store,
                WorkspaceGitScopeHistory,
                &json!({
                    "workspaceId":"ws","gitRoot":"packages/inner","expectedBranch":branch,
                    "expectedHeadOid":head.to_string(),"scopeToken":null,"offset":0,
                }),
            )
            .await
            .unwrap();
            let anchor = json!({"workspaceId":"ws","gitRoot":"packages/inner","expectedBranch":branch,
                "expectedHeadOid":head.to_string(),"scopeToken":page["scopeToken"]});
            let status = history::handle(10, store, WorkspaceGitScopeRemoteStatus, &anchor)
                .await
                .unwrap();
            let mut result = anchor;
            result["action"] = json!(action);
            result["remote"] = json!("origin");
            result["remoteBranch"] = json!(target.map(|_| "main"));
            result["expectedTargetOid"] = json!(target.map(|oid| oid.to_string()));
            result["expectedUpstreamState"] = status["upstreamState"].clone();
            result["expectedUpstreamName"] = status["upstreamName"].clone();
            result["expectedUpstreamOid"] = status["upstreamOid"].clone();
            result
        }
        async fn review(store: &RuntimeStore, mut req: Value) -> Value {
            let preview = sync::handle(10, store, WorkspaceGitScopeSyncReview, &req)
                .await
                .unwrap();
            assert_eq!(preview["applied"], false);
            assert_eq!(preview["resultHeadOid"], req["expectedHeadOid"]);
            req["expectedToken"] = preview["reviewToken"].clone();
            req["confirmed"] = json!(true);
            req
        }
        let original_index = std::fs::read(inner.path().join("index")).unwrap();
        let mut fetch = review(
            &store,
            request(&store, &local_branch, local_head, "fetch", None).await,
        )
        .await;
        assert!(
            sync::handle(11, &store, WorkspaceGitScopeSyncApply, &fetch)
                .await
                .is_err()
        );
        fetch["confirmed"] = json!(false);
        assert!(
            sync::handle(10, &store, WorkspaceGitScopeSyncApply, &fetch)
                .await
                .is_err()
        );
        fetch["confirmed"] = json!(true);
        let mut config = inner.config().unwrap();
        config
            .set_str(
                "remote.origin.url",
                dir.path().join("missing.git").to_str().unwrap(),
            )
            .unwrap();
        assert!(
            sync::handle(10, &store, WorkspaceGitScopeSyncApply, &fetch)
                .await
                .is_err()
        );
        config
            .set_str("remote.origin.url", bare_path.to_str().unwrap())
            .unwrap();
        let fetch = review(
            &store,
            request(&store, &local_branch, local_head, "fetch", None).await,
        )
        .await;
        let result = sync::handle(10, &store, WorkspaceGitScopeSyncApply, &fetch)
            .await
            .unwrap();
        assert_eq!(result["applied"], true);
        assert_eq!(
            inner
                .find_reference("refs/remotes/origin/main")
                .unwrap()
                .target(),
            Some(remote_head)
        );
        assert_eq!(
            inner
                .find_reference("refs/remotes/origin/obsolete")
                .unwrap()
                .target(),
            Some(local_head)
        );
        assert!(inner.find_reference("refs/tags/no-fetch").is_err());
        assert_eq!(inner.head().unwrap().target(), Some(local_head));
        assert_eq!(
            std::fs::read(inner.path().join("index")).unwrap(),
            original_index
        );
        assert_eq!(
            std::fs::read(nested.join("note.txt")).unwrap(),
            b"initial\n"
        );
        let upstream = review(
            &store,
            request(
                &store,
                &local_branch,
                local_head,
                "setUpstream",
                Some(remote_head),
            )
            .await,
        )
        .await;
        sync::handle(10, &store, WorkspaceGitScopeSyncApply, &upstream)
            .await
            .unwrap();
        assert_eq!(
            inner
                .find_branch(&local_branch, git2::BranchType::Local)
                .unwrap()
                .upstream()
                .unwrap()
                .name()
                .unwrap(),
            Some("origin/main")
        );
        let pull_request =
            request(&store, &local_branch, local_head, "pull", Some(remote_head)).await;
        std::fs::write(nested.join("dirty.txt"), "dirty").unwrap();
        assert!(
            sync::handle(10, &store, WorkspaceGitScopeSyncReview, &pull_request)
                .await
                .is_err()
        );
        std::fs::remove_file(nested.join("dirty.txt")).unwrap();
        let stale_pull = review(&store, pull_request).await;
        let latest = advance(remote_head, "latest remote\n");
        assert!(
            sync::handle(10, &store, WorkspaceGitScopeSyncApply, &stale_pull)
                .await
                .is_err()
        );
        assert_eq!(inner.head().unwrap().target(), Some(local_head));
        assert_eq!(
            inner
                .find_reference("refs/remotes/origin/main")
                .unwrap()
                .target(),
            Some(latest)
        );
        assert_eq!(
            std::fs::read(nested.join("note.txt")).unwrap(),
            b"initial\n"
        );
        let pull = review(
            &store,
            request(&store, &local_branch, local_head, "pull", Some(latest)).await,
        )
        .await;
        let pulled = sync::handle(10, &store, WorkspaceGitScopeSyncApply, &pull)
            .await
            .unwrap();
        assert_eq!(pulled["resultHeadOid"], latest.to_string());
        assert_eq!(inner.head().unwrap().target(), Some(latest));
        assert_eq!(
            std::fs::read(nested.join("note.txt")).unwrap(),
            b"latest remote\n"
        );
        std::fs::write(nested.join("note.txt"), "local update\n").unwrap();
        let mut index = inner.index().unwrap();
        index.read(true).unwrap();
        index.add_path(Path::new("note.txt")).unwrap();
        index.write().unwrap();
        let tree = inner.find_tree(index.write_tree().unwrap()).unwrap();
        let sig = git2::Signature::now("Local Test", "local@example.invalid").unwrap();
        let local_tip = inner
            .commit(
                Some("HEAD"),
                &sig,
                &sig,
                "Local update",
                &tree,
                &[&inner.find_commit(latest).unwrap()],
            )
            .unwrap();
        std::fs::write(nested.join("dirty.txt"), "preserve me").unwrap();
        let push = review(
            &store,
            request(&store, &local_branch, local_tip, "push", Some(latest)).await,
        )
        .await;
        sync::handle(10, &store, WorkspaceGitScopeSyncApply, &push)
            .await
            .unwrap();
        assert_eq!(
            bare.find_reference("refs/heads/main").unwrap().target(),
            Some(local_tip)
        );
        // A remote can advance after review. The non-force, immutable SHA
        // push must not overwrite that new remote commit.
        let local_next = inner
            .commit(
                Some("HEAD"),
                &sig,
                &sig,
                "Another local commit",
                &tree,
                &[&inner.find_commit(local_tip).unwrap()],
            )
            .unwrap();
        let stale_push = review(
            &store,
            request(&store, &local_branch, local_next, "push", Some(local_tip)).await,
        )
        .await;
        let remote_next = advance(local_tip, "independent remote update\n");
        assert!(
            sync::handle(10, &store, WorkspaceGitScopeSyncApply, &stale_push)
                .await
                .is_err()
        );
        assert_eq!(
            bare.find_reference("refs/heads/main").unwrap().target(),
            Some(remote_next)
        );
        assert_eq!(inner.head().unwrap().target(), Some(local_next));
        assert_eq!(
            std::fs::read(nested.join("dirty.txt")).unwrap(),
            b"preserve me"
        );
        // Continue with actual remote branch mutations in the isolated remote.
        std::fs::remove_file(nested.join("dirty.txt")).unwrap();
        bare.set_head("refs/heads/main").unwrap();
        bare.reference("refs/heads/topic/remote", remote_next, true, "fixture")
            .unwrap();
        bare.reference("refs/heads/topic/merged", latest, true, "fixture")
            .unwrap();
        bare.reference("refs/heads/topic/lease", latest, true, "fixture")
            .unwrap();
        let parent = bare.find_commit(latest).unwrap();
        let signature = git2::Signature::now("Remote Test", "remote@example.invalid").unwrap();
        let unmerged = bare
            .commit(
                Some("refs/heads/topic/unmerged"),
                &signature,
                &signature,
                "Unmerged",
                &parent.tree().unwrap(),
                &[&parent],
            )
            .unwrap();
        let fetch = review(
            &store,
            request(&store, &local_branch, local_next, "fetch", None).await,
        )
        .await;
        sync::handle(10, &store, WorkspaceGitScopeSyncApply, &fetch)
            .await
            .unwrap();
        assert_eq!(
            inner
                .find_reference("refs/remotes/origin/topic/unmerged")
                .unwrap()
                .target(),
            Some(unmerged)
        );
        let mut checkout = request(
            &store,
            &local_branch,
            local_next,
            "checkoutRemote",
            Some(remote_next),
        )
        .await;
        checkout["remoteBranch"] = json!("topic/remote");
        std::fs::write(nested.join("dirty.txt"), "keep").unwrap();
        assert!(
            sync::handle(10, &store, WorkspaceGitScopeSyncReview, &checkout)
                .await
                .is_err()
        );
        std::fs::remove_file(nested.join("dirty.txt")).unwrap();
        let mut conflict = inner
            .branch(
                "topic/remote",
                &inner.find_commit(local_next).unwrap(),
                false,
            )
            .unwrap();
        assert!(
            sync::handle(10, &store, WorkspaceGitScopeSyncReview, &checkout)
                .await
                .is_err()
        );
        conflict.delete().unwrap();
        let stale = review(&store, checkout.clone()).await;
        inner
            .reference(
                "refs/remotes/origin/topic/remote",
                latest,
                true,
                "fixture move",
            )
            .unwrap();
        assert!(
            sync::handle(10, &store, WorkspaceGitScopeSyncApply, &stale)
                .await
                .is_err()
        );
        assert_eq!(inner.head().unwrap().target(), Some(local_next));
        inner
            .reference(
                "refs/remotes/origin/topic/remote",
                remote_next,
                true,
                "fixture restore",
            )
            .unwrap();
        let checkout = review(&store, checkout).await;
        let checked = sync::handle(10, &store, WorkspaceGitScopeSyncApply, &checkout)
            .await
            .unwrap();
        assert_eq!(checked["resultBranch"], "topic/remote");
        assert_eq!(checked["resultHeadOid"], remote_next.to_string());
        assert_eq!(inner.head().unwrap().shorthand().unwrap(), "topic/remote");
        assert_eq!(inner.head().unwrap().target(), Some(remote_next));
        assert_eq!(
            inner
                .find_branch("topic/remote", git2::BranchType::Local)
                .unwrap()
                .upstream()
                .unwrap()
                .name()
                .unwrap(),
            Some("origin/topic/remote")
        );
        assert_eq!(
            inner
                .find_branch(&local_branch, git2::BranchType::Local)
                .unwrap()
                .get()
                .target(),
            Some(local_next)
        );
        assert_eq!(
            std::fs::read(nested.join("note.txt")).unwrap(),
            b"independent remote update\n"
        );

        // Publication must not update an unseen existing remote branch.
        inner
            .branch(
                "topic/publish",
                &inner.find_commit(remote_next).unwrap(),
                false,
            )
            .unwrap();
        inner.set_head("refs/heads/topic/publish").unwrap();
        let mut publish = request(&store, "topic/publish", remote_next, "publish", None).await;
        publish["remoteBranch"] = json!("topic/publish");
        let stale_publish = review(&store, publish.clone()).await;
        bare.reference(
            "refs/heads/topic/publish",
            latest,
            true,
            "fixture collision",
        )
        .unwrap();
        assert!(
            sync::handle(10, &store, WorkspaceGitScopeSyncApply, &stale_publish)
                .await
                .is_err()
        );
        assert_eq!(
            bare.find_reference("refs/heads/topic/publish")
                .unwrap()
                .target(),
            Some(latest)
        );
        bare.find_reference("refs/heads/topic/publish")
            .unwrap()
            .delete()
            .unwrap();
        let publish = review(&store, publish).await;
        let published = sync::handle(10, &store, WorkspaceGitScopeSyncApply, &publish)
            .await
            .unwrap();
        assert_eq!(published["resultBranch"], "topic/publish");
        assert_eq!(published["resultHeadOid"], remote_next.to_string());
        assert_eq!(
            bare.find_reference("refs/heads/topic/publish")
                .unwrap()
                .target(),
            Some(remote_next)
        );
        assert_eq!(
            inner
                .find_branch("topic/publish", git2::BranchType::Local)
                .unwrap()
                .upstream()
                .unwrap()
                .name()
                .unwrap(),
            Some("origin/topic/publish")
        );

        let mut delete = request(
            &store,
            "topic/publish",
            remote_next,
            "deleteRemote",
            Some(latest),
        )
        .await;
        delete["remoteBranch"] = json!("topic/merged");
        let mut protected = delete.clone();
        protected["remoteBranch"] = json!("main");
        protected["expectedTargetOid"] = json!(remote_next.to_string());
        assert!(
            sync::handle(10, &store, WorkspaceGitScopeSyncReview, &protected)
                .await
                .is_err()
        );
        let mut tracked = protected.clone();
        tracked["remoteBranch"] = json!("topic/remote");
        assert!(
            sync::handle(10, &store, WorkspaceGitScopeSyncReview, &tracked)
                .await
                .is_err()
        );
        let mut unmerged_request = delete.clone();
        unmerged_request["remoteBranch"] = json!("topic/unmerged");
        unmerged_request["expectedTargetOid"] = json!(unmerged.to_string());
        let unmerged_review = review(&store, unmerged_request).await;
        assert!(
            sync::handle(10, &store, WorkspaceGitScopeSyncApply, &unmerged_review)
                .await
                .is_err()
        );
        assert_eq!(
            bare.find_reference("refs/heads/topic/unmerged")
                .unwrap()
                .target(),
            Some(unmerged)
        );
        let default_review = review(&store, delete.clone()).await;
        bare.set_head("refs/heads/topic/merged").unwrap();
        assert!(
            sync::handle(10, &store, WorkspaceGitScopeSyncApply, &default_review)
                .await
                .is_err()
        );
        bare.set_head("refs/heads/main").unwrap();
        let mut lease = delete.clone();
        lease["remoteBranch"] = json!("topic/lease");
        let lease = review(&store, lease).await;
        bare.reference(
            "refs/heads/topic/lease",
            remote_next,
            true,
            "fixture advance",
        )
        .unwrap();
        assert!(
            sync::handle(10, &store, WorkspaceGitScopeSyncApply, &lease)
                .await
                .is_err()
        );
        assert_eq!(
            bare.find_reference("refs/heads/topic/lease")
                .unwrap()
                .target(),
            Some(remote_next)
        );
        let delete = review(&store, delete).await;
        let removed = sync::handle(10, &store, WorkspaceGitScopeSyncApply, &delete)
            .await
            .unwrap();
        assert_eq!(removed["resultBranch"], "topic/publish");
        assert_eq!(removed["resultHeadOid"], remote_next.to_string());
        assert!(bare.find_reference("refs/heads/topic/merged").is_err());
        assert!(
            inner
                .find_reference("refs/remotes/origin/topic/merged")
                .is_err()
        );
        assert_eq!(inner.head().unwrap().target(), Some(remote_next));
        // Live tag operations must never modify a branch, index or working
        // files. Annotated tags retain their object OID, not their peeled tip.
        async fn tag_list(store: &RuntimeStore, branch: &str, head: Oid) -> Value {
            let page = history::handle(
                10,
                store,
                WorkspaceGitScopeHistory,
                &json!({
                    "workspaceId":"ws","gitRoot":"packages/inner","expectedBranch":branch,
                    "expectedHeadOid":head.to_string(),"scopeToken":null,"offset":0,
                }),
            )
            .await
            .unwrap();
            tags::remote_tags::handle(10,store,WorkspaceGitScopeRemoteTagList,&json!({
                "workspaceId":"ws","gitRoot":"packages/inner","expectedBranch":branch,
                "expectedHeadOid":head.to_string(),"scopeToken":page["scopeToken"],"remote":"origin",
            })).await.unwrap()
        }
        async fn tag_request(
            store: &RuntimeStore,
            branch: &str,
            head: Oid,
            action: &str,
            name: Option<&str>,
        ) -> Value {
            let state = tag_list(store, branch, head).await;
            let find = |rows: &Value| {
                rows.as_array()
                    .unwrap()
                    .iter()
                    .find(|row| row["name"].as_str() == name)
                    .map(|row| row["oid"].clone())
                    .unwrap_or(Value::Null)
            };
            json!({"workspaceId":"ws","gitRoot":"packages/inner","expectedBranch":branch,
                "expectedHeadOid":head.to_string(),"scopeToken":state["scopeToken"],"remote":"origin",
                "remoteTagToken":state["remoteTagToken"],"action":action,"name":name,
                "localOid":find(&state["local"]["items"]),"remoteOid":find(&state["remoteItems"])})
        }
        async fn tag_review(store: &RuntimeStore, mut req: Value) -> (Value, Value) {
            let preview =
                tags::remote_tags::handle(10, store, WorkspaceGitScopeRemoteTagReview, &req)
                    .await
                    .unwrap();
            assert_eq!(preview["applied"], false);
            req["expectedToken"] = preview["reviewToken"].clone();
            req["confirmed"] = json!(true);
            (req, preview)
        }
        let tag_index = std::fs::read(inner.path().join("index")).unwrap();
        let tag_working = std::fs::read(nested.join("note.txt")).unwrap();
        let sig = git2::Signature::now("Tag Test", "tag@example.invalid").unwrap();
        let local_tag = inner
            .tag(
                "release/local",
                inner.find_commit(remote_next).unwrap().as_object(),
                &sig,
                "Local release",
                false,
            )
            .unwrap();
        let remote_tag = bare
            .tag(
                "release/remote",
                bare.find_commit(remote_next).unwrap().as_object(),
                &sig,
                "Remote release",
                false,
            )
            .unwrap();
        inner
            .reference("refs/tags/collision", local_head, false, "fixture")
            .unwrap();
        bare.reference("refs/tags/collision", remote_next, false, "fixture")
            .unwrap();
        bare.reference("refs/heads/tag-only", remote_next, false, "fixture")
            .unwrap();
        let state = tag_list(&store, "topic/publish", remote_next).await;
        assert!(
            state["remoteItems"]
                .as_array()
                .unwrap()
                .iter()
                .any(|row| row["name"] == "release/remote" && row["oid"] == remote_tag.to_string())
        );
        assert!(!state.to_string().contains(bare_path.to_str().unwrap()));
        let mismatch = tag_request(
            &store,
            "topic/publish",
            remote_next,
            "fetchTag",
            Some("collision"),
        )
        .await;
        assert!(
            tags::remote_tags::handle(10, &store, WorkspaceGitScopeRemoteTagReview, &mismatch)
                .await
                .is_err()
        );
        let (stale, _) = tag_review(
            &store,
            tag_request(&store, "topic/publish", remote_next, "fetchTags", None).await,
        )
        .await;
        bare.reference("refs/tags/no-fetch", latest, true, "fixture advance")
            .unwrap();
        assert!(
            tags::remote_tags::handle(10, &store, WorkspaceGitScopeRemoteTagApply, &stale)
                .await
                .is_err()
        );
        assert!(inner.find_reference("refs/tags/no-fetch").is_err());
        let (fetch, preview) = tag_review(
            &store,
            tag_request(&store, "topic/publish", remote_next, "fetchTags", None).await,
        )
        .await;
        assert_eq!(preview["plan"]["changes"].as_array().unwrap().len(), 2);
        assert!(
            tags::remote_tags::handle(11, &store, WorkspaceGitScopeRemoteTagApply, &fetch)
                .await
                .is_err()
        );
        let fetched =
            tags::remote_tags::handle(10, &store, WorkspaceGitScopeRemoteTagApply, &fetch)
                .await
                .unwrap();
        assert_eq!(fetched["applied"], true);
        assert_eq!(
            inner.find_reference("refs/tags/no-fetch").unwrap().target(),
            Some(latest)
        );
        assert_eq!(
            inner
                .find_reference("refs/tags/release/remote")
                .unwrap()
                .target(),
            Some(remote_tag)
        );
        assert_eq!(
            inner
                .find_reference("refs/tags/collision")
                .unwrap()
                .target(),
            Some(local_head)
        );
        assert!(
            inner
                .find_reference("refs/remotes/origin/tag-only")
                .is_err()
        );
        let blob = bare.blob(b"not a commit").unwrap();
        bare.reference("refs/tags/noncommit", blob, false, "fixture")
            .unwrap();
        let (bad, _) = tag_review(
            &store,
            tag_request(
                &store,
                "topic/publish",
                remote_next,
                "fetchTag",
                Some("noncommit"),
            )
            .await,
        )
        .await;
        assert!(
            tags::remote_tags::handle(10, &store, WorkspaceGitScopeRemoteTagApply, &bad)
                .await
                .is_err()
        );
        assert!(inner.find_reference("refs/tags/noncommit").is_err());
        bare.find_reference("refs/tags/noncommit")
            .unwrap()
            .delete()
            .unwrap();
        let (stale, _) = tag_review(
            &store,
            tag_request(
                &store,
                "topic/publish",
                remote_next,
                "pushTag",
                Some("release/local"),
            )
            .await,
        )
        .await;
        bare.reference(
            "refs/tags/release/local",
            latest,
            false,
            "fixture collision",
        )
        .unwrap();
        assert!(
            tags::remote_tags::handle(10, &store, WorkspaceGitScopeRemoteTagApply, &stale)
                .await
                .is_err()
        );
        assert_eq!(
            bare.find_reference("refs/tags/release/local")
                .unwrap()
                .target(),
            Some(latest)
        );
        bare.find_reference("refs/tags/release/local")
            .unwrap()
            .delete()
            .unwrap();
        let (push, _) = tag_review(
            &store,
            tag_request(
                &store,
                "topic/publish",
                remote_next,
                "pushTag",
                Some("release/local"),
            )
            .await,
        )
        .await;
        tags::remote_tags::handle(10, &store, WorkspaceGitScopeRemoteTagApply, &push)
            .await
            .unwrap();
        assert_eq!(
            bare.find_reference("refs/tags/release/local")
                .unwrap()
                .target(),
            Some(local_tag)
        );
        let (stale, _) = tag_review(
            &store,
            tag_request(
                &store,
                "topic/publish",
                remote_next,
                "deleteRemoteTag",
                Some("release/local"),
            )
            .await,
        )
        .await;
        bare.reference("refs/tags/release/local", latest, true, "fixture advance")
            .unwrap();
        assert!(
            tags::remote_tags::handle(10, &store, WorkspaceGitScopeRemoteTagApply, &stale)
                .await
                .is_err()
        );
        bare.reference(
            "refs/tags/release/local",
            local_tag,
            true,
            "fixture restore",
        )
        .unwrap();
        let (delete, _) = tag_review(
            &store,
            tag_request(
                &store,
                "topic/publish",
                remote_next,
                "deleteRemoteTag",
                Some("release/local"),
            )
            .await,
        )
        .await;
        tags::remote_tags::handle(10, &store, WorkspaceGitScopeRemoteTagApply, &delete)
            .await
            .unwrap();
        assert!(bare.find_reference("refs/tags/release/local").is_err());
        assert_eq!(
            inner
                .find_reference("refs/tags/release/local")
                .unwrap()
                .target(),
            Some(local_tag)
        );
        assert_eq!(
            bare.find_reference("refs/tags/release/remote")
                .unwrap()
                .target(),
            Some(remote_tag)
        );
        assert_eq!(inner.head().unwrap().target(), Some(remote_next));
        assert_eq!(
            std::fs::read(inner.path().join("index")).unwrap(),
            tag_index
        );
        assert_eq!(std::fs::read(nested.join("note.txt")).unwrap(), tag_working);

        // Explicit remote-tracking Merge/Rebase never fetches or changes an
        // upstream. The reviewed tracking ref, not a local branch of the same
        // name, identifies the source.
        fn add_file_commit(
            repo: &Repository,
            parent: Oid,
            reference: Option<&str>,
            path: &str,
            bytes: &[u8],
        ) -> Oid {
            let parent = repo.find_commit(parent).unwrap();
            let mut tree = repo.treebuilder(Some(&parent.tree().unwrap())).unwrap();
            tree.insert(path, repo.blob(bytes).unwrap(), 0o100644)
                .unwrap();
            let tree = repo.find_tree(tree.write().unwrap()).unwrap();
            let sig = git2::Signature::now("Integration Test", "merge@example.invalid").unwrap();
            repo.commit(
                reference,
                &sig,
                &sig,
                "Integration fixture",
                &tree,
                &[&parent],
            )
            .unwrap()
        }
        async fn remote_integrate_request(
            store: &RuntimeStore,
            branch: &str,
            head: Oid,
            action: &str,
            name: &str,
            target: Oid,
        ) -> Value {
            let page = history::handle(
                10,
                store,
                WorkspaceGitScopeHistory,
                &json!({
                    "workspaceId":"ws","gitRoot":"packages/inner","expectedBranch":branch,
                    "expectedHeadOid":head.to_string(),"scopeToken":null,"offset":0,
                }),
            )
            .await
            .unwrap();
            let anchor = json!({"workspaceId":"ws","gitRoot":"packages/inner","expectedBranch":branch,
                "expectedHeadOid":head.to_string(),"scopeToken":page["scopeToken"]});
            let catalog = integrate::handle(10, store, WorkspaceGitScopeIntegrateTargets, &anchor)
                .await
                .unwrap();
            assert_eq!(catalog["remoteComplete"], true);
            assert!(
                catalog["remoteItems"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|row| row["name"] == name && row["oid"] == target.to_string())
            );
            let mut req = anchor;
            req["integrationToken"] = catalog["integrationToken"].clone();
            req["action"] = json!(action);
            req["sourceBranch"] = json!(name);
            req["sourceRemote"] = json!(true);
            req["targetOid"] = json!(target.to_string());
            req["mainline"] = Value::Null;
            req["resolutions"] = json!([]);
            req
        }
        async fn integrate_review(store: &RuntimeStore, mut req: Value) -> (Value, Value) {
            let preview = integrate::handle(10, store, WorkspaceGitScopeIntegrateReview, &req)
                .await
                .unwrap();
            req["expectedToken"] = preview["reviewToken"].clone();
            req["confirmed"] = json!(true);
            (req, preview)
        }
        let tip = add_file_commit(
            &bare,
            remote_next,
            Some("refs/heads/topic/integrate"),
            "integrated.txt",
            b"remote merge\n",
        );
        let fetch = review(
            &store,
            request(&store, "topic/publish", remote_next, "fetch", None).await,
        )
        .await;
        sync::handle(10, &store, WorkspaceGitScopeSyncApply, &fetch)
            .await
            .unwrap();
        let (stale, preview) = integrate_review(
            &store,
            remote_integrate_request(
                &store,
                "topic/publish",
                remote_next,
                "merge",
                "origin/topic/integrate",
                tip,
            )
            .await,
        )
        .await;
        assert_eq!(preview["plan"]["result"], "fastForward");
        inner
            .reference(
                "refs/remotes/origin/topic/integrate",
                remote_next,
                true,
                "fixture changed tracking",
            )
            .unwrap();
        assert!(
            integrate::handle(10, &store, WorkspaceGitScopeIntegrateApply, &stale)
                .await
                .is_err()
        );
        inner
            .reference(
                "refs/remotes/origin/topic/integrate",
                tip,
                true,
                "fixture restore",
            )
            .unwrap();
        let (merge, _) = integrate_review(
            &store,
            remote_integrate_request(
                &store,
                "topic/publish",
                remote_next,
                "merge",
                "origin/topic/integrate",
                tip,
            )
            .await,
        )
        .await;
        let merged = integrate::handle(10, &store, WorkspaceGitScopeIntegrateApply, &merge)
            .await
            .unwrap();
        assert_eq!(merged["resultHeadOid"], tip.to_string());
        assert_eq!(
            std::fs::read(nested.join("integrated.txt")).unwrap(),
            b"remote merge\n"
        );
        let local = add_file_commit(&inner, tip, Some("HEAD"), "local.txt", b"local replay\n");
        inner
            .checkout_head(Some(git2::build::CheckoutBuilder::new().force()))
            .unwrap();
        let onto = add_file_commit(
            &bare,
            tip,
            Some("refs/heads/topic/rebase"),
            "onto.txt",
            b"remote base\n",
        );
        let fetch = review(
            &store,
            request(&store, "topic/publish", local, "fetch", None).await,
        )
        .await;
        sync::handle(10, &store, WorkspaceGitScopeSyncApply, &fetch)
            .await
            .unwrap();
        let (rebase, preview) = integrate_review(
            &store,
            remote_integrate_request(
                &store,
                "topic/publish",
                local,
                "rebase",
                "origin/topic/rebase",
                onto,
            )
            .await,
        )
        .await;
        assert_eq!(
            preview["plan"]["rewrite"]["replayed"][0]["oldOid"],
            local.to_string()
        );
        let result = integrate::handle(10, &store, WorkspaceGitScopeIntegrateApply, &rebase)
            .await
            .unwrap();
        let head = Oid::from_str(result["resultHeadOid"].as_str().unwrap()).unwrap();
        assert_eq!(inner.find_commit(head).unwrap().parent_id(0).unwrap(), onto);
        assert_eq!(
            std::fs::read(nested.join("local.txt")).unwrap(),
            b"local replay\n"
        );
        assert_eq!(
            std::fs::read(nested.join("onto.txt")).unwrap(),
            b"remote base\n"
        );
        assert_eq!(
            inner
                .find_branch("topic/publish", git2::BranchType::Local)
                .unwrap()
                .upstream()
                .unwrap()
                .name()
                .unwrap(),
            Some("origin/topic/publish")
        );
        assert_eq!(
            bare.find_reference("refs/heads/topic/publish")
                .unwrap()
                .target(),
            Some(remote_next)
        );
        assert_eq!(outer.head().unwrap().target(), Some(outer_head));
        assert_eq!(
            std::fs::read(outer.path().join("index")).unwrap(),
            outer_index
        );
        assert_eq!(
            std::fs::read(workspace.join("note.txt")).unwrap(),
            b"outer\n"
        );
    }

    #[tokio::test]
    async fn linked_worktree_and_submodule_reads_are_exact_and_mutations_stay_blocked() {
        let _alone = TEST_GATE.lock().await;
        use MobileWorkspaceFileOperation::*;
        let temp = tempfile::tempdir().unwrap();
        let workspace = temp.path().join("workspace");
        let outer = init_repo(&workspace, "outer-original\n");
        let outer_oid = outer.head().unwrap().target().unwrap();
        let source_path = temp.path().join("dependency");
        let source = init_repo(&source_path, "submodule-original\n");
        let source_oid = source.head().unwrap().target().unwrap();
        let git = |cwd: &Path, args: &[&str]| {
            let output = std::process::Command::new("git")
                .current_dir(cwd)
                .args([
                    "-c",
                    "core.autocrlf=false",
                    "-c",
                    "protocol.file.allow=always",
                ])
                .args(args)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "Git fixture failed: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        };
        git(
            &workspace,
            &["worktree", "add", "-b", "linked/mobile", "linked"],
        );
        git(
            &workspace,
            &[
                "submodule",
                "add",
                "--name",
                "dependency",
                source_path.to_str().unwrap(),
                "deps/lib",
            ],
        );
        let linked = workspace.join("linked");
        let module = workspace.join("deps/lib");
        git(&module, &["checkout", "--detach", &source_oid.to_string()]);
        let linked_repo = Repository::open(&linked).unwrap();
        let module_repo = Repository::open(&module).unwrap();
        // Checkout uses the repository's actual configuration, rather than
        // the fixture command's temporary -c core.autocrlf=false override.
        module_repo
            .config()
            .unwrap()
            .set_bool("core.autocrlf", false)
            .unwrap();
        for repo in [&linked_repo, &module_repo] {
            let mut config = repo.config().unwrap();
            config.set_str("user.name", "Test").unwrap();
            config.set_str("user.email", "test@example.invalid").unwrap();
        }
        assert!(linked_repo.is_worktree());
        assert!(module_repo.head_detached().unwrap());
        std::fs::write(linked.join("note.txt"), "linked working\n").unwrap();
        std::fs::write(module.join("note.txt"), "submodule working\n").unwrap();
        let outer_index = std::fs::read(outer.path().join("index")).unwrap();
        let linked_index = std::fs::read(linked_repo.path().join("index")).unwrap();
        let module_index = std::fs::read(module_repo.path().join("index")).unwrap();
        let store = RuntimeStore::open_for_test(&temp.path().join("runtime"))
            .await
            .unwrap();
        let now = chrono::Utc::now();
        store
            .upsert_project(Project {
                id: "p".into(),
                name: "Project".into(),
                repo_path: workspace.to_string_lossy().into_owned(),
                created_at: now,
                updated_at: now,
                kind: ProjectKind::GitRepository,
            })
            .await
            .unwrap();
        store
            .upsert_workspace(Workspace {
                id: "ws".into(),
                instance_id: "instance".into(),
                host_id: LOCAL_HOST_ID.into(),
                project_id: "p".into(),
                name: "Workspace".into(),
                branch: None,
                path: workspace.to_string_lossy().into_owned(),
                created_at: now,
                updated_at: now,
                kind: WorkspaceKind::Main,
                status: WorkspaceStatus::Active,
                source_branch: None,
                reuses_existing_branch: false,
                is_pinned: false,
                tag_ids: vec![],
                tag_names: vec![],
                section_id: None,
                parent_workspace_id: None,
                child_count: 0,
                archived_at: None,
            })
            .await
            .unwrap();
        let mut saved_module_status = Value::Null;
        for (root, kind, head, branch, expected) in [
            (
                "linked",
                "linkedWorktree",
                outer_oid,
                Some("linked/mobile"),
                "linked working",
            ),
            (
                "deps/lib",
                "submodule",
                source_oid,
                None,
                "submodule working",
            ),
        ] {
            let legacy = json!({"workspaceId":"ws","gitRoot":root});
            assert!(
                handle(&store, WorkspaceGitScopeStatus, &legacy)
                    .await
                    .is_err()
            );
            let status = handle(
                &store,
                WorkspaceGitScopeStatus,
                &json!({
                    "workspaceId":"ws","gitRoot":root,"inspectLinked":true,
                }),
            )
            .await
            .unwrap();
            assert_eq!(status["rootKind"], kind);
            assert_eq!(status["metadataOwner"], "");
            assert_eq!(status["branch"], json!(branch));
            assert_eq!(status["localBranches"]["headOid"], head.to_string());
            assert_eq!(
                status["localBranches"]["items"].as_array().unwrap().len(),
                usize::from(branch.is_some())
            );
            let catalog = &status["linkedLocalBranches"];
            assert_eq!(catalog["headOid"], head.to_string());
            assert_eq!(catalog["branch"], json!(branch));
            let local_refs = catalog["items"].as_array().unwrap();
            assert!(local_refs.iter().any(|item| item["current"] == false));
            assert_eq!(
                local_refs.iter().filter(|item| item["current"] == true).count(),
                usize::from(branch.is_some())
            );
            assert_eq!(status["linkedBranchCreateSupported"], true);
            let selected = local_refs.iter().find(|item| item["current"] == false).unwrap();
            let mut create = json!({
                "workspaceId":"ws","gitRoot":root,"action":"create",
                "expectedBranch":branch,"expectedHeadOid":head.to_string(),
                "sourceBranch":selected["name"],"sourceOid":selected["oid"],
                "newBranch":"mobile/new-linked","inspectionToken":status["inspectionToken"]
            });
            let child = if kind == "submodule" { &module_repo } else { &linked_repo };
            let destination = "refs/heads/mobile/new-linked";
            let review = branches::handle(10, &store, WorkspaceGitScopeBranchReview, &create)
                .await.unwrap();
            assert_eq!(review["applied"], false);
            assert!(child.find_reference(destination).is_err());
            let mut forbidden = create.clone();
            forbidden["action"] = json!("checkout");
            assert!(branches::handle(10,&store,WorkspaceGitScopeBranchReview,&forbidden).await.is_err());
            forbidden = create.clone();
            forbidden["newBranch"] = json!(selected["name"].as_str().unwrap().to_uppercase());
            assert!(branches::handle(10,&store,WorkspaceGitScopeBranchReview,&forbidden).await.is_err());
            create["confirmed"] = json!(true);
            create["expectedToken"] = json!("0".repeat(64));
            assert!(branches::handle(10,&store,WorkspaceGitScopeBranchApply,&create).await.is_err());
            assert!(child.find_reference(destination).is_err());
            create["expectedToken"] = review["reviewToken"].clone();
            let applied = branches::handle(10,&store,WorkspaceGitScopeBranchApply,&create).await.unwrap();
            assert_eq!(applied["resultBranch"], json!(branch));
            assert_eq!(applied["resultHeadOid"], head.to_string());
            assert_eq!(applied["applied"], true);
            assert_eq!(child.find_reference(destination).unwrap().target().unwrap().to_string(), selected["oid"].as_str().unwrap());
            assert_eq!(child.head().unwrap().peel_to_commit().unwrap().id(), head);
            assert_eq!(child.head_detached().unwrap(), branch.is_none());
            assert!(branches::handle(10,&store,WorkspaceGitScopeBranchApply,&create).await.is_err());
            // Remove only the fixture-created ref before the remaining tests.
            child.find_reference(destination).unwrap().delete().unwrap();
            if kind == "submodule" {
                assert_eq!(status["gitlinkOid"], source_oid.to_string());
                saved_module_status = status.clone();
            } else {
                assert!(status["gitlinkOid"].is_null());
            }
            assert!(
                status["items"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|row| row["relativePath"] == "note.txt" && row["unstaged"] == true)
            );
            let patch = json!({"workspaceId":"ws","gitRoot":root,"relativePath":"note.txt","area":"unstaged",
                "inspectionToken":status["inspectionToken"]});
            let diff = handle(&store, WorkspaceGitScopePatch, &patch)
                .await
                .unwrap();
            assert!(
                diff["patch"]
                    .as_str()
                    .unwrap()
                    .contains(&format!("+{expected}"))
            );
            assert_eq!(diff["inspectionToken"], status["inspectionToken"]);
            let mut stale = patch.clone();
            stale["inspectionToken"] = json!("0".repeat(64));
            assert!(
                handle(&store, WorkspaceGitScopePatch, &stale)
                    .await
                    .is_err()
            );
            let request = json!({"workspaceId":"ws","gitRoot":root,"expectedBranch":branch,
                "expectedHeadOid":head.to_string(),"scopeToken":null,"offset":0,"inspectionToken":status["inspectionToken"]});
            let page = history::handle(10, &store, WorkspaceGitScopeHistory, &request)
                .await
                .unwrap();
            assert_eq!(page["items"][0]["oid"], head.to_string());
            assert_eq!(page["inspectionToken"], status["inspectionToken"]);
            let anchor = json!({"workspaceId":"ws","gitRoot":root,"expectedBranch":branch,
                "expectedHeadOid":head.to_string(),"scopeToken":page["scopeToken"],"inspectionToken":status["inspectionToken"]});
            let mut revision = anchor.clone();
            revision["kind"] = json!("commit");
            revision["targetCommit"] = json!(head.to_string());
            revision["targetBranch"] = Value::Null;
            let files = history::handle(10, &store, WorkspaceGitScopeRevisionFiles, &revision)
                .await
                .unwrap();
            assert!(
                files["items"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|row| row["relativePath"] == "note.txt")
            );
            revision["revisionToken"] = files["revisionToken"].clone();
            revision["relativePath"] = json!("note.txt");
            let diff = history::handle(10, &store, WorkspaceGitScopeRevisionPatch, &revision)
                .await
                .unwrap();
            assert!(diff["patch"].as_str().unwrap().contains("original"));
            let mut file = anchor.clone();
            file["relativePath"] = json!("note.txt");
            file["offset"] = json!(0);
            assert!(
                history::handle(10, &store, WorkspaceGitScopeFileHistory, &file)
                    .await
                    .is_ok()
            );
            assert!(
                history::handle(10, &store, WorkspaceGitScopeBlame, &file)
                    .await
                    .is_ok()
            );
            assert!(
                history::handle(10, &store, WorkspaceGitScopeRemoteStatus, &anchor)
                    .await
                    .is_err()
            );
            assert!(
                write::handle(
                    10,
                    &store,
                    WorkspaceGitScopeStageReview,
                    &json!({
                        "workspaceId":"ws","gitRoot":root,"relativePaths":["note.txt"],"stage":true,
                    })
                )
                .await
                .is_err()
            );
            assert!(
                write::handle(10, &store, WorkspaceGitScopeCommitPreview, &legacy)
                    .await
                    .is_err()
            );
        }
        assert_eq!(outer.head().unwrap().target(), Some(outer_oid));
        assert_eq!(
            std::fs::read(outer.path().join("index")).unwrap(),
            outer_index
        );
        assert_eq!(
            std::fs::read(linked_repo.path().join("index")).unwrap(),
            linked_index
        );
        assert_eq!(
            std::fs::read(module_repo.path().join("index")).unwrap(),
            module_index
        );
        assert_eq!(
            std::fs::read(workspace.join("note.txt")).unwrap(),
            b"outer-original\n"
        );
        assert_eq!(
            std::fs::read(linked.join("note.txt")).unwrap(),
            b"linked working\n"
        );
        assert_eq!(
            std::fs::read(module.join("note.txt")).unwrap(),
            b"submodule working\n"
        );
        // A changed gitlink invalidates a previous inspection even when the
        // actual checked-out submodule HEAD and marker stay unchanged.
        let mut index = outer.index().unwrap();
        index.read(true).unwrap();
        let mut entry = index.get_path(Path::new("deps/lib"), 0).unwrap();
        entry.id = outer_oid;
        index.add(&entry).unwrap();
        index.write().unwrap();
        let stale = json!({"workspaceId":"ws","gitRoot":"deps/lib","relativePath":"note.txt","area":"unstaged",
            "inspectionToken":saved_module_status["inspectionToken"]});
        assert!(
            handle(&store, WorkspaceGitScopePatch, &stale)
                .await
                .is_err()
        );
        let refreshed = handle(
            &store,
            WorkspaceGitScopeStatus,
            &json!({
                "workspaceId":"ws","gitRoot":"deps/lib","inspectLinked":true,
            }),
        )
        .await
        .unwrap();
        assert_eq!(refreshed["gitlinkOid"], outer_oid.to_string());
        async fn linked_anchor(store: &RuntimeStore, root: &str) -> Value {
            let status = handle(
                store,
                WorkspaceGitScopeStatus,
                &json!({"workspaceId":"ws","gitRoot":root,"inspectLinked":true}),
            )
            .await
            .unwrap();
            assert_eq!(status["linkedIndexSupported"], true);
            json!({"workspaceId":"ws","gitRoot":root,"inspectionToken":status["inspectionToken"],
                "expectedBranch":status["branch"],"expectedHeadOid":status["localBranches"]["headOid"]})
        }
        async fn stage_review(store: &RuntimeStore, anchor: &Value, stage: bool) -> Value {
            let mut req = anchor.clone();
            req["relativePaths"] = json!(["note.txt"]);
            req["stage"] = json!(stage);
            let preview = write::handle(10, store, WorkspaceGitScopeStageReview, &req)
                .await
                .unwrap();
            req["expectedToken"] = preview["reviewToken"].clone();
            req["confirmed"] = json!(true);
            req
        }
        let outer_after_gitlink = std::fs::read(outer.path().join("index")).unwrap();
        let anchor = linked_anchor(&store, "linked").await;
        let stage = stage_review(&store, &anchor, true).await;
        assert_eq!(
            std::fs::read(linked_repo.path().join("index")).unwrap(),
            linked_index
        );
        assert!(
            write::handle(11, &store, WorkspaceGitScopeStageApply, &stage)
                .await
                .is_err()
        );
        let lock = linked_repo.path().join("index.lock");
        std::fs::write(&lock, b"another writer").unwrap();
        assert!(
            write::handle(10, &store, WorkspaceGitScopeStageApply, &stage)
                .await
                .is_err()
        );
        assert_eq!(std::fs::read(&lock).unwrap(), b"another writer");
        std::fs::remove_file(&lock).unwrap();
        std::fs::write(linked.join("note.txt"), "late edit\n").unwrap();
        assert!(
            write::handle(10, &store, WorkspaceGitScopeStageApply, &stage)
                .await
                .is_err()
        );
        std::fs::write(linked.join("note.txt"), "linked working\n").unwrap();
        let stage = stage_review(&store, &anchor, true).await;
        write::handle(10, &store, WorkspaceGitScopeStageApply, &stage)
            .await
            .unwrap();
        let mut li = linked_repo.index().unwrap();
        li.read(true).unwrap();
        let staged = li.get_path(Path::new("note.txt"), 0).unwrap().id;
        assert_eq!(
            linked_repo.find_blob(staged).unwrap().content(),
            b"linked working\n"
        );
        let unstage = stage_review(&store, &anchor, false).await;
        write::handle(10, &store, WorkspaceGitScopeStageApply, &unstage)
            .await
            .unwrap();
        li.read(true).unwrap();
        assert_eq!(
            li.get_path(Path::new("note.txt"), 0).unwrap().id,
            outer
                .find_commit(outer_oid)
                .unwrap()
                .tree()
                .unwrap()
                .get_path(Path::new("note.txt"))
                .unwrap()
                .id()
        );
        assert_eq!(
            std::fs::read(linked.join("note.txt")).unwrap(),
            b"linked working\n"
        );
        let stage = stage_review(&store, &anchor, true).await;
        write::handle(10, &store, WorkspaceGitScopeStageApply, &stage)
            .await
            .unwrap();
        let preview = write::handle(10, &store, WorkspaceGitScopeCommitPreview, &anchor)
            .await
            .unwrap();
        assert_eq!(preview["paths"], json!(["note.txt"]));
        let mut patch = anchor.clone();
        patch["relativePath"] = json!("note.txt");
        patch["expectedToken"] = preview["reviewToken"].clone();
        assert!(
            write::handle(10, &store, WorkspaceGitScopeCommitPatch, &patch)
                .await
                .unwrap()["patch"]
                .as_str()
                .unwrap()
                .contains("linked working")
        );
        let mut commit = anchor.clone();
        commit["expectedToken"] = preview["reviewToken"].clone();
        commit["confirmed"] = json!(true);
        commit["message"] = json!("Linked mobile commit");
        std::fs::write(linked.join("note.txt"), "unstaged after review\n").unwrap();
        // Force a second checkout of the same branch; commit must refuse it.
        git(
            &workspace,
            &["worktree", "add", "--force", "duplicate", "linked/mobile"],
        );
        assert!(
            write::handle(10, &store, WorkspaceGitScopeCommitApply, &commit)
                .await
                .is_err()
        );
        git(&workspace, &["worktree", "remove", "--force", "duplicate"]);
        let before = std::fs::read(linked_repo.path().join("index")).unwrap();
        let result = write::handle(10, &store, WorkspaceGitScopeCommitApply, &commit)
            .await
            .unwrap();
        let commit_oid = history::oid(result["commitOid"].as_str().unwrap()).unwrap();
        assert_eq!(linked_repo.head().unwrap().target(), Some(commit_oid));
        assert_eq!(
            linked_repo
                .find_commit(commit_oid)
                .unwrap()
                .parent_id(0)
                .unwrap(),
            outer_oid
        );
        assert_eq!(
            std::fs::read(linked_repo.path().join("index")).unwrap(),
            before
        );
        assert_eq!(
            std::fs::read(linked.join("note.txt")).unwrap(),
            b"unstaged after review\n"
        );
        assert!(
            write::handle(10, &store, WorkspaceGitScopeCommitApply, &commit)
                .await
                .is_err()
        );
        // A detached submodule can stage/unstage, but cannot silently create
        // an unreachable commit or update the parent's recorded gitlink.
        let module_anchor = linked_anchor(&store, "deps/lib").await;
        assert_eq!(module_anchor["expectedBranch"], Value::Null);
        assert!(
            write::handle(10, &store, WorkspaceGitScopeCommitPreview, &module_anchor)
                .await
                .is_err()
        );
        let stage = stage_review(&store, &module_anchor, true).await;
        write::handle(10, &store, WorkspaceGitScopeStageApply, &stage)
            .await
            .unwrap();
        let mut mi = module_repo.index().unwrap();
        mi.read(true).unwrap();
        assert_eq!(
            module_repo
                .find_blob(mi.get_path(Path::new("note.txt"), 0).unwrap().id)
                .unwrap()
                .content(),
            b"submodule working\n"
        );
        let unstage = stage_review(&store, &module_anchor, false).await;
        write::handle(10, &store, WorkspaceGitScopeStageApply, &unstage)
            .await
            .unwrap();
        git(&module, &["checkout", "-b", "mobile/attached"]);
        let module_anchor = linked_anchor(&store, "deps/lib").await;
        let stage = stage_review(&store, &module_anchor, true).await;
        write::handle(10, &store, WorkspaceGitScopeStageApply, &stage)
            .await
            .unwrap();
        let preview = write::handle(10, &store, WorkspaceGitScopeCommitPreview, &module_anchor)
            .await
            .unwrap();
        let mut commit = module_anchor;
        commit["expectedToken"] = preview["reviewToken"].clone();
        commit["confirmed"] = json!(true);
        commit["message"] = json!("Submodule mobile commit");
        let before = std::fs::read(module_repo.path().join("index")).unwrap();
        let receipt = write::handle(10, &store, WorkspaceGitScopeCommitApply, &commit)
            .await
            .unwrap();
        let new_head = history::oid(receipt["commitOid"].as_str().unwrap()).unwrap();
        assert_eq!(
            module_repo
                .find_commit(new_head)
                .unwrap()
                .parent_id(0)
                .unwrap(),
            source_oid
        );
        assert_eq!(
            std::fs::read(module_repo.path().join("index")).unwrap(),
            before
        );
        assert_eq!(
            std::fs::read(module.join("note.txt")).unwrap(),
            b"submodule working\n"
        );
        assert_eq!(outer.head().unwrap().target(), Some(outer_oid));
        assert_eq!(
            std::fs::read(outer.path().join("index")).unwrap(),
            outer_after_gitlink
        );
        assert_eq!(
            std::fs::read(workspace.join("note.txt")).unwrap(),
            b"outer-original\n"
        );
        // Stage the module's exact new HEAD in the parent's index only.
        let child_head = module_repo.head().unwrap().target().unwrap();
        let mut anchor = linked_anchor(&store, "deps/lib").await;
        anchor["expectedGitlinkOid"] = json!(outer_oid.to_string());
        let module_index = std::fs::read(module_repo.path().join("index")).unwrap();
        let outer_before = std::fs::read(outer.path().join("index")).unwrap();
        let mut req = anchor.clone();
        let preview = write::handle(10, &store, WorkspaceGitScopeGitlinkReview, &req)
            .await
            .unwrap();
        assert_eq!(preview["plan"]["parentRoot"], "");
        assert_eq!(preview["plan"]["relativePath"], "deps/lib");
        assert_eq!(preview["plan"]["previousGitlinkOid"], outer_oid.to_string());
        assert_eq!(preview["plan"]["newGitlinkOid"], child_head.to_string());
        assert_eq!(
            std::fs::read(outer.path().join("index")).unwrap(),
            outer_before
        );
        req["expectedToken"] = preview["reviewToken"].clone();
        req["confirmed"] = json!(true);
        assert!(
            write::handle(11, &store, WorkspaceGitScopeGitlinkApply, &req)
                .await
                .is_err()
        );
        let lock = outer.path().join("index.lock");
        std::fs::write(&lock, b"fixture lock").unwrap();
        assert!(
            write::handle(10, &store, WorkspaceGitScopeGitlinkApply, &req)
                .await
                .is_err()
        );
        assert_eq!(std::fs::read(&lock).unwrap(), b"fixture lock");
        std::fs::remove_file(&lock).unwrap();
        let child_lock = module_repo.path().join("index.lock");
        std::fs::write(&child_lock, b"child lock").unwrap();
        assert!(
            write::handle(10, &store, WorkspaceGitScopeGitlinkApply, &req)
                .await
                .is_err()
        );
        assert_eq!(std::fs::read(&child_lock).unwrap(), b"child lock");
        std::fs::remove_file(&child_lock).unwrap();
        // Changing an unrelated parent's staged entry invalidates the review.
        let mut index = outer.index().unwrap();
        index.read(true).unwrap();
        let mut note = index.get_path(Path::new("note.txt"), 0).unwrap();
        note.id = outer.blob(b"unrelated staged data\n").unwrap();
        index.add(&note).unwrap();
        index.write().unwrap();
        assert!(
            write::handle(10, &store, WorkspaceGitScopeGitlinkApply, &req)
                .await
                .is_err()
        );
        let preview = write::handle(10, &store, WorkspaceGitScopeGitlinkReview, &anchor)
            .await
            .unwrap();
        req["expectedToken"] = preview["reviewToken"].clone();
        let result = write::handle(10, &store, WorkspaceGitScopeGitlinkApply, &req)
            .await
            .unwrap();
        assert_eq!(result["applied"], true);
        index.read(true).unwrap();
        let updated = index.get_path(Path::new("deps/lib"), 0).unwrap();
        assert_eq!(updated.mode, 0o160000);
        assert_eq!(updated.id, child_head);
        assert_eq!(
            index.get_path(Path::new("note.txt"), 0).unwrap().id,
            note.id
        );
        assert_eq!(outer.head().unwrap().target(), Some(outer_oid));
        assert_eq!(module_repo.head().unwrap().target(), Some(child_head));
        assert_eq!(
            std::fs::read(module_repo.path().join("index")).unwrap(),
            module_index
        );
        assert_eq!(
            std::fs::read(module.join("note.txt")).unwrap(),
            b"submodule working\n"
        );
        assert_eq!(
            std::fs::read(workspace.join("note.txt")).unwrap(),
            b"outer-original\n"
        );
        let status = handle(
            &store,
            WorkspaceGitScopeStatus,
            &json!({"workspaceId":"ws","gitRoot":"deps/lib","inspectLinked":true}),
        )
        .await
        .unwrap();
        assert_eq!(status["gitlinkOid"], child_head.to_string());
        assert_eq!(status["inspectionToken"], result["newInspectionToken"]);
        assert!(
            write::handle(10, &store, WorkspaceGitScopeGitlinkApply, &req)
                .await
                .is_err()
        );
        let mut wrong = linked_anchor(&store, "linked").await;
        wrong["expectedGitlinkOid"] = json!(outer_oid.to_string());
        assert!(
            write::handle(10, &store, WorkspaceGitScopeGitlinkReview, &wrong)
                .await
                .is_err()
        );
        // Commit a fixture parent tree whose gitlink records the original
        // source commit, leaving the newer child and unrelated staged note.
        let mut committed_index = outer.index().unwrap();
        committed_index.read(true).unwrap();
        let mut committed_link = committed_index.get_path(Path::new("deps/lib"), 0).unwrap();
        committed_link.id = source_oid;
        committed_index.add(&committed_link).unwrap();
        let old_parent = outer.find_commit(outer_oid).unwrap();
        let mut committed_note = committed_index.get_path(Path::new("note.txt"), 0).unwrap();
        committed_note.id = old_parent
            .tree()
            .unwrap()
            .get_path(Path::new("note.txt"))
            .unwrap()
            .id();
        committed_index.add(&committed_note).unwrap();
        let tree = outer
            .find_tree(committed_index.write_tree_to(&outer).unwrap())
            .unwrap();
        let sig = git2::Signature::now("Parent fixture", "parent@example.invalid").unwrap();
        let parent_head = outer
            .commit(
                Some("HEAD"),
                &sig,
                &sig,
                "Record submodule",
                &tree,
                &[&old_parent],
            )
            .unwrap();
        index.read(true).unwrap();
        assert_eq!(
            index.get_path(Path::new("deps/lib"), 0).unwrap().id,
            child_head
        );
        assert_eq!(
            index.get_path(Path::new("note.txt"), 0).unwrap().id,
            note.id
        );

        async fn module_status(store: &RuntimeStore) -> Value {
            handle(
                store,
                WorkspaceGitScopeStatus,
                &json!({
                    "workspaceId":"ws","gitRoot":"deps/lib","inspectLinked":true
                }),
            )
            .await
            .unwrap()
        }
        async fn module_request(store: &RuntimeStore, action: &str) -> Value {
            let status = module_status(store).await;
            let mut req = json!({"workspaceId":"ws","gitRoot":"deps/lib",
                "inspectionToken":status["inspectionToken"],"expectedBranch":status["branch"],
                "expectedHeadOid":status["localBranches"]["headOid"],
                "expectedGitlinkOid":status["gitlinkOid"],"action":action});
            if action == "unstage" {
                req["expectedParentHeadOid"] =
                    status["parentGitlinkUnstage"]["parentHeadOid"].clone();
                req["expectedParentHeadGitlinkOid"] =
                    status["parentGitlinkUnstage"]["parentHeadGitlinkOid"].clone();
            }
            req
        }
        async fn module_review(store: &RuntimeStore, mut req: Value) -> (Value, Value) {
            let preview = write::handle(10, store, WorkspaceGitScopeGitlinkReview, &req)
                .await
                .unwrap();
            req["expectedToken"] = preview["reviewToken"].clone();
            req["confirmed"] = json!(true);
            (req, preview)
        }
        let status = module_status(&store).await;
        assert_eq!(
            status["parentGitlinkUnstage"]["parentHeadOid"],
            parent_head.to_string()
        );
        assert_eq!(
            status["parentGitlinkUnstage"]["parentHeadGitlinkOid"],
            source_oid.to_string()
        );
        let (unstage, preview) =
            module_review(&store, module_request(&store, "unstage").await).await;
        assert_eq!(
            preview["plan"]["previousGitlinkOid"],
            child_head.to_string()
        );
        assert_eq!(preview["plan"]["newGitlinkOid"], source_oid.to_string());
        assert_eq!(preview["action"], "unstage");
        assert!(
            write::handle(11, &store, WorkspaceGitScopeGitlinkApply, &unstage)
                .await
                .is_err()
        );
        let result = write::handle(10, &store, WorkspaceGitScopeGitlinkApply, &unstage)
            .await
            .unwrap();
        index.read(true).unwrap();
        assert_eq!(
            index.get_path(Path::new("deps/lib"), 0).unwrap().id,
            source_oid
        );
        assert_eq!(
            index.get_path(Path::new("note.txt"), 0).unwrap().id,
            note.id
        );
        assert_eq!(module_repo.head().unwrap().target(), Some(child_head));
        assert_eq!(
            std::fs::read(module_repo.path().join("index")).unwrap(),
            module_index
        );
        assert_eq!(
            std::fs::read(module.join("note.txt")).unwrap(),
            b"submodule working\n"
        );
        let status = module_status(&store).await;
        assert_eq!(status["inspectionToken"], result["newInspectionToken"]);
        assert!(status["parentGitlinkUnstage"].is_null());
        assert_eq!(status["submoduleCheckoutSupported"], true);
        let parent_bytes = std::fs::read(outer.path().join("index")).unwrap();
        let (checkout, preview) =
            module_review(&store, module_request(&store, "checkoutRecorded").await).await;
        assert_eq!(preview["plan"]["targetOid"], source_oid.to_string());
        assert_eq!(preview["plan"]["retainedRef"], "refs/heads/mobile/attached");
        assert_eq!(preview["plan"]["changes"][0]["path"], "note.txt");
        assert_eq!(
            std::fs::read(module_repo.path().join("index")).unwrap(),
            module_index
        );
        assert!(
            write::handle(11, &store, WorkspaceGitScopeGitlinkApply, &checkout)
                .await
                .is_err()
        );
        std::fs::write(module.join("note.txt"), "late working edit\n").unwrap();
        assert!(
            write::handle(10, &store, WorkspaceGitScopeGitlinkApply, &checkout)
                .await
                .is_err()
        );
        assert_eq!(
            std::fs::read(module.join("note.txt")).unwrap(),
            b"late working edit\n"
        );
        std::fs::write(module.join("note.txt"), "submodule working\n").unwrap();
        let (checkout, _) =
            module_review(&store, module_request(&store, "checkoutRecorded").await).await;
        std::fs::write(&child_lock, b"existing child lock").unwrap();
        assert!(
            write::handle(10, &store, WorkspaceGitScopeGitlinkApply, &checkout)
                .await
                .is_err()
        );
        assert_eq!(std::fs::read(&child_lock).unwrap(), b"existing child lock");
        std::fs::remove_file(&child_lock).unwrap();
        let result = write::handle(10, &store, WorkspaceGitScopeGitlinkApply, &checkout)
            .await
            .unwrap();
        assert_eq!(result["applied"], true);
        let after = module_status(&store).await;
        assert_eq!(after["inspectionToken"], result["newInspectionToken"]);
        assert_eq!(after["localBranches"]["headOid"], source_oid.to_string());
        assert_eq!(after["detachedHead"], true);
        assert_eq!(after["submoduleCheckoutSupported"], false);
        assert_eq!(
            module_repo
                .find_reference("refs/heads/mobile/attached")
                .unwrap()
                .target(),
            Some(child_head)
        );
        assert_eq!(
            std::fs::read(module.join("note.txt")).unwrap(),
            b"submodule-original\n"
        );
        assert_eq!(
            std::fs::read(outer.path().join("index")).unwrap(),
            parent_bytes
        );
        assert_eq!(outer.head().unwrap().target(), Some(parent_head));
        assert_eq!(
            std::fs::read(workspace.join("note.txt")).unwrap(),
            b"outer-original\n"
        );
        assert_eq!(linked_repo.head().unwrap().target(), Some(commit_oid));
        assert!(
            write::handle(10, &store, WorkspaceGitScopeGitlinkApply, &checkout)
                .await
                .is_err()
        );
        // A detached orphan commit must not be abandoned, even if clean.
        git(
            &module,
            &["commit", "--allow-empty", "-m", "unsaved detached work"],
        );
        let status = module_status(&store).await;
        assert_eq!(status["submoduleCheckoutSupported"], false);
        assert!(
            write::handle(
                10,
                &store,
                WorkspaceGitScopeGitlinkReview,
                &module_request(&store, "checkoutRecorded").await
            )
            .await
            .is_err()
        );
        // A fake .git pointer, even into the actual common store, cannot
        // masquerade as the registered linked worktree or submodule.
        let fake = workspace.join("fake");
        std::fs::create_dir(&fake).unwrap();
        for target in [
            linked_repo.path(),
            module_repo.path(),
            outer.path(),
            source.path(),
        ] {
            std::fs::write(fake.join(".git"), format!("gitdir: {}\n", target.display())).unwrap();
            assert!(
                handle(
                    &store,
                    WorkspaceGitScopeStatus,
                    &json!({
                        "workspaceId":"ws","gitRoot":"fake","inspectLinked":true,
                    })
                )
                .await
                .is_err()
            );
        }
        // Linked branch checkout must not overwrite a dirty checkout or a
        // branch occupied by the owner or another linked worktree.
        git(&workspace, &["worktree", "add", "-b", "mobile/switch-target", "peer", &outer_oid.to_string()]);
        let peer_path = workspace.join("peer");
        let peer = Repository::open(&peer_path).unwrap();
        let peer_head_path = peer.path().join("HEAD");
        let peer_index_path = peer.path().join("index");
        let linked_status = handle(&store, WorkspaceGitScopeStatus,
            &json!({"workspaceId":"ws","gitRoot":"linked","inspectLinked":true})).await.unwrap();
        assert!(linked_status["linkedBranchCheckoutOccupied"].as_array().unwrap()
            .iter().any(|name| name == "mobile/switch-target"));
        let mut switch = linked_anchor(&store, "linked").await;
        switch["action"] = json!("checkout");
        switch["sourceBranch"] = json!("mobile/switch-target");
        switch["sourceOid"] = json!(outer_oid.to_string());
        switch["newBranch"] = Value::Null;
        assert!(branches::handle(10,&store,WorkspaceGitScopeBranchReview,&switch).await.is_err());
        git(&peer_path, &["checkout", "--detach", &outer_oid.to_string()]);
        assert!(branches::handle(10,&store,WorkspaceGitScopeBranchReview,&switch).await.is_err());
        assert_eq!(std::fs::read(linked.join("note.txt")).unwrap(), b"unstaged after review\n");
        std::fs::write(linked.join("note.txt"), "linked working\n").unwrap();
        let before_index = std::fs::read(linked_repo.path().join("index")).unwrap();
        let before_parent = std::fs::read(outer.path().join("index")).unwrap();
        let before_peer_head = std::fs::read(&peer_head_path).unwrap();
        let before_peer_index = std::fs::read(&peer_index_path).unwrap();
        let review = branches::handle(10,&store,WorkspaceGitScopeBranchReview,&switch).await.unwrap();
        assert_eq!(review["applied"], false);
        assert_eq!(review["resultHeadOid"], commit_oid.to_string());
        assert_eq!(review["changes"][0]["path"], "note.txt");
        assert_eq!(review["targetTreeOid"], outer.find_commit(outer_oid).unwrap().tree_id().to_string());
        assert_eq!(std::fs::read(linked_repo.path().join("index")).unwrap(), before_index);
        switch["confirmed"] = json!(true);
        switch["expectedToken"] = review["reviewToken"].clone();
        assert!(branches::handle(11,&store,WorkspaceGitScopeBranchApply,&switch).await.is_err());
        git(&peer_path, &["checkout", "mobile/switch-target"]);
        assert!(branches::handle(10,&store,WorkspaceGitScopeBranchApply,&switch).await.is_err());
        git(&peer_path, &["checkout", "--detach", &outer_oid.to_string()]);
        switch.as_object_mut().unwrap().remove("confirmed");
        switch.as_object_mut().unwrap().remove("expectedToken");
        let review = branches::handle(10,&store,WorkspaceGitScopeBranchReview,&switch).await.unwrap();
        switch["confirmed"] = json!(true);
        switch["expectedToken"] = review["reviewToken"].clone();
        let peer_lock = peer.path().join("HEAD.lock");
        std::fs::write(&peer_lock, b"peer writer").unwrap();
        assert!(branches::handle(10,&store,WorkspaceGitScopeBranchApply,&switch).await.is_err());
        assert_eq!(std::fs::read(&peer_lock).unwrap(), b"peer writer");
        std::fs::remove_file(&peer_lock).unwrap();
        let child_lock = linked_repo.path().join("index.lock");
        std::fs::write(&child_lock, b"selected writer").unwrap();
        assert!(branches::handle(10,&store,WorkspaceGitScopeBranchApply,&switch).await.is_err());
        assert_eq!(std::fs::read(&child_lock).unwrap(), b"selected writer");
        std::fs::remove_file(&child_lock).unwrap();
        std::fs::write(linked.join("note.txt"), "late edit\n").unwrap();
        assert!(branches::handle(10,&store,WorkspaceGitScopeBranchApply,&switch).await.is_err());
        assert_eq!(std::fs::read(linked.join("note.txt")).unwrap(), b"late edit\n");
        std::fs::write(linked.join("note.txt"), "linked working\n").unwrap();
        switch.as_object_mut().unwrap().remove("confirmed");
        switch.as_object_mut().unwrap().remove("expectedToken");
        let review = branches::handle(10,&store,WorkspaceGitScopeBranchReview,&switch).await.unwrap();
        switch["confirmed"] = json!(true);
        switch["expectedToken"] = review["reviewToken"].clone();
        let peer_head_before_apply = std::fs::read(&peer_head_path).unwrap();
        let peer_index_before_apply = std::fs::read(&peer_index_path).unwrap();
        let result = branches::handle(10,&store,WorkspaceGitScopeBranchApply,&switch).await.unwrap();
        assert_eq!(result["applied"], true);
        assert_eq!(result["resultBranch"], "mobile/switch-target");
        assert_eq!(result["resultHeadOid"], outer_oid.to_string());
        assert_eq!(result["changes"], review["changes"]);
        assert_eq!(linked_repo.head().unwrap().shorthand().unwrap(), "mobile/switch-target");
        assert_eq!(linked_repo.head().unwrap().target(), Some(outer_oid));
        assert_eq!(linked_repo.find_reference("refs/heads/linked/mobile").unwrap().target(), Some(commit_oid));
        assert_eq!(std::fs::read(linked.join("note.txt")).unwrap(), b"outer-original\n");
        assert_eq!(std::fs::read(outer.path().join("index")).unwrap(), before_parent);
        assert_eq!(outer.head().unwrap().target(), Some(parent_head));
        assert_eq!(std::fs::read(&peer_head_path).unwrap(), peer_head_before_apply);
        assert_eq!(std::fs::read(&peer_index_path).unwrap(), peer_index_before_apply);
        assert_eq!(peer_head_before_apply, before_peer_head);
        // The peer's normal Git checkouts may refresh stat-cache bytes; only
        // the mobile operation itself must leave its index byte-identical.
        assert!(!before_peer_index.is_empty());
        assert!(!peer_lock.exists());
        assert!(!child_lock.exists());
        assert!(branches::handle(10,&store,WorkspaceGitScopeBranchApply,&switch).await.is_err());
        // Review edits to unoccupied local refs. Preserve the source reflog
        // byte-for-byte on rename and never remove an unmerged branch.
        git(&linked, &["branch", "mobile/edit-source", &outer_oid.to_string()]);
        let source_ref = "refs/heads/mobile/edit-source";
        let target_ref = "refs/heads/mobile/edit-renamed";
        let source_log = outer.path().join("logs").join(source_ref);
        let target_log = outer.path().join("logs").join(target_ref);
        let original_log = std::fs::read(&source_log).unwrap();
        assert!(!original_log.is_empty());
        let linked_status = handle(&store, WorkspaceGitScopeStatus,
            &json!({"workspaceId":"ws","gitRoot":"linked","inspectLinked":true})).await.unwrap();
        assert_eq!(linked_status["linkedBranchEditSupported"], true);
        let mut edit = linked_anchor(&store, "linked").await;
        edit["action"] = json!("rename");
        edit["sourceBranch"] = json!("mobile/edit-source");
        edit["sourceOid"] = json!(outer_oid.to_string());
        edit["newBranch"] = json!("mobile/edit-renamed");
        let mut invalid = edit.clone();
        invalid["newBranch"] = json!("MOBILE/EDIT-SOURCE");
        assert!(branches::handle(10,&store,WorkspaceGitScopeBranchReview,&invalid).await.is_err());
        invalid = edit.clone();
        invalid["newBranch"] = json!("main");
        assert!(branches::handle(10,&store,WorkspaceGitScopeBranchReview,&invalid).await.is_err());
        invalid = edit.clone();
        invalid["sourceBranch"] = json!("mobile/switch-target");
        assert!(branches::handle(10,&store,WorkspaceGitScopeBranchReview,&invalid).await.is_err());
        invalid["action"] = json!("delete");
        invalid["sourceBranch"] = json!("linked/mobile");
        invalid["sourceOid"] = json!(commit_oid.to_string());
        invalid["newBranch"] = Value::Null;
        assert!(branches::handle(10,&store,WorkspaceGitScopeBranchReview,&invalid).await.is_err());
        assert_eq!(linked_repo.find_reference("refs/heads/linked/mobile").unwrap().target(), Some(commit_oid));
        git(&peer_path, &["checkout", "mobile/edit-source"]);
        assert!(branches::handle(10,&store,WorkspaceGitScopeBranchReview,&edit).await.is_err());
        git(&peer_path, &["checkout", "--detach", &outer_oid.to_string()]);
        let mut cfg = linked_repo.config().unwrap();
        cfg.set_str("branch.mobile/edit-source.remote", "origin").unwrap();
        assert!(branches::handle(10,&store,WorkspaceGitScopeBranchReview,&edit).await.is_err());
        cfg.remove("branch.mobile/edit-source.remote").unwrap();
        drop(cfg);
        let review = branches::handle(10,&store,WorkspaceGitScopeBranchReview,&edit).await.unwrap();
        assert_eq!(review["applied"], false);
        assert!(linked_repo.find_reference(target_ref).is_err());
        assert_eq!(std::fs::read(&source_log).unwrap(), original_log);
        edit["confirmed"] = json!(true);
        edit["expectedToken"] = review["reviewToken"].clone();
        assert!(branches::handle(11,&store,WorkspaceGitScopeBranchApply,&edit).await.is_err());
        std::fs::write(&peer_lock, b"peer writer").unwrap();
        assert!(branches::handle(10,&store,WorkspaceGitScopeBranchApply,&edit).await.is_err());
        assert_eq!(std::fs::read(&peer_lock).unwrap(), b"peer writer");
        std::fs::remove_file(&peer_lock).unwrap();
        git(&peer_path, &["checkout", "mobile/edit-source"]);
        assert!(branches::handle(10,&store,WorkspaceGitScopeBranchApply,&edit).await.is_err());
        assert!(linked_repo.find_reference(target_ref).is_err());
        git(&peer_path, &["checkout", "--detach", &outer_oid.to_string()]);
        edit.as_object_mut().unwrap().remove("confirmed");
        edit.as_object_mut().unwrap().remove("expectedToken");
        let review = branches::handle(10,&store,WorkspaceGitScopeBranchReview,&edit).await.unwrap();
        edit["confirmed"] = json!(true);
        edit["expectedToken"] = review["reviewToken"].clone();
        let own_head = std::fs::read(linked_repo.path().join("HEAD")).unwrap();
        let own_index = std::fs::read(linked_repo.path().join("index")).unwrap();
        let peer_head = std::fs::read(&peer_head_path).unwrap();
        let peer_index = std::fs::read(&peer_index_path).unwrap();
        let config_bytes = std::fs::read(outer.path().join("config")).unwrap();
        let renamed = branches::handle(10,&store,WorkspaceGitScopeBranchApply,&edit).await.unwrap();
        assert_eq!(renamed["applied"], true);
        assert_eq!(renamed["resultBranch"], "mobile/switch-target");
        assert!(linked_repo.find_reference(source_ref).is_err());
        assert_eq!(linked_repo.find_reference(target_ref).unwrap().target(), Some(outer_oid));
        assert_eq!(std::fs::read(&target_log).unwrap(), original_log);
        assert!(!source_log.exists());
        assert!(branches::handle(10,&store,WorkspaceGitScopeBranchApply,&edit).await.is_err());
        let mut delete = linked_anchor(&store, "linked").await;
        delete["action"] = json!("delete");
        delete["sourceBranch"] = json!("mobile/edit-renamed");
        delete["sourceOid"] = json!(outer_oid.to_string());
        delete["newBranch"] = Value::Null;
        let review = branches::handle(10,&store,WorkspaceGitScopeBranchReview,&delete).await.unwrap();
        delete["confirmed"] = json!(true);
        delete["expectedToken"] = review["reviewToken"].clone();
        let deleted = branches::handle(10,&store,WorkspaceGitScopeBranchApply,&delete).await.unwrap();
        assert_eq!(deleted["applied"], true);
        assert_eq!(deleted["resultHeadOid"], outer_oid.to_string());
        assert!(linked_repo.find_reference(target_ref).is_err());
        assert!(!target_log.exists());
        assert_eq!(std::fs::read(linked_repo.path().join("HEAD")).unwrap(), own_head);
        assert_eq!(std::fs::read(linked_repo.path().join("index")).unwrap(), own_index);
        assert_eq!(std::fs::read(&peer_head_path).unwrap(), peer_head);
        assert_eq!(std::fs::read(&peer_index_path).unwrap(), peer_index);
        assert_eq!(std::fs::read(outer.path().join("index")).unwrap(), before_parent);
        assert_eq!(std::fs::read(outer.path().join("config")).unwrap(), config_bytes);
        assert_eq!(outer.head().unwrap().target(), Some(parent_head));
        assert_eq!(std::fs::read(linked.join("note.txt")).unwrap(), b"outer-original\n");
        // Respect registered workspace boundaries for a linked checkout.
        let parent = store.find_workspace("ws").await.unwrap().unwrap();
        store
            .upsert_workspace(Workspace {
                id: "child".into(),
                instance_id: "child-instance".into(),
                path: linked.to_string_lossy().into_owned(),
                ..parent
            })
            .await
            .unwrap();
        assert!(
            handle(
                &store,
                WorkspaceGitScopeStatus,
                &json!({
                    "workspaceId":"ws","gitRoot":"linked","inspectLinked":true,
                })
            )
            .await
            .is_err()
        );
    }

    #[tokio::test]
    async fn nested_scope_status_and_patch_never_fall_back_to_outer_repository() {
        let _alone = TEST_GATE.lock().await;
        use MobileWorkspaceFileOperation::*;
        let dir = tempfile::tempdir().unwrap();
        let workspace = dir.path().join("workspace");
        let _outer = init_repo(&workspace, "outer-original\n");
        let nested = workspace.join("packages/inner");
        let inner = init_repo(&nested, "inner-original\n");
        let inner_oid = inner.head().unwrap().target().unwrap();
        inner
            .branch("topic/inner", &inner.find_commit(inner_oid).unwrap(), false)
            .unwrap();
        let outer_oid = _outer.head().unwrap().target().unwrap();
        _outer
            .branch(
                "topic/outer",
                &_outer.find_commit(outer_oid).unwrap(),
                false,
            )
            .unwrap();
        std::fs::write(workspace.join("note.txt"), "outer-changed\n").unwrap();
        std::fs::write(nested.join("note.txt"), "inner-staged\n").unwrap();
        let mut index = inner.index().unwrap();
        index.add_path(Path::new("note.txt")).unwrap();
        index.write().unwrap();
        std::fs::write(nested.join("note.txt"), "inner-working\n").unwrap();
        std::fs::write(nested.join("new.txt"), "new-file\n").unwrap();
        let original_index = std::fs::read(inner.path().join("index")).unwrap();
        let store = RuntimeStore::open_for_test(&dir.path().join("runtime"))
            .await
            .unwrap();
        let now = chrono::Utc::now();
        store
            .upsert_project(Project {
                id: "p".into(),
                name: "Project".into(),
                repo_path: workspace.to_string_lossy().into_owned(),
                created_at: now,
                updated_at: now,
                kind: ProjectKind::GitRepository,
            })
            .await
            .unwrap();
        store
            .upsert_workspace(Workspace {
                id: "ws".into(),
                instance_id: "instance".into(),
                host_id: LOCAL_HOST_ID.into(),
                project_id: "p".into(),
                name: "Workspace".into(),
                branch: None,
                path: workspace.to_string_lossy().into_owned(),
                created_at: now,
                updated_at: now,
                kind: WorkspaceKind::Main,
                status: WorkspaceStatus::Active,
                source_branch: None,
                reuses_existing_branch: false,
                is_pinned: false,
                tag_ids: vec![],
                tag_names: vec![],
                section_id: None,
                parent_workspace_id: None,
                child_count: 0,
                archived_at: None,
            })
            .await
            .unwrap();
        let request = json!({"workspaceId":"ws","gitRoot":"packages/inner"});
        let status = handle(&store, WorkspaceGitScopeStatus, &request)
            .await
            .unwrap();
        assert_eq!(status["gitRoot"], "packages/inner");
        assert_eq!(status["workspaceId"], "ws");
        assert_eq!(status["items"].as_array().unwrap().len(), 2);
        assert_eq!(status["checkoutSupported"], false);
        let branches = status["localBranches"]["items"].as_array().unwrap();
        assert_eq!(branches.len(), 2);
        assert!(branches.iter().any(|item| item["name"] == "topic/inner"
            && item["oid"] == inner_oid.to_string()
            && item["current"] == false));
        assert!(branches.iter().any(|item| item["name"] == status["branch"]
            && item["oid"] == inner_oid.to_string()
            && item["current"] == true));
        assert!(!branches.iter().any(|item| item["name"] == "topic/outer"));
        for (area, file, expected) in [
            ("staged", "note.txt", "+inner-staged"),
            ("unstaged", "note.txt", "+inner-working"),
            ("untracked", "new.txt", "+new-file"),
        ] {
            let patch=handle(&store,WorkspaceGitScopePatch,&json!({"workspaceId":"ws","gitRoot":"packages/inner","relativePath":file,"area":area})).await.unwrap();
            let text = patch["patch"].as_str().unwrap();
            assert!(text.contains(expected), "{text}");
            assert!(!text.contains("outer-changed"));
            assert_eq!(patch["area"], area);
        }
        assert_eq!(
            std::fs::read(inner.path().join("index")).unwrap(),
            original_index
        );
        for root in ["", "packages", "../workspace", "packages/inner/.git"] {
            assert!(
                handle(
                    &store,
                    WorkspaceGitScopeStatus,
                    &json!({"workspaceId":"ws","gitRoot":root})
                )
                .await
                .is_err()
            );
        }
        assert!(handle(&store,WorkspaceGitScopePatch,&json!({"workspaceId":"ws","gitRoot":"packages/inner","relativePath":"../../note.txt","area":"staged"})).await.is_err());
        assert!(
            handle(
                &store,
                WorkspaceGitScopeStatus,
                &json!({"workspaceId":"ws","gitRoot":"packages/inner","cwd":workspace})
            )
            .await
            .is_err()
        );
        // Reviewed writes must affect only the selected independent repo.
        let outer_head = _outer.head().unwrap().target().unwrap();
        let outer_index = std::fs::read(_outer.path().join("index")).unwrap();
        let mut config = inner.config().unwrap();
        config.set_str("user.name", "Nested Test").unwrap();
        config
            .set_str("user.email", "nested@example.invalid")
            .unwrap();
        config.set_bool("commit.gpgsign", false).unwrap();
        drop(config);
        let stage_request = json!({"workspaceId":"ws","gitRoot":"packages/inner","relativePaths":["note.txt","new.txt"],"stage":true});
        let review = write::handle(10, &store, WorkspaceGitScopeStageReview, &stage_request)
            .await
            .unwrap();
        assert_eq!(review["applied"], false);
        assert_eq!(
            std::fs::read(inner.path().join("index")).unwrap(),
            original_index
        );
        let mut apply = stage_request.clone();
        apply["expectedToken"] = review["reviewToken"].clone();
        apply["confirmed"] = json!(false);
        assert!(
            write::handle(10, &store, WorkspaceGitScopeStageApply, &apply)
                .await
                .is_err()
        );
        apply["confirmed"] = json!(true);
        assert!(
            write::handle(11, &store, WorkspaceGitScopeStageApply, &apply)
                .await
                .is_err()
        );
        std::fs::write(nested.join("new.txt"), "changed after review").unwrap();
        assert!(
            write::handle(10, &store, WorkspaceGitScopeStageApply, &apply)
                .await
                .is_err()
        );
        assert_eq!(
            std::fs::read(inner.path().join("index")).unwrap(),
            original_index
        );
        std::fs::write(nested.join("new.txt"), "new-file\n").unwrap();
        let review = write::handle(10, &store, WorkspaceGitScopeStageReview, &stage_request)
            .await
            .unwrap();
        apply["expectedToken"] = review["reviewToken"].clone();
        assert_eq!(
            write::handle(10, &store, WorkspaceGitScopeStageApply, &apply)
                .await
                .unwrap()["applied"],
            true
        );
        assert!(
            write::handle(10, &store, WorkspaceGitScopeStageApply, &apply)
                .await
                .is_err()
        );
        let mut observed = inner.index().unwrap();
        observed.read(true).unwrap();
        assert_eq!(
            inner
                .find_blob(observed.get_path(Path::new("note.txt"), 0).unwrap().id)
                .unwrap()
                .content(),
            b"inner-working\n"
        );
        assert!(observed.get_path(Path::new("new.txt"), 0).is_some());
        drop(observed);
        let mut unstage = json!({"workspaceId":"ws","gitRoot":"packages/inner","relativePaths":["new.txt"],"stage":false});
        let review = write::handle(10, &store, WorkspaceGitScopeStageReview, &unstage)
            .await
            .unwrap();
        unstage["expectedToken"] = review["reviewToken"].clone();
        unstage["confirmed"] = json!(true);
        assert_eq!(
            write::handle(10, &store, WorkspaceGitScopeStageApply, &unstage)
                .await
                .unwrap()["applied"],
            true
        );
        let preview = write::handle(10, &store, WorkspaceGitScopeCommitPreview, &request)
            .await
            .unwrap();
        assert_eq!(preview["paths"], json!(["note.txt"]));
        assert_eq!(preview["stagedFiles"], 1);
        let patch=write::handle(10,&store,WorkspaceGitScopeCommitPatch,&json!({"workspaceId":"ws","gitRoot":"packages/inner","relativePath":"note.txt","expectedToken":preview["reviewToken"]})).await.unwrap();
        assert!(patch["patch"].as_str().unwrap().contains("+inner-working"));
        assert!(!patch["patch"].as_str().unwrap().contains("outer"));
        let commit = json!({"workspaceId":"ws","gitRoot":"packages/inner","expectedToken":preview["reviewToken"],"message":"Nested reviewed commit","confirmed":true});
        assert!(
            write::handle(11, &store, WorkspaceGitScopeCommitApply, &commit)
                .await
                .is_err()
        );
        // An external staged change invalidates the exact preview.
        let mut index = inner.index().unwrap();
        index.read(true).unwrap();
        index.add_path(Path::new("new.txt")).unwrap();
        index.write().unwrap();
        assert!(
            write::handle(10, &store, WorkspaceGitScopeCommitApply, &commit)
                .await
                .is_err()
        );
        index.remove_path(Path::new("new.txt")).unwrap();
        index.write().unwrap();
        std::fs::write(nested.join("note.txt"), "later unstaged\n").unwrap();
        let done = write::handle(10, &store, WorkspaceGitScopeCommitApply, &commit)
            .await
            .unwrap();
        assert_eq!(done["applied"], true);
        let head = inner.head().unwrap().peel_to_commit().unwrap();
        assert_eq!(head.id().to_string(), done["commitOid"]);
        assert_eq!(head.tree_id().to_string(), preview["indexTreeOid"]);
        let tree = head.tree().unwrap();
        let blob = tree
            .get_path(Path::new("note.txt"))
            .unwrap()
            .to_object(&inner)
            .unwrap()
            .peel_to_blob()
            .unwrap();
        assert_eq!(blob.content(), b"inner-working\n");
        assert!(tree.get_path(Path::new("new.txt")).is_err());
        assert_eq!(
            std::fs::read(nested.join("note.txt")).unwrap(),
            b"later unstaged\n"
        );
        assert!(
            write::handle(10, &store, WorkspaceGitScopeCommitApply, &commit)
                .await
                .is_err()
        );
        // Local branch review is bound to the nested root, owner and exact
        // refs. Reference-only operations must preserve dirty working files.
        let active = inner.head().unwrap().shorthand().unwrap().to_owned();
        let tip = head.id();
        // History and tree comparisons must remain read-only even with a
        // dirty working tree and must never fall back to the outer repo.
        let before_history_index = std::fs::read(inner.path().join("index")).unwrap();
        let history_request = json!({"workspaceId":"ws","gitRoot":"packages/inner",
            "expectedBranch":active,"expectedHeadOid":tip.to_string(),
            "scopeToken":null,"offset":0});
        let page = history::handle(10, &store, WorkspaceGitScopeHistory, &history_request)
            .await
            .unwrap();
        assert_eq!(page["items"].as_array().unwrap().len(), 2);
        assert_eq!(page["items"][0]["oid"], tip.to_string());
        assert_eq!(page["items"][0]["firstParent"], inner_oid.to_string());
        assert_eq!(page["items"][1]["oid"], inner_oid.to_string());
        assert_eq!(page["items"][1]["firstParent"], Value::Null);
        assert_eq!(page["nextOffset"], Value::Null);
        assert!(
            !page["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|item| item["oid"] == outer_oid.to_string())
        );
        let selection = |kind: &str, target: Oid, branch: Option<&str>| {
            json!({
                "workspaceId":"ws","gitRoot":"packages/inner","expectedBranch":active,
                "expectedHeadOid":tip.to_string(),"scopeToken":page["scopeToken"],
                "kind":kind,"targetCommit":target.to_string(),"targetBranch":branch
            })
        };
        let commit_selection = selection("commit", tip, None);
        // Lightweight and annotated tags pin both ref object and peeled commit.
        // Ref-only mutations preserve the dirty working file and exact index.
        let tag_anchor = json!({"workspaceId":"ws","gitRoot":"packages/inner",
            "expectedBranch":active,"expectedHeadOid":tip.to_string(),"scopeToken":page["scopeToken"]});
        async fn tag_request(
            store: &RuntimeStore,
            anchor: &Value,
            action: &str,
            name: &str,
            commit: Oid,
            tag: Option<&str>,
            message: Option<&str>,
        ) -> Value {
            let catalog = tags::handle(10, store, WorkspaceGitScopeTagList, anchor)
                .await
                .unwrap();
            let mut req = anchor.clone();
            req["tagToken"] = catalog["tagToken"].clone();
            req["action"] = json!(action);
            req["name"] = json!(name);
            req["commitOid"] = json!(commit.to_string());
            req["tagOid"] = json!(tag);
            req["message"] = json!(message);
            req
        }
        async fn tag_review(store: &RuntimeStore, mut req: Value) -> Value {
            let review = tags::handle(10, store, WorkspaceGitScopeTagReview, &req)
                .await
                .unwrap();
            req["expectedToken"] = review["reviewToken"].clone();
            req["confirmed"] = json!(true);
            req
        }
        let req = tag_request(
            &store,
            &tag_anchor,
            "create",
            "release/v1",
            inner_oid,
            None,
            None,
        )
        .await;
        let reviewed = tag_review(&store, req).await;
        assert!(
            tags::handle(11, &store, WorkspaceGitScopeTagApply, &reviewed)
                .await
                .is_err()
        );
        let made = tags::handle(10, &store, WorkspaceGitScopeTagApply, &reviewed)
            .await
            .unwrap();
        assert_eq!(made["createdTag"]["oid"], inner_oid.to_string());
        assert_eq!(made["createdTag"]["annotated"], false);
        assert!(
            tags::handle(10, &store, WorkspaceGitScopeTagApply, &reviewed)
                .await
                .is_err()
        );
        let duplicate =
            tag_request(&store, &tag_anchor, "create", "Release/V1", tip, None, None).await;
        assert!(
            tags::handle(10, &store, WorkspaceGitScopeTagReview, &duplicate)
                .await
                .is_err()
        );
        let prefix = tag_request(
            &store,
            &tag_anchor,
            "create",
            "release/v1/sub",
            tip,
            None,
            None,
        )
        .await;
        assert!(
            tags::handle(10, &store, WorkspaceGitScopeTagReview, &prefix)
                .await
                .is_err()
        );
        let outside = tag_request(
            &store,
            &tag_anchor,
            "create",
            "outside",
            outer_oid,
            None,
            None,
        )
        .await;
        assert!(
            tags::handle(10, &store, WorkspaceGitScopeTagReview, &outside)
                .await
                .is_err()
        );
        let mut cfg = inner.config().unwrap();
        cfg.set_str("user.name", "Tag Test").unwrap();
        cfg.set_str("user.email", "tag@example.invalid").unwrap();
        let req = tag_request(
            &store,
            &tag_anchor,
            "create",
            "release/v2",
            inner_oid,
            None,
            Some("Version two\nDetails"),
        )
        .await;
        let reviewed = tag_review(&store, req).await;
        let made = tags::handle(10, &store, WorkspaceGitScopeTagApply, &reviewed)
            .await
            .unwrap();
        let tag_oid = made["createdTag"]["oid"].as_str().unwrap().to_owned();
        assert_ne!(tag_oid, inner_oid.to_string());
        assert_eq!(made["createdTag"]["commitOid"], inner_oid.to_string());
        assert_eq!(made["createdTag"]["summary"], "Version two");
        let mut comparison = selection("tag", inner_oid, Some("release/v2"));
        comparison["targetTagOid"] = json!(tag_oid);
        let files = history::handle(10, &store, WorkspaceGitScopeRevisionFiles, &comparison)
            .await
            .unwrap();
        assert_eq!(files["targetTagOid"], tag_oid);
        assert_eq!(
            files["items"],
            json!([{"relativePath":"note.txt","status":"modified"}])
        );
        let mut patch_req = comparison.clone();
        patch_req["revisionToken"] = files["revisionToken"].clone();
        patch_req["relativePath"] = json!("note.txt");
        let patch = history::handle(10, &store, WorkspaceGitScopeRevisionPatch, &patch_req)
            .await
            .unwrap();
        assert!(patch["patch"].as_str().unwrap().contains("inner-working"));
        let req = tag_request(
            &store,
            &tag_anchor,
            "delete",
            "release/v2",
            inner_oid,
            Some(&tag_oid),
            None,
        )
        .await;
        let reviewed = tag_review(&store, req).await;
        // Same peeled commit but a changed tag object must invalidate previews and deletion.
        let object = inner.find_commit(inner_oid).unwrap();
        let sig = git2::Signature::now("Tag Test", "tag@example.invalid").unwrap();
        let changed = inner
            .tag(
                "release/v2",
                object.as_object(),
                &sig,
                "Changed annotation",
                true,
            )
            .unwrap();
        assert_ne!(changed.to_string(), tag_oid);
        assert!(
            history::handle(10, &store, WorkspaceGitScopeRevisionPatch, &patch_req)
                .await
                .is_err()
        );
        assert!(
            tags::handle(10, &store, WorkspaceGitScopeTagApply, &reviewed)
                .await
                .is_err()
        );
        let req = tag_request(
            &store,
            &tag_anchor,
            "delete",
            "release/v2",
            inner_oid,
            Some(&changed.to_string()),
            None,
        )
        .await;
        let reviewed = tag_review(&store, req).await;
        tags::handle(10, &store, WorkspaceGitScopeTagApply, &reviewed)
            .await
            .unwrap();
        let listed = tags::handle(10, &store, WorkspaceGitScopeTagList, &tag_anchor)
            .await
            .unwrap();
        assert_eq!(listed["items"].as_array().unwrap().len(), 1);
        assert_eq!(listed["items"][0]["name"], "release/v1");
        assert_eq!(inner.head().unwrap().target(), Some(tip));
        assert_eq!(
            std::fs::read(inner.path().join("index")).unwrap(),
            before_history_index
        );
        assert_eq!(
            std::fs::read(nested.join("note.txt")).unwrap(),
            b"later unstaged\n"
        );
        assert!(_outer.find_reference("refs/tags/release/v1").is_err());
        // Read only configured remote-tracking refs in the selected nested
        // repository; no network, no remote URL, and no outer repo fallback.
        inner
            .remote("origin", "https://example.invalid/nested.git")
            .unwrap();
        inner
            .reference("refs/remotes/origin/main", inner_oid, true, "fixture")
            .unwrap();
        inner
            .reference_symbolic(
                "refs/remotes/origin/HEAD",
                "refs/remotes/origin/main",
                true,
                "fixture",
            )
            .unwrap();
        let remote_request = json!({"workspaceId":"ws","gitRoot":"packages/inner",
            "expectedBranch":active,"expectedHeadOid":tip.to_string(),
            "scopeToken":page["scopeToken"]});
        let catalog = history::handle(10, &store, WorkspaceGitScopeRemoteStatus, &remote_request)
            .await
            .unwrap();
        assert_eq!(catalog["upstreamState"], "noUpstream");
        assert_eq!(catalog["remotes"], json!(["origin"]));
        assert_eq!(
            catalog["items"],
            json!([{"name":"origin/main","remote":"origin","branch":"main","oid":inner_oid.to_string()}])
        );
        assert!(!catalog.to_string().contains("example.invalid"));
        let mut cfg = inner.config().unwrap();
        cfg.set_str(&format!("branch.{active}.remote"), "origin")
            .unwrap();
        cfg.set_str(&format!("branch.{active}.merge"), "refs/heads/main")
            .unwrap();
        let catalog = history::handle(10, &store, WorkspaceGitScopeRemoteStatus, &remote_request)
            .await
            .unwrap();
        assert_eq!(catalog["upstreamState"], "tracking");
        assert_eq!(catalog["upstreamName"], "origin/main");
        assert_eq!(catalog["upstreamOid"], inner_oid.to_string());
        assert_eq!(catalog["ahead"], 1);
        assert_eq!(catalog["behind"], 0);
        assert!(
            history::handle(11, &store, WorkspaceGitScopeRemoteStatus, &remote_request)
                .await
                .is_err()
        );
        let remote_selection = selection("remote", inner_oid, Some("origin/main"));
        let compared = history::handle(
            10,
            &store,
            WorkspaceGitScopeRevisionFiles,
            &remote_selection,
        )
        .await
        .unwrap();
        assert_eq!(compared["baseCommit"], tip.to_string());
        assert_eq!(compared["targetCommit"], inner_oid.to_string());
        let mut remote_patch = remote_selection.clone();
        remote_patch["revisionToken"] = compared["revisionToken"].clone();
        remote_patch["relativePath"] = json!("note.txt");
        let result = history::handle(10, &store, WorkspaceGitScopeRevisionPatch, &remote_patch)
            .await
            .unwrap();
        let text = result["patch"].as_str().unwrap();
        assert!(text.contains("-inner-working") && text.contains("+inner-original"));
        assert!(
            history::handle(
                10,
                &store,
                WorkspaceGitScopeRevisionFiles,
                &selection("remote", inner_oid, Some("origin/HEAD"))
            )
            .await
            .is_err()
        );
        assert!(
            history::handle(
                10,
                &store,
                WorkspaceGitScopeRevisionFiles,
                &selection("remote", outer_oid, Some("origin/main"))
            )
            .await
            .is_err()
        );
        inner
            .reference("refs/remotes/origin/main", tip, true, "fixture advance")
            .unwrap();
        assert!(
            history::handle(10, &store, WorkspaceGitScopeRevisionPatch, &remote_patch)
                .await
                .is_err()
        );
        let catalog = history::handle(10, &store, WorkspaceGitScopeRemoteStatus, &remote_request)
            .await
            .unwrap();
        assert_eq!(catalog["ahead"], 0);
        assert_eq!(catalog["behind"], 0);
        let parent = inner.find_commit(inner_oid).unwrap();
        let divergent = inner
            .commit(
                None,
                &head.author(),
                &head.committer(),
                "Remote advance",
                &parent.tree().unwrap(),
                &[&parent],
            )
            .unwrap();
        inner
            .reference(
                "refs/remotes/origin/main",
                divergent,
                true,
                "fixture diverge",
            )
            .unwrap();
        let catalog = history::handle(10, &store, WorkspaceGitScopeRemoteStatus, &remote_request)
            .await
            .unwrap();
        assert_eq!(catalog["ahead"], 1);
        assert_eq!(catalog["behind"], 1);
        cfg.set_str(&format!("branch.{active}.merge"), "refs/heads/not-fetched")
            .unwrap();
        let catalog = history::handle(10, &store, WorkspaceGitScopeRemoteStatus, &remote_request)
            .await
            .unwrap();
        assert_eq!(catalog["upstreamState"], "missing");
        assert_eq!(catalog["upstreamName"], "origin/not-fetched");
        assert_eq!(catalog["ahead"], Value::Null);
        cfg.set_str(&format!("branch.{active}.remote"), ".")
            .unwrap();
        let catalog = history::handle(10, &store, WorkspaceGitScopeRemoteStatus, &remote_request)
            .await
            .unwrap();
        assert_eq!(catalog["upstreamState"], "unsupported");
        cfg.remove(&format!("branch.{active}.remote")).unwrap();
        cfg.remove(&format!("branch.{active}.merge")).unwrap();
        let mut file_request = history_request.clone();
        file_request["scopeToken"] = page["scopeToken"].clone();
        file_request["relativePath"] = json!("note.txt");
        let file_history = history::handle(10, &store, WorkspaceGitScopeFileHistory, &file_request)
            .await
            .unwrap();
        assert_eq!(file_history["items"].as_array().unwrap().len(), 2);
        assert_eq!(file_history["items"][0]["oid"], tip.to_string());
        assert_eq!(file_history["items"][0]["status"], "modified");
        assert_eq!(file_history["items"][1]["oid"], inner_oid.to_string());
        assert_eq!(file_history["items"][1]["status"], "added");
        let blame = history::handle(10, &store, WorkspaceGitScopeBlame, &file_request)
            .await
            .unwrap();
        assert_eq!(blame["version"], "head");
        assert_eq!(blame["totalLines"], 1);
        assert_eq!(blame["lines"][0]["line"], 1);
        assert_eq!(blame["lines"][0]["text"], "inner-working");
        assert_eq!(blame["lines"][0]["commitId"], tip.to_string());
        assert_eq!(blame["lines"][0]["author"], "Nested Test");
        assert!(
            history::handle(11, &store, WorkspaceGitScopeBlame, &file_request)
                .await
                .is_err()
        );
        let mut invalid_file = file_request.clone();
        invalid_file["relativePath"] = json!("../../note.txt");
        assert!(
            history::handle(10, &store, WorkspaceGitScopeFileHistory, &invalid_file)
                .await
                .is_err()
        );
        invalid_file["relativePath"] = json!("new.txt");
        assert!(
            history::handle(10, &store, WorkspaceGitScopeBlame, &invalid_file)
                .await
                .is_err()
        );
        assert_eq!(
            history::handle(10, &store, WorkspaceGitScopeFileHistory, &invalid_file)
                .await
                .unwrap()["items"],
            json!([])
        );
        invalid_file = file_request.clone();
        invalid_file["expectedHeadOid"] = json!(inner_oid.to_string());
        assert!(
            history::handle(10, &store, WorkspaceGitScopeBlame, &invalid_file)
                .await
                .is_err()
        );
        let files = history::handle(
            10,
            &store,
            WorkspaceGitScopeRevisionFiles,
            &commit_selection,
        )
        .await
        .unwrap();
        assert_eq!(files["baseCommit"], inner_oid.to_string());
        assert_eq!(
            files["items"],
            json!([{"relativePath":"note.txt","status":"modified"}])
        );
        let mut patch = commit_selection.clone();
        patch["revisionToken"] = files["revisionToken"].clone();
        patch["relativePath"] = json!("note.txt");
        let result = history::handle(10, &store, WorkspaceGitScopeRevisionPatch, &patch)
            .await
            .unwrap();
        assert!(result["patch"].as_str().unwrap().contains("+inner-working"));
        assert!(!result["patch"].as_str().unwrap().contains("later unstaged"));
        assert!(!result["patch"].as_str().unwrap().contains("outer"));
        assert!(
            history::handle(11, &store, WorkspaceGitScopeRevisionPatch, &patch)
                .await
                .is_err()
        );
        patch["relativePath"] = json!("../../note.txt");
        assert!(
            history::handle(10, &store, WorkspaceGitScopeRevisionPatch, &patch)
                .await
                .is_err()
        );
        let root_selection = selection("commit", inner_oid, None);
        let root_files =
            history::handle(10, &store, WorkspaceGitScopeRevisionFiles, &root_selection)
                .await
                .unwrap();
        assert_eq!(root_files["baseCommit"], Value::Null);
        assert_eq!(
            root_files["items"],
            json!([{"relativePath":"note.txt","status":"added"}])
        );
        let mut root_patch = root_selection;
        root_patch["revisionToken"] = root_files["revisionToken"].clone();
        root_patch["relativePath"] = json!("note.txt");
        let result = history::handle(10, &store, WorkspaceGitScopeRevisionPatch, &root_patch)
            .await
            .unwrap();
        assert!(
            result["patch"]
                .as_str()
                .unwrap()
                .contains("+inner-original")
        );
        let branch_selection = selection("branch", inner_oid, Some("topic/inner"));
        let compared = history::handle(
            10,
            &store,
            WorkspaceGitScopeRevisionFiles,
            &branch_selection,
        )
        .await
        .unwrap();
        assert_eq!(compared["baseCommit"], tip.to_string());
        assert_eq!(compared["targetCommit"], inner_oid.to_string());
        let mut branch_patch = branch_selection.clone();
        branch_patch["revisionToken"] = compared["revisionToken"].clone();
        branch_patch["relativePath"] = json!("note.txt");
        let result = history::handle(10, &store, WorkspaceGitScopeRevisionPatch, &branch_patch)
            .await
            .unwrap();
        let text = result["patch"].as_str().unwrap();
        assert!(text.contains("-inner-working") && text.contains("+inner-original"));
        assert!(
            history::handle(
                10,
                &store,
                WorkspaceGitScopeRevisionFiles,
                &selection("commit", outer_oid, None)
            )
            .await
            .is_err()
        );
        assert!(
            history::handle(
                10,
                &store,
                WorkspaceGitScopeRevisionFiles,
                &selection("branch", tip, Some("topic/inner"))
            )
            .await
            .is_err()
        );
        let mut stale = history_request.clone();
        stale["expectedHeadOid"] = json!(inner_oid.to_string());
        assert!(
            history::handle(10, &store, WorkspaceGitScopeHistory, &stale)
                .await
                .is_err()
        );
        assert_eq!(
            std::fs::read(inner.path().join("index")).unwrap(),
            before_history_index
        );
        assert_eq!(
            std::fs::read(nested.join("note.txt")).unwrap(),
            b"later unstaged\n"
        );
        let branch_request = |action: &str,
                              current: &str,
                              current_oid: Oid,
                              source: &str,
                              source_oid: Oid,
                              new_branch: Option<&str>| {
            json!({"workspaceId":"ws","gitRoot":"packages/inner","action":action,
                "expectedBranch":current,"expectedHeadOid":current_oid.to_string(),
                "sourceBranch":source,"sourceOid":source_oid.to_string(),"newBranch":new_branch})
        };
        async fn reviewed_branch(store: &RuntimeStore, mut payload: Value) -> Value {
            let review = branches::handle(10, store, WorkspaceGitScopeBranchReview, &payload)
                .await
                .unwrap();
            assert_eq!(review["applied"], false);
            payload["expectedToken"] = review["reviewToken"].clone();
            payload["confirmed"] = json!(true);
            branches::handle(10, store, WorkspaceGitScopeBranchApply, &payload)
                .await
                .unwrap()
        }
        let before_branch_index = std::fs::read(inner.path().join("index")).unwrap();
        let mut create = branch_request("create", &active, tip, &active, tip, Some("topic/new"));
        let review = branches::handle(10, &store, WorkspaceGitScopeBranchReview, &create)
            .await
            .unwrap();
        assert!(
            inner
                .find_branch("topic/new", git2::BranchType::Local)
                .is_err()
        );
        create["expectedToken"] = review["reviewToken"].clone();
        create["confirmed"] = json!(false);
        assert!(
            branches::handle(10, &store, WorkspaceGitScopeBranchApply, &create)
                .await
                .is_err()
        );
        create["confirmed"] = json!(true);
        assert!(
            branches::handle(11, &store, WorkspaceGitScopeBranchApply, &create)
                .await
                .is_err()
        );
        assert!(
            branches::handle(
                10,
                &store,
                WorkspaceGitScopeBranchApply,
                &json!({"workspaceId":"ws","gitRoot":"packages/inner","action":"create",
                "expectedBranch":active,"expectedHeadOid":tip.to_string(),
                "sourceBranch":active,"sourceOid":inner_oid.to_string(),
                "newBranch":"topic/new","expectedToken":review["reviewToken"],"confirmed":true})
            )
            .await
            .is_err()
        );
        assert_eq!(
            branches::handle(10, &store, WorkspaceGitScopeBranchApply, &create)
                .await
                .unwrap()["applied"],
            true
        );
        assert_eq!(
            reviewed_branch(
                &store,
                branch_request(
                    "rename",
                    &active,
                    tip,
                    "topic/new",
                    tip,
                    Some("topic/renamed")
                )
            )
            .await["applied"],
            true
        );
        assert!(
            inner
                .find_branch("topic/new", git2::BranchType::Local)
                .is_err()
        );
        assert_eq!(
            reviewed_branch(
                &store,
                branch_request("delete", &active, tip, "topic/renamed", tip, None)
            )
            .await["applied"],
            true
        );
        assert!(
            inner
                .find_branch("topic/renamed", git2::BranchType::Local)
                .is_err()
        );
        assert_eq!(
            std::fs::read(inner.path().join("index")).unwrap(),
            before_branch_index
        );
        assert_eq!(
            std::fs::read(nested.join("note.txt")).unwrap(),
            b"later unstaged\n"
        );
        assert!(
            branches::handle(
                10,
                &store,
                WorkspaceGitScopeBranchReview,
                &branch_request("delete", &active, tip, &active, tip, None)
            )
            .await
            .is_err()
        );
        let switch = branch_request("checkout", &active, tip, "topic/inner", inner_oid, None);
        assert!(
            branches::handle(10, &store, WorkspaceGitScopeBranchReview, &switch)
                .await
                .is_err()
        );
        std::fs::write(nested.join("note.txt"), "inner-working\n").unwrap();
        std::fs::remove_file(nested.join("new.txt")).unwrap();
        inner
            .branch("topic/unmerged", &inner.find_commit(tip).unwrap(), false)
            .unwrap();
        let switched = reviewed_branch(&store, switch).await;
        assert_eq!(switched["resultBranch"], "topic/inner");
        assert_eq!(inner.head().unwrap().target(), Some(inner_oid));
        assert_eq!(
            std::fs::read(nested.join("note.txt")).unwrap(),
            b"inner-original\n"
        );
        assert!(
            branches::handle(
                10,
                &store,
                WorkspaceGitScopeBranchReview,
                &branch_request(
                    "delete",
                    "topic/inner",
                    inner_oid,
                    "topic/unmerged",
                    tip,
                    None
                )
            )
            .await
            .is_err()
        );
        let switched_back = reviewed_branch(
            &store,
            branch_request("checkout", "topic/inner", inner_oid, &active, tip, None),
        )
        .await;
        assert_eq!(switched_back["resultHeadOid"], tip.to_string());
        assert_eq!(
            std::fs::read(nested.join("note.txt")).unwrap(),
            b"inner-working\n"
        );
        assert_eq!(_outer.head().unwrap().target().unwrap(), outer_head);
        assert_eq!(
            std::fs::read(_outer.path().join("index")).unwrap(),
            outer_index
        );
        assert_eq!(
            std::fs::read(workspace.join("note.txt")).unwrap(),
            b"outer-changed\n"
        );
        let parent = store.find_workspace("ws").await.unwrap().unwrap();
        store
            .upsert_workspace(Workspace {
                id: "child".into(),
                instance_id: "child-instance".into(),
                path: nested.to_string_lossy().into_owned(),
                ..parent
            })
            .await
            .unwrap();
        assert!(
            handle(&store, WorkspaceGitScopeStatus, &request)
                .await
                .is_err()
        );
    }
}
