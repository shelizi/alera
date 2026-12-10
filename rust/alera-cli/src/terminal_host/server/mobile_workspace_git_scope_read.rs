//! Read-only linked worktree/submodule verification. Never used by mutations.
use super::*;
use alera_core::workspace_files::WorkspaceNestedGitKind;

fn unavailable() -> HostError {
    HostError::state("Linked Git metadata cannot be verified in this workspace.")
}

fn checked_file(path: &Path) -> HostResult<()> {
    let meta = std::fs::symlink_metadata(path).map_err(|_| unavailable())?;
    if !meta.is_file()
        || meta.file_type().is_symlink()
        || dunce::canonicalize(path).ok().as_deref() != Some(path)
    {
        return Err(unavailable());
    }
    Ok(())
}

fn absent(path: &Path) -> HostResult<()> {
    match std::fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        _ => Err(unavailable()),
    }
}

fn metadata(git: &Path, common: &Path, linked: bool) -> HostResult<()> {
    for dir in [git, common] {
        if dunce::canonicalize(dir).ok().as_deref() != Some(dir) {
            return Err(unavailable());
        }
        for name in [
            "HEAD",
            "config",
            "config.worktree",
            "index",
            "packed-refs",
            "shallow",
            "refs",
            "logs",
            "objects",
        ] {
            branches::metadata_path(dir, name)?;
        }
        for name in ["objects/info/alternates", "objects/info/http-alternates"] {
            absent(&dir.join(name))?;
        }
        // A linked administrative directory must not override the common
        // object store or ref namespace. The selected HEAD and index are local.
        if linked && dir == git {
            absent(&dir.join("objects"))?;
            absent(&dir.join("config"))?;
            absent(&dir.join("packed-refs"))?;
        }
    }
    if !linked {
        absent(&git.join("commondir"))?;
    }
    absent(&common.join("commondir"))?;
    let mut count = 0;
    for name in ["refs", "objects/info", "objects/pack"] {
        sync::check_namespace(common, name, &mut count)?;
    }
    for (i, entry) in std::fs::read_dir(common.join("objects"))
        .map_err(|_| unavailable())?
        .enumerate()
    {
        if i >= 1024 {
            return Err(unavailable());
        }
        let entry = entry.map_err(|_| unavailable())?;
        let name = entry.file_name().into_string().map_err(|_| unavailable())?;
        branches::metadata_path(common, &format!("objects/{name}"))?;
    }
    checked_file(&git.join("HEAD"))?;
    Ok(())
}

pub(super) struct Inspection {
    pub(super) repo: Repository,
    pub(super) info: Value,
}

