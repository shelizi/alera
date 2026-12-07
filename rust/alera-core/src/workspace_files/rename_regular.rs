//! Rename regular files without decoding or transferring their contents.
use super::*;
use std::time::SystemTime;

pub const MAX_REMOTE_REGULAR_RENAME_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegularRenameReview {
    pub destination: String,
    pub sha256: String,
    pub size_bytes: u64,
    pub modified: Option<SystemTime>,
    pub created: Option<SystemTime>,
}

fn conflict(message: &str) -> WorkspaceFileError {
    WorkspaceFileError::new(WorkspaceFileErrorKind::Conflict, message)
}

fn invalid(message: &str) -> WorkspaceFileError {
    WorkspaceFileError::new(WorkspaceFileErrorKind::InvalidPath, message)
}

fn rename_paths(root: &WorkspaceFileRoot, path: &str, new_name: &str)
    -> Result<(Dir, String, String), WorkspaceFileError>
{
    let valid = |part: &str| {
        !part.is_empty() && !matches!(part, "." | "..")
            && mobile_workspace_leaf_name_is_safe(std::ffi::OsStr::new(part))
            && !is_protected_workspace_path(Path::new(part))
    };
    if path.len() > 4096 || new_name.len() > 255
        || !path.split('/').all(valid) || !valid(new_name) {
        return Err(invalid("Invalid regular file rename path"));
    }
    let mut parts = path.split('/').collect::<Vec<_>>();
    let old_name = parts.pop().ok_or_else(|| invalid("Missing source filename"))?;
    if old_name.eq_ignore_ascii_case(new_name) {
        return Err(conflict("Choose a different filename (case-only renames are not supported)"));
    }
    let mut parent = root.directory.try_clone()
        .map_err(|error| WorkspaceFileError::from_io(error, path))?;
    for part in &parts {
        reject_workspace_symlink(&parent, std::ffi::OsStr::new(part), path)?;
        parent = parent.open_dir_nofollow(part)
            .map_err(|error| WorkspaceFileError::from_io(error, path))?;
    }
    let source_metadata = parent.symlink_metadata(old_name)
        .map_err(|error| WorkspaceFileError::from_io(error, path))?;
    if !source_metadata.is_file() || source_metadata.file_type().is_symlink() {
        return Err(invalid("Only ordinary files can be renamed"));
    }
    parts.push(new_name);
    Ok((parent, old_name.to_owned(), parts.join("/")))
}

fn check_free(parent: &Dir, new_name: &str) -> Result<(), WorkspaceFileError> {
    match parent.symlink_metadata(new_name) {
        Ok(_) => Err(conflict("Rename destination already exists; no file was replaced")),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(WorkspaceFileError::from_io(error, new_name)),
    }
}

fn fingerprint(file: &mut fs::File, path: &str, destination: &str)
    -> Result<RegularRenameReview, WorkspaceFileError>
{
    let before = file.metadata().map_err(|error| WorkspaceFileError::from_io(error, path))?;
    if !before.is_file() || before.permissions().readonly() || before.len() > MAX_REMOTE_REGULAR_RENAME_BYTES {
        return Err(WorkspaceFileError::new(WorkspaceFileErrorKind::Unsupported,
            "Only writable ordinary files up to 64 MiB can be renamed"));
    }
    file.seek(SeekFrom::Start(0)).map_err(|error| WorkspaceFileError::from_io(error, path))?;
    let mut digest = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let count = file.read(&mut buffer).map_err(|error| WorkspaceFileError::from_io(error, path))?;
        if count == 0 { break; }
        total += count as u64;
        if total > MAX_REMOTE_REGULAR_RENAME_BYTES { return Err(conflict("Source size changed")); }
        digest.update(&buffer[..count]);
    }
    let after = file.metadata().map_err(|error| WorkspaceFileError::from_io(error, path))?;
    if total != before.len() || total != after.len()
        || before.modified().ok() != after.modified().ok()
        || before.created().ok() != after.created().ok() {
        return Err(conflict("Source file changed during review"));
    }
    Ok(RegularRenameReview {
        destination: destination.to_owned(),
        sha256: hex::encode(digest.finalize()),
        size_bytes: total,
        modified: after.modified().ok(),
        created: after.created().ok(),
    })
}

fn identity(file: &fs::File, path: &str) -> Result<Handle, WorkspaceFileError> {
    Handle::from_file(file.try_clone().map_err(|error| WorkspaceFileError::from_io(error, path))?)
        .map_err(|error| WorkspaceFileError::from_io(error, path))
}

pub fn review_regular_file_rename(root: &WorkspaceFileRoot, path: &str, new_name: &str)
    -> Result<RegularRenameReview, WorkspaceFileError>
{
    let (parent, _, destination) = rename_paths(root, path, new_name)?;
    check_free(&parent, new_name)?;
    let (mut source, _) = open_workspace_file_without_symlinks(root, path)?;
    fingerprint(&mut source, path, &destination)
}

