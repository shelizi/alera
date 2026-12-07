//! Rename or move regular files without decoding or transferring their contents.
use super::*;
use std::hash::{Hash, Hasher};
use std::time::SystemTime;

#[path = "copy_regular.rs"]
mod copy_regular;
pub use copy_regular::{review_regular_copy_source, review_regular_file_copy, copy_regular_file_from_root};

pub const MAX_REMOTE_REGULAR_RENAME_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegularRenameReview {
    pub destination: String,
    pub sha256: String,
    pub size_bytes: u64,
    pub modified: Option<SystemTime>,
    pub created: Option<SystemTime>,
    pub identity_hash: u64,
}

fn conflict(message: &str) -> WorkspaceFileError {
    WorkspaceFileError::new(WorkspaceFileErrorKind::Conflict, message)
}

fn invalid(message: &str) -> WorkspaceFileError {
    WorkspaceFileError::new(WorkspaceFileErrorKind::InvalidPath, message)
}

fn safe_part(part: &str) -> bool {
    !part.is_empty()
        && part.len() <= 255
        && !matches!(part, "." | "..")
        && mobile_workspace_leaf_name_is_safe(std::ffi::OsStr::new(part))
        && !is_protected_workspace_path(Path::new(part))
}

fn regular_parent(root: &WorkspaceFileRoot, directory: &str) -> Result<Dir, WorkspaceFileError> {
    if directory.len() > 4096 || (!directory.is_empty() && !directory.split('/').all(safe_part)) {
        return Err(invalid("Invalid regular file directory"));
    }
    let mut parent = root.directory.try_clone()
        .map_err(|error| WorkspaceFileError::from_io(error, directory))?;
    for part in directory.split('/').filter(|part| !part.is_empty()) {
        reject_workspace_symlink(&parent, std::ffi::OsStr::new(part), directory)?;
        parent = parent.open_dir_nofollow(part)
            .map_err(|error| WorkspaceFileError::from_io(error, directory))?;
        // Do not cross into another repository or linked worktree.
        match parent.symlink_metadata(".git") {
            Ok(_) => return Err(invalid("Nested Git worktrees are not valid move targets or sources")),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {},
            Err(error) => return Err(WorkspaceFileError::from_io(error, directory)),
        }
    }
    Ok(parent)
}

fn regular_source(root: &WorkspaceFileRoot, path: &str)
    -> Result<(Dir, String, String), WorkspaceFileError>
{
    if path.len() > 4096 || !path.split('/').all(safe_part) {
        return Err(invalid("Invalid regular file source path"));
    }
    let (directory, name) = path.rsplit_once('/').unwrap_or(("", path));
    let parent = regular_parent(root, directory)?;
    let metadata = parent.symlink_metadata(name)
        .map_err(|error| WorkspaceFileError::from_io(error, path))?;
    if !metadata.is_file() || metadata.file_type().is_symlink() {
        return Err(invalid("Only ordinary files can be moved or renamed"));
    }
    Ok((parent, name.to_owned(), directory.to_owned()))
}

fn file_paths(root: &WorkspaceFileRoot, path: &str, destination_directory: &str, new_name: &str)
    -> Result<(Dir, Dir, String, String), WorkspaceFileError>
{
    if !safe_part(new_name) {
        return Err(invalid("Invalid regular file destination name"));
    }
    let (source_parent, old_name, directory) = regular_source(root, path)?;
    if directory.eq_ignore_ascii_case(destination_directory) && old_name.eq_ignore_ascii_case(new_name) {
        return Err(conflict("Choose a different destination (case-only renames are not supported)"));
    }
    let target_parent = regular_parent(root, destination_directory)?;
    let destination = if destination_directory.is_empty() {
        new_name.to_owned()
    } else {
        format!("{destination_directory}/{new_name}")
    };
    if destination.len() > 4096 {
        return Err(invalid("Destination path is too long"));
    }
    Ok((source_parent, target_parent, old_name, destination))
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
    fingerprint_with_access(file, path, destination, true)
}