pub(super) fn open(
    root: &WorkspaceNestedGitRoot,
    workspace: &WorkspaceFileRoot,
    roots: &[String],
) -> HostResult<Inspection> {
    if root.kind() == WorkspaceNestedGitKind::Independent {
        return Ok(Inspection {
            repo: verify_repository(root)?,
            info: json!({"rootKind":"independent","metadataOwner":null,"gitlinkOid":null}),
        });
    }
    let owner_path = root.metadata_owner_path();
    let owner_relative = owner_path
        .strip_prefix(workspace.canonical_path())
        .map_err(|_| unavailable())?;
    let owner_relative = owner_relative
        .to_str()
        .ok_or_else(unavailable)?
        .replace('\\', "/");
    if !owner_relative.is_empty() {
        if !portable_path(&owner_relative) {
            return Err(unavailable());
        }
        mobile_workspace_directory_relocate::check_registered_boundaries(
            workspace,
            roots,
            &owner_relative,
            "",
        )?;
    }
    let owner_git = owner_path.join(".git");
    metadata(&owner_git, &owner_git, false)?;
    let owner = open_mobile_git_repository(owner_path)?;
    if owner.is_bare()
        || owner.is_worktree()
        || dunce::canonicalize(owner.path()).ok().as_ref() != Some(&owner_git)
        || dunce::canonicalize(owner.commondir()).ok().as_ref() != Some(&owner_git)
    {
        return Err(unavailable());
    }
    let git = root.git_path();
    let common = root.common_path();
    let mut gitlink = None;
    let linked = root.kind() == WorkspaceNestedGitKind::LinkedWorktree;
    let kind = if linked {
        let id = git
            .file_name()
            .and_then(|part| part.to_str())
            .ok_or_else(unavailable)?;
        if !portable_path(id) || id.contains('/') {
            return Err(unavailable());
        }
        let registered = owner.find_worktree(id).map_err(|_| unavailable())?;
        if dunce::canonicalize(registered.path()).ok().as_deref() != Some(root.canonical_path()) {
            return Err(unavailable());
        }
        "linkedWorktree"
    } else {
        let relative = root
            .canonical_path()
            .strip_prefix(owner_path)
            .map_err(|_| unavailable())?;
        let normalized = relative
            .to_str()
            .ok_or_else(unavailable)?
            .replace('\\', "/");
        if !portable_path(&normalized) {
            return Err(unavailable());
        }
        checked_file(&owner_path.join(".gitmodules"))?;
        let mut index = owner.index().map_err(|_| unavailable())?;
        index.read(true).map_err(|_| unavailable())?;
        let entry = index
            .get_path(Path::new(&normalized), 0)
            .filter(|entry| entry.mode == 0o160000)
            .ok_or_else(unavailable)?;
        if (1..=3).any(|stage| index.get_path(Path::new(&normalized), stage).is_some()) {
            return Err(unavailable());
        }
        let modules = owner.submodules().map_err(|_| unavailable())?;
        if modules.len() > 512 {
            return Err(unavailable());
        }
        let mut matches = modules.iter().filter(|module| module.path() == relative);
        let module = matches.next().ok_or_else(unavailable)?;
        if matches.next().is_some() {
            return Err(unavailable());
        }
        let name = module.name().map_err(|_| unavailable())?;
        if !portable_path(name) || owner_git.join("modules").join(name) != git {
            return Err(unavailable());
        }
        gitlink = Some(entry.id.to_string());
        "submodule"
    };
    metadata(&git, &common, linked)?;
    let repo = open_mobile_git_repository(root.canonical_path())?;
    if repo.is_bare()
        || repo.is_worktree() != linked
        || dunce::canonicalize(repo.path()).ok().as_ref() != Some(&git)
        || dunce::canonicalize(repo.commondir()).ok().as_ref() != Some(&common)
    {
        return Err(unavailable());
    }
    // Avoid returning paths or repository config values to the client.
    Ok(Inspection {
        repo,
        info: json!({"rootKind":kind,"metadataOwner":owner_relative,"gitlinkOid":gitlink}),
    })
}

pub(super) fn observed_head(
    root: &WorkspaceNestedGitRoot,
    repo: &Repository,
) -> HostResult<(Option<String>, Oid)> {
    if root.kind() == WorkspaceNestedGitKind::Independent {
        return history::observed_head(root, repo);
    }
    let head = repo.head().map_err(|_| unavailable())?;
    let branch = if head.is_branch() {
        let name = head.shorthand().map_err(|_| unavailable())?.to_owned();
        branches::metadata_branch(&root.common_path(), &name)?;
        Some(name)
    } else if repo.head_detached().map_err(|_| unavailable())? {
        None
    } else {
        return Err(unavailable());
    };
    Ok((
        branch,
        head.peel_to_commit().map_err(|_| unavailable())?.id(),
    ))
}

pub(super) fn token(
    workspace: &Workspace,
    root: &WorkspaceNestedGitRoot,
    relative: &str,
    inspection: &Inspection,
) -> HostResult<String> {
    let (branch, head) = observed_head(root, &inspection.repo)?;
    write::token(
        0,
        workspace,
        root,
        relative,
        "linkedInspection",
        &json!([inspection.info, branch, head.to_string()]),
    )
}