pub fn rename_regular_file_from_root(root: &WorkspaceFileRoot, path: &str, new_name: &str, expected: &RegularRenameReview)
    -> Result<String, WorkspaceFileError>
{
    let (parent, old_name, destination) = rename_paths(root, path, new_name)?;
    check_free(&parent, new_name)?;
    let (mut source, _) = open_workspace_file_without_symlinks(root, path)?;
    let original = identity(&source, path)?;
    if fingerprint(&mut source, path, &destination)? != *expected {
        return Err(conflict("Source file changed; review rename again"));
    }
    parent.hard_link(&old_name, &parent, new_name).map_err(|error| {
        if error.kind() == std::io::ErrorKind::AlreadyExists {
            conflict("Rename destination already exists; no file was replaced")
        } else { WorkspaceFileError::from_io(error, path) }
    })?;
    let result = (|| {
        let (mut current, _) = open_workspace_file_without_symlinks(root, path)?;
        let (mut linked, _) = open_workspace_file_without_symlinks(root, &destination)?;
        for file in [&current, &linked] {
            if identity(file, path)? != original {
                return Err(conflict("File identity changed during rename"));
            }
        }
        if fingerprint(&mut current, path, &destination)? != *expected
            || fingerprint(&mut linked, path, &destination)? != *expected {
            return Err(conflict("File content changed during rename"));
        }
        drop(current);
        drop(linked);
        drop(source);
        parent.remove_file(&old_name).map_err(|error| WorkspaceFileError::from_io(error, path))?;
        Ok(destination.clone())
    })();
    if result.is_err() {
        let get_identity = |name: &str| open_workspace_file_without_symlinks(root, name)
            .ok().and_then(|(file, _)| Handle::from_file(file).ok());
        if get_identity(path).as_ref() == Some(&original)
            && get_identity(&destination).as_ref() == Some(&original) {
            let _ = parent.remove_file(new_name);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binary_rename_preserves_identity_bytes_and_rejects_collision() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("assets")).unwrap();
        let src = dir.path().join("assets/original.bin");
        let dst = dir.path().join("assets/new.bin");
        let bytes = [0, 255, 13, 10, 128];
        fs::write(&src, bytes).unwrap();
        let root = open_workspace_file_root(&dir.path().to_string_lossy()).unwrap();
        let original = Handle::from_path(&src).unwrap();
        let review = review_regular_file_rename(&root, "assets/original.bin", "new.bin").unwrap();
        fs::write(&dst, b"keep").unwrap();
        assert!(rename_regular_file_from_root(&root, "assets/original.bin", "new.bin", &review).is_err());
        assert_eq!(fs::read(&dst).unwrap(), b"keep");
        assert_eq!(fs::read(&src).unwrap(), bytes);
        fs::remove_file(&dst).unwrap();
        assert_eq!(rename_regular_file_from_root(&root, "assets/original.bin", "new.bin", &review).unwrap(), "assets/new.bin");
        assert!(!src.exists());
        assert_eq!(fs::read(&dst).unwrap(), bytes);
        assert_eq!(Handle::from_path(&dst).unwrap(), original);
    }

    #[test]
    fn rename_refuses_changed_source_and_unsafe_or_oversize_paths() {
        let dir = tempfile::tempdir().unwrap();
        let root = open_workspace_file_root(&dir.path().to_string_lossy()).unwrap();
        fs::write(dir.path().join("a.bin"), [0, 1]).unwrap();
        let review = review_regular_file_rename(&root, "a.bin", "b.bin").unwrap();
        fs::write(dir.path().join("a.bin"), [0, 2]).unwrap();
        assert!(rename_regular_file_from_root(&root, "a.bin", "b.bin", &review).is_err());
        assert!(!dir.path().join("b.bin").exists());
        for path in ["../a.bin", "./a.bin", ".git/config", "a//b", "C:a", "a\\b"] {
            assert!(review_regular_file_rename(&root, path, "b.bin").is_err());
        }
        for name in ["../b", ".git", "CON.txt", "A.BIN", "b:stream"] {
            assert!(review_regular_file_rename(&root, "a.bin", name).is_err());
        }
        fs::File::create(dir.path().join("large.bin")).unwrap().set_len(MAX_REMOTE_REGULAR_RENAME_BYTES + 1).unwrap();
        assert!(review_regular_file_rename(&root, "large.bin", "b.bin").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn rename_refuses_symlinks_and_directories() {
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("outside.bin"), b"outside").unwrap();
        std::os::unix::fs::symlink(outside.path().join("outside.bin"), dir.path().join("link.bin")).unwrap();
        std::os::unix::fs::symlink(outside.path(), dir.path().join("linked")).unwrap();
        fs::create_dir(dir.path().join("directory")).unwrap();
        let root = open_workspace_file_root(&dir.path().to_string_lossy()).unwrap();
        for path in ["link.bin", "linked/outside.bin", "directory"] {
            assert!(review_regular_file_rename(&root, path, "new.bin").is_err());
        }
    }
}