fn fingerprint_with_access(file: &mut fs::File, path: &str, destination: &str, require_writable: bool)
    -> Result<RegularRenameReview, WorkspaceFileError>
{
    let before = file.metadata().map_err(|error| WorkspaceFileError::from_io(error, path))?;
    if !before.is_file() || (require_writable && before.permissions().readonly()) || before.len() > MAX_REMOTE_REGULAR_RENAME_BYTES {
        return Err(WorkspaceFileError::new(WorkspaceFileErrorKind::Unsupported,
            "Ordinary files up to 64 MiB are supported; relocation requires a writable source"));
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
    let mut identity_hasher = std::collections::hash_map::DefaultHasher::new();
    identity(file, path)?.hash(&mut identity_hasher);
    Ok(RegularRenameReview {
        destination: destination.to_owned(),
        sha256: hex::encode(digest.finalize()),
        size_bytes: total,
        modified: after.modified().ok(),
        created: after.created().ok(),
        identity_hash: identity_hasher.finish(),
    })
}

fn identity(file: &fs::File, path: &str) -> Result<Handle, WorkspaceFileError> {
    Handle::from_file(file.try_clone().map_err(|error| WorkspaceFileError::from_io(error, path))?)
        .map_err(|error| WorkspaceFileError::from_io(error, path))
}

pub fn review_regular_file_source(root: &WorkspaceFileRoot, path: &str)
    -> Result<RegularRenameReview, WorkspaceFileError>
{
    regular_source(root, path)?;
    let (mut source, _) = open_workspace_file_without_symlinks(root, path)?;
    fingerprint(&mut source, path, "")
}

fn review_regular_file_destination(root: &WorkspaceFileRoot, path: &str, directory: &str, name: &str)
    -> Result<RegularRenameReview, WorkspaceFileError>
{
    let (_, target, _, destination) = file_paths(root, path, directory, name)?;
    check_free(&target, name)?;
    let (mut source, _) = open_workspace_file_without_symlinks(root, path)?;
    fingerprint(&mut source, path, &destination)
}

pub fn review_regular_file_rename(root: &WorkspaceFileRoot, path: &str, new_name: &str)
    -> Result<RegularRenameReview, WorkspaceFileError>
{
    let directory = path.rsplit_once('/').map_or("", |(directory, _)| directory);
    review_regular_file_destination(root, path, directory, new_name)
}

pub fn review_regular_file_move(root: &WorkspaceFileRoot, path: &str, directory: &str)
    -> Result<RegularRenameReview, WorkspaceFileError>
{
    let name = path.rsplit('/').next().unwrap_or("");
    review_regular_file_destination(root, path, directory, name)
}

pub fn rename_regular_file_from_root(root: &WorkspaceFileRoot, path: &str, new_name: &str, expected: &RegularRenameReview)
    -> Result<String, WorkspaceFileError>
{
    let directory = path.rsplit_once('/').map_or("", |(directory, _)| directory);
    relocate_regular_file(root, path, directory, new_name, expected)
}

pub fn move_regular_file_from_root(root: &WorkspaceFileRoot, path: &str, directory: &str, expected: &RegularRenameReview)
    -> Result<String, WorkspaceFileError>
{
    let name = path.rsplit('/').next().unwrap_or("");
    relocate_regular_file(root, path, directory, name, expected)
}

fn relocate_regular_file(root: &WorkspaceFileRoot, path: &str, directory: &str, new_name: &str, expected: &RegularRenameReview)
    -> Result<String, WorkspaceFileError>
{
    let (source_parent, target_parent, old_name, destination) = file_paths(root, path, directory, new_name)?;
    check_free(&target_parent, new_name)?;
    let (mut source, _) = open_workspace_file_without_symlinks(root, path)?;

    let original = identity(&source, path)?;
    if fingerprint(&mut source, path, &destination)? != *expected {
        return Err(conflict("Source file changed; review rename again"));
    }
    source_parent.hard_link(&old_name, &target_parent, new_name).map_err(|error| {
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
        source_parent.remove_file(&old_name).map_err(|error| WorkspaceFileError::from_io(error, path))?;
        Ok(destination.clone())
    })();
    if result.is_err() {
        let get_identity = |name: &str| open_workspace_file_without_symlinks(root, name)
            .ok().and_then(|(file, _)| Handle::from_file(file).ok());
        if get_identity(path).as_ref() == Some(&original)
            && get_identity(&destination).as_ref() == Some(&original) {
            let _ = target_parent.remove_file(new_name);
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

    #[test]
    fn binary_move_preserves_identity_and_rejects_stale_source_and_collision() {
        let dir = tempfile::tempdir().unwrap();
        for folder in ["src", "target", "nested"] {
            fs::create_dir(dir.path().join(folder)).unwrap();
        }
        fs::write(dir.path().join("nested/.git"), b"gitdir: elsewhere").unwrap();
        let src = dir.path().join("src/file.bin");
        let dst = dir.path().join("target/file.bin");
        let bytes = [0, 255, 128, 9];
        fs::write(&src, bytes).unwrap();
        let root = open_workspace_file_root(&dir.path().to_string_lossy()).unwrap();
        let original = Handle::from_path(&src).unwrap();
        let selection = review_regular_file_source(&root, "src/file.bin").unwrap();
        let reviewed = review_regular_file_move(&root, "src/file.bin", "target").unwrap();
        assert_eq!(reviewed.identity_hash, selection.identity_hash);
        assert_eq!(reviewed.sha256, selection.sha256);
        assert!(review_regular_file_move(&root, "src/file.bin", "src").is_err());
        for target in ["../outside", "nested", "missing", ".git", "target//"] {
            assert!(review_regular_file_move(&root, "src/file.bin", target).is_err());
        }
        fs::write(&dst, b"existing").unwrap();
        assert!(move_regular_file_from_root(&root, "src/file.bin", "target", &reviewed).is_err());
        assert_eq!(fs::read(&dst).unwrap(), b"existing");
        fs::remove_file(&dst).unwrap();
        fs::write(&src, [0, 1, 2, 3]).unwrap();
        assert!(move_regular_file_from_root(&root, "src/file.bin", "target", &reviewed).is_err());
        assert!(!dst.exists());
        fs::write(&src, bytes).unwrap();
        let fresh = review_regular_file_move(&root, "src/file.bin", "target").unwrap();
        assert_eq!(move_regular_file_from_root(&root, "src/file.bin", "target", &fresh).unwrap(), "target/file.bin");
        assert!(!src.exists());
        assert_eq!(fs::read(&dst).unwrap(), bytes);
        assert_eq!(Handle::from_path(&dst).unwrap(), original);
        let back = review_regular_file_move(&root, "target/file.bin", "").unwrap();
        assert_eq!(move_regular_file_from_root(&root, "target/file.bin", "", &back).unwrap(), "file.bin");
        assert_eq!(Handle::from_path(dir.path().join("file.bin")).unwrap(), original);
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
