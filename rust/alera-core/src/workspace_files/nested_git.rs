//! Resolve an explicitly selected independent nested Git worktree without
//! following directory symlinks or treating an ordinary folder as a repo.
use super::*;

/// Hold both directory capabilities through the Git operation. The
/// path-based Git API is revalidated before returning any results.
pub struct WorkspaceNestedGitRoot {
    root: WorkspaceFileRoot,
    git: Dir,
}

impl WorkspaceNestedGitRoot {
    pub fn canonical_path(&self) -> &Path {
        self.root.canonical_path()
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
        Ok(self.canonical_path() == other.canonical_path()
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
