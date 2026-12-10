//! Resolve an explicitly selected independent nested Git worktree without
//! following directory symlinks or treating an ordinary folder as a repo.
use super::*;

/// Hold both directory capabilities through the Git operation. The
/// path-based Git API is revalidated before returning any results.
pub struct WorkspaceNestedGitRoot {
    root: WorkspaceFileRoot,
    git: Dir,
    linked: Option<LinkedMetadata>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkspaceNestedGitKind {
    Independent,
    LinkedWorktree,
    Submodule,
}

struct LinkedMetadata {
    kind: WorkspaceNestedGitKind,
    git_path: PathBuf,
    common_path: PathBuf,
    owner_path: PathBuf,
    common: Dir,
    owner: Dir,
    pointers: Vec<(Handle, String)>,
}

impl WorkspaceNestedGitRoot {
    pub fn canonical_path(&self) -> &Path {
        self.root.canonical_path()
    }

    pub fn kind(&self) -> WorkspaceNestedGitKind {
        self.linked
            .as_ref()
            .map_or(WorkspaceNestedGitKind::Independent, |m| m.kind)
    }
    pub fn git_path(&self) -> PathBuf {
        self.linked.as_ref().map_or_else(
            || self.canonical_path().join(".git"),
            |m| m.git_path.clone(),
        )
    }
    pub fn common_path(&self) -> PathBuf {
        self.linked.as_ref().map_or_else(
            || self.canonical_path().join(".git"),
            |m| m.common_path.clone(),
        )
    }
    pub fn metadata_owner_path(&self) -> &Path {
        self.linked
            .as_ref()
            .map_or(self.canonical_path(), |m| m.owner_path.as_path())
    }

    pub fn identity_fingerprint(&self) -> Result<u64, WorkspaceFileError> {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        for dir in [&self.root.directory, &self.git] {
            Handle::from_file(
                dir.try_clone()
                    .map_err(|e| WorkspaceFileError::from_io(e, "Git scope"))?
                    .into_std_file(),
            )
            .map_err(|e| WorkspaceFileError::from_io(e, "Git scope"))?
            .hash(&mut hasher);
        }
        if let Some(linked) = &self.linked {
            linked.git_path.hash(&mut hasher);
            linked.common_path.hash(&mut hasher);
            linked.owner_path.hash(&mut hasher);
            for dir in [&linked.common, &linked.owner] {
                Handle::from_file(
                    dir.try_clone()
                        .map_err(|e| WorkspaceFileError::from_io(e, "Git scope"))?
                        .into_std_file(),
                )
                .map_err(|e| WorkspaceFileError::from_io(e, "Git scope"))?
                .hash(&mut hasher);
            }
            linked.pointers.hash(&mut hasher);
        }
        Ok(hasher.finish())
    }

    /// Validate an index path, including deleted paths, without crossing
    /// symlinks, special files or another nested Git repository.
    pub fn validate_regular_path(&self, path: &str) -> Result<bool, WorkspaceFileError> {
        let invalid = || {
            WorkspaceFileError::new(
                WorkspaceFileErrorKind::InvalidPath,
                "Invalid scoped Git file",
            )
        };
        if path.is_empty()
            || path.len() > 4096
            || path.split('/').any(|part| {
                part.len() > 255
                    || matches!(part, "" | "." | "..")
                    || !mobile_workspace_leaf_name_is_safe(std::ffi::OsStr::new(part))
                    || is_protected_workspace_path(Path::new(part))
            })
        {
            return Err(invalid());
        }
        let parts = path.split('/').collect::<Vec<_>>();
        let mut current = self
            .root
            .directory
            .try_clone()
            .map_err(|e| WorkspaceFileError::from_io(e, path))?;
        for (i, component) in parts.iter().enumerate() {
            let metadata = match current.symlink_metadata(component) {
                Ok(metadata) => metadata,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
                Err(error) => return Err(WorkspaceFileError::from_io(error, path)),
            };
            if metadata.file_type().is_symlink() {
                return Err(invalid());
            }
            if i + 1 == parts.len() {
                if !metadata.is_file() {
                    return Err(invalid());
                }
                return Ok(true);
            }
            if !metadata.is_dir() {
                return Err(invalid());
            }
            current = current
                .open_dir_nofollow(component)
                .map_err(|e| WorkspaceFileError::from_io(e, path))?;
            match current.symlink_metadata(".git") {
                Ok(_) => return Err(invalid()),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(WorkspaceFileError::from_io(error, path)),
            }
        }
        Err(invalid())
    }

    pub fn review_regular_source(
        &self,
        path: &str,
    ) -> Result<RegularRenameReview, WorkspaceFileError> {
        super::review_regular_copy_source(&self.root, path)
    }

    pub fn same_identity(&self, other: &Self) -> Result<bool, WorkspaceFileError> {
        fn identity(dir: &Dir) -> Result<Handle, WorkspaceFileError> {
            Handle::from_file(
                dir.try_clone()
                    .map_err(|e| WorkspaceFileError::from_io(e, "Git scope"))?
                    .into_std_file(),
            )
            .map_err(|e| WorkspaceFileError::from_io(e, "Git scope"))
        }
        let metadata_matches = match (&self.linked, &other.linked) {
            (None, None) => true,
            (Some(a), Some(b)) => {
                a.kind == b.kind
                    && a.git_path == b.git_path
                    && a.common_path == b.common_path
                    && a.owner_path == b.owner_path
                    && identity(&a.common)? == identity(&b.common)?
                    && identity(&a.owner)? == identity(&b.owner)?
                    && a.pointers == b.pointers
            }
            _ => false,
        };
        Ok(metadata_matches
            && self.canonical_path() == other.canonical_path()
            && identity(&self.root.directory)? == identity(&other.root.directory)?
            && identity(&self.git)? == identity(&other.git)?)
    }
}

pub fn open_workspace_nested_git_root(
    root: &WorkspaceFileRoot,
    relative: &str,
) -> Result<WorkspaceNestedGitRoot, WorkspaceFileError> {
    let invalid = || {
        WorkspaceFileError::new(
            WorkspaceFileErrorKind::InvalidPath,
            "Invalid nested Git root",
        )
    };
    if relative.is_empty()
        || relative.len() > 4096
        || relative.split('/').any(|part| {
            part.len() > 255
                || matches!(part, "" | "." | "..")
                || !mobile_workspace_leaf_name_is_safe(std::ffi::OsStr::new(part))
                || is_protected_workspace_path(Path::new(part))
                || part.contains('\u{fffd}')
        })
    {
        return Err(invalid());
    }
    let mut current = root
        .directory
        .try_clone()
        .map_err(|e| WorkspaceFileError::from_io(e, relative))?;
    for component in relative.split('/') {
        reject_workspace_symlink(&current, std::ffi::OsStr::new(component), relative)?;
        current = current
            .open_dir_nofollow(component)
            .map_err(|e| WorkspaceFileError::from_io(e, relative))?;
    }
    // Linked worktree/submodule .git files are deliberately not supported by
    // this first read-only scope. Never follow their gitdir to another root.
    reject_workspace_symlink(&current, std::ffi::OsStr::new(".git"), relative)?;
    let git = current
        .open_dir_nofollow(".git")
        .map_err(|e| WorkspaceFileError::from_io(e, relative))?;
    let canonical = root.canonical_path.join(relative);
    let resolved =
        dunce::canonicalize(&canonical).map_err(|e| WorkspaceFileError::from_io(e, relative))?;
    if resolved != canonical {
        return Err(invalid());
    }
    let identity = |dir: &Dir| -> Result<Handle, WorkspaceFileError> {
        Handle::from_file(
            dir.try_clone()
                .map_err(|e| WorkspaceFileError::from_io(e, relative))?
                .into_std_file(),
        )
        .map_err(|e| WorkspaceFileError::from_io(e, relative))
    };
    if identity(&root.directory)?
        != Handle::from_path(root.canonical_path())
            .map_err(|e| WorkspaceFileError::from_io(e, relative))?
        || identity(&current)?
            != Handle::from_path(&resolved).map_err(|e| WorkspaceFileError::from_io(e, relative))?
        || identity(&git)?
            != Handle::from_path(resolved.join(".git"))
                .map_err(|e| WorkspaceFileError::from_io(e, relative))?
    {
        return Err(invalid());
    }
    Ok(WorkspaceNestedGitRoot {
        root: WorkspaceFileRoot {
            directory: current,
            canonical_path: resolved,
        },
        git,
        linked: None,
    })
}

fn invalid_link() -> WorkspaceFileError {
    WorkspaceFileError::new(
        WorkspaceFileErrorKind::InvalidPath,
        "Nested Git metadata is not a verified worktree or submodule inside this workspace",
    )
}

fn identity(dir: &Dir) -> Result<Handle, WorkspaceFileError> {
    Handle::from_file(dir.try_clone().map_err(|_| invalid_link())?.into_std_file())
        .map_err(|_| invalid_link())
}

// Normalize syntactic parent components without following filesystem links.
// The subsequent handle walk rejects any redirected component.
fn pointer_path(base: &Path, value: &str) -> Result<PathBuf, WorkspaceFileError> {
    let value = value.trim_end_matches(['\r', '\n']);
    if value.is_empty() || value.len() > 4096 || value.chars().any(char::is_control) {
        return Err(invalid_link());
    }
    let input = base.join(value);
    if !input.is_absolute() {
        return Err(invalid_link());
    }
    let mut result = PathBuf::new();
    for part in input.components() {
        match part {
            Component::ParentDir => {
                if !result.pop() {
                    return Err(invalid_link());
                }
            }
            Component::CurDir => {}
            _ => result.push(part.as_os_str()),
        }
    }
    if dunce::canonicalize(&input).ok().as_ref() != Some(&result) {
        return Err(invalid_link());
    }
    Ok(result)
}

fn open_inside(root: &WorkspaceFileRoot, path: &Path) -> Result<Dir, WorkspaceFileError> {
    let relative = path
        .strip_prefix(root.canonical_path())
        .map_err(|_| invalid_link())?;
    let mut dir = root.directory.try_clone().map_err(|_| invalid_link())?;
    for part in relative.components() {
        let Component::Normal(name) = part else {
            return Err(invalid_link());
        };
        reject_workspace_symlink(&dir, name, "Git metadata")?;
        dir = dir.open_dir_nofollow(name).map_err(|_| invalid_link())?;
    }
    if dunce::canonicalize(path).ok().as_deref() != Some(path)
        || identity(&dir)? != Handle::from_path(path).map_err(|_| invalid_link())?
    {
        return Err(invalid_link());
    }
    Ok(dir)
}

fn read_pointer(
    dir: &Dir,
    name: &str,
    path: &Path,
) -> Result<(Handle, String), WorkspaceFileError> {
    reject_workspace_symlink(dir, std::ffi::OsStr::new(name), "Git pointer")?;
    let metadata = dir.symlink_metadata(name).map_err(|_| invalid_link())?;
    if !metadata.is_file() || metadata.len() > 8192 {
        return Err(invalid_link());
    }
    let mut opts = OpenOptions::new();
    opts.read(true).follow(FollowSymlinks::No);
    let mut file = dir
        .open_with(name, &opts)
        .map_err(|_| invalid_link())?
        .into_std();
    let mut value = String::new();
    (&mut file)
        .take(8193)
        .read_to_string(&mut value)
        .map_err(|_| invalid_link())?;
    if value.len() > 8192 {
        return Err(invalid_link());
    }
    let handle = Handle::from_file(file).map_err(|_| invalid_link())?;
    if dunce::canonicalize(path).ok().as_deref() != Some(path)
        || handle != Handle::from_path(path).map_err(|_| invalid_link())?
    {
        return Err(invalid_link());
    }
    Ok((handle, value))
}

/// Resolve conventional .git pointers for read-only inspection. This is
/// deliberately separate from open_workspace_nested_git_root, which remains
/// the only resolver for mutation routes.
pub fn open_workspace_nested_git_inspection_root(
    root: &WorkspaceFileRoot,
    relative: &str,
) -> Result<WorkspaceNestedGitRoot, WorkspaceFileError> {
    if let Ok(independent) = open_workspace_nested_git_root(root, relative) {
        return Ok(independent);
    }
    if relative.is_empty()
        || relative.len() > 4096
        || relative.split('/').any(|part| {
            part.len() > 255
                || matches!(part, "" | "." | "..")
                || !mobile_workspace_leaf_name_is_safe(std::ffi::OsStr::new(part))
                || is_protected_workspace_path(Path::new(part))
                || part.contains('\u{fffd}')
        })
    {
        return Err(invalid_link());
    }
    let path = root.canonical_path().join(relative);
    let current = open_inside(root, &path)?;
    let marker = read_pointer(&current, ".git", &path.join(".git"))?;
    let raw = marker.1.strip_prefix("gitdir: ").ok_or_else(invalid_link)?;
    let git_path = pointer_path(&path, raw)?;
    let git = open_inside(root, &git_path)?;
    let relative_git = git_path
        .strip_prefix(root.canonical_path())
        .map_err(|_| invalid_link())?;
    let components = relative_git.components().collect::<Vec<_>>();
    let n = components
        .iter()
        .position(|part| part.as_os_str() == ".git")
        .ok_or_else(invalid_link)?;
    if components[..n]
        .iter()
        .any(|part| is_protected_workspace_path(Path::new(part.as_os_str())))
    {
        return Err(invalid_link());
    }
    let mut owner_path = root.canonical_path().to_owned();
    for part in &components[..n] {
        owner_path.push(part.as_os_str());
    }
    let owner = open_inside(root, &owner_path)?;
    let owner_git = owner_path.join(".git");
    let mut pointers = vec![marker];
    let (kind, common_path) = match components.get(n + 1).map(|part| part.as_os_str().to_str()) {
        Some(Some("worktrees")) if components.len() == n + 3 => {
            let common = read_pointer(&git, "commondir", &git_path.join("commondir"))?;
            let common_path = pointer_path(&git_path, &common.1)?;
            if common_path != owner_git {
                return Err(invalid_link());
            }
            let backlink = read_pointer(&git, "gitdir", &git_path.join("gitdir"))?;
            if pointer_path(&git_path, &backlink.1)? != path.join(".git") {
                return Err(invalid_link());
            }
            pointers.extend([common, backlink]);
            (WorkspaceNestedGitKind::LinkedWorktree, common_path)
        }
        Some(Some("modules"))
            if components.len() >= n + 3
                && path.starts_with(&owner_path)
                && path != owner_path
                && components[n + 2..].iter().all(|part| {
                    part.as_os_str() != "modules"
                        && !is_protected_workspace_path(Path::new(part.as_os_str()))
                }) =>
        {
            // The Host verifies the owner's tracked gitlink and .gitmodules
            // mapping before it opens this repository.
            (WorkspaceNestedGitKind::Submodule, git_path.clone())
        }
        _ => return Err(invalid_link()),
    };
    if owner_path == path || owner_path.starts_with(&path) {
        return Err(invalid_link());
    }
    let common = open_inside(root, &common_path)?;
    Ok(WorkspaceNestedGitRoot {
        root: WorkspaceFileRoot {
            directory: current,
            canonical_path: path,
        },
        git,
        linked: Some(LinkedMetadata {
            kind,
            git_path,
            common_path,
            owner_path,
            common,
            owner,
            pointers,
        }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_explicit_independent_nested_git_directory_is_resolved() {
        let temp = tempfile::tempdir().unwrap();
        fs::create_dir_all(temp.path().join("nested/repo/.git")).unwrap();
        fs::create_dir_all(temp.path().join("plain")).unwrap();
        fs::create_dir_all(temp.path().join("linked")).unwrap();
        fs::write(
            temp.path().join("linked/.git"),
            "gitdir: ../nested/repo/.git",
        )
        .unwrap();
        let root = open_workspace_file_root(&temp.path().to_string_lossy()).unwrap();
        let nested = open_workspace_nested_git_root(&root, "nested/repo").unwrap();
        assert_eq!(
            nested.canonical_path(),
            root.canonical_path().join("nested").join("repo")
        );
        for path in [
            "",
            "plain",
            "nested",
            "linked",
            "../nested/repo",
            "nested/../linked",
            ".git",
            "nested//repo",
            "nested/repo/.git",
        ] {
            assert!(
                open_workspace_nested_git_root(&root, path).is_err(),
                "{path}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn symlink_targets_are_not_nested_roots() {
        let temp = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        fs::create_dir(outside.path().join(".git")).unwrap();
        std::os::unix::fs::symlink(outside.path(), temp.path().join("link")).unwrap();
        let root = open_workspace_file_root(&temp.path().to_string_lossy()).unwrap();
        assert!(open_workspace_nested_git_root(&root, "link").is_err());
    }
}
