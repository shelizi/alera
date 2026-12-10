//! Reviewed, create-only binary imports. The caller owns the private incoming
//! stream. Publication never overwrites an existing workspace entry.
use super::*;
use std::hash::{Hash, Hasher};

pub const MAX_WORKSPACE_UPLOAD_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceUploadReview {
    pub relative_path: String,
    pub size_bytes: u64,
    pub parent_identity: u64,
}

fn invalid(message: &str) -> WorkspaceFileError {
    WorkspaceFileError::new(WorkspaceFileErrorKind::InvalidPath, message)
}

fn conflict(message: &str) -> WorkspaceFileError {
    WorkspaceFileError::new(WorkspaceFileErrorKind::Conflict, message)
}

fn safe_component(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 255
        && !matches!(value, "." | "..")
        && mobile_workspace_leaf_name_is_safe(std::ffi::OsStr::new(value))
        && !is_protected_workspace_path(Path::new(value))
}

fn chain(root: &WorkspaceFileRoot, directory: &str) -> Result<Vec<Dir>, WorkspaceFileError> {
    if directory.len() > 4096
        || (!directory.is_empty() && !directory.split('/').all(safe_component))
    {
        return Err(invalid("Invalid upload directory"));
    }
    let mut chain = vec![
        root.directory
            .try_clone()
            .map_err(|e| WorkspaceFileError::from_io(e, directory))?,
    ];
    for part in directory.split('/').filter(|part| !part.is_empty()) {
        let parent = chain.last().unwrap();
        reject_workspace_symlink(parent, std::ffi::OsStr::new(part), directory)?;
        let child = parent
            .open_dir_nofollow(part)
            .map_err(|e| WorkspaceFileError::from_io(e, directory))?;
        match child.symlink_metadata(".git") {
            Ok(_) => {
                return Err(invalid(
                    "Nested Git repositories are not upload destinations",
                ));
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(WorkspaceFileError::from_io(e, directory)),
        }
        chain.push(child);
    }
    Ok(chain)
}

fn parent_identity(chain: &[Dir], context: &str) -> Result<u64, WorkspaceFileError> {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    // Bind the whole traversal (including the root), not just the basename.
    for dir in chain {
        let handle = Handle::from_file(
            dir.try_clone()
                .map_err(|e| WorkspaceFileError::from_io(e, context))?
                .into_std_file(),
        )
        .map_err(|e| WorkspaceFileError::from_io(e, context))?;
        handle.hash(&mut hasher);
    }
    Ok(hasher.finish())
}

fn check_free(parent: &Dir, name: &str) -> Result<(), WorkspaceFileError> {
    match parent.symlink_metadata(name) {
        Ok(_) => {
            return Err(conflict(
                "Upload destination exists; choose a different name",
            ));
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(WorkspaceFileError::from_io(e, name)),
    }
    // A portable name should not collide merely by case on a case-sensitive Host.
    // The final hard link also atomically refuses an exact existing destination.
    let folded = name.to_lowercase();
    for (index, entry) in parent
        .read_dir(".")
        .map_err(|e| WorkspaceFileError::from_io(e, name))?
        .enumerate()
    {
        if index >= MAX_REMOTE_DIRECTORY_SCAN_ENTRIES {
            return Err(WorkspaceFileError::new(
                WorkspaceFileErrorKind::Unsupported,
                "Too many entries to review upload destination",
            ));
        }
        let entry = entry.map_err(|e| WorkspaceFileError::from_io(e, name))?;
        if entry.file_name().to_string_lossy().to_lowercase() == folded {
            return Err(conflict(
                "Upload destination exists; choose a different name",
            ));
        }
    }
    Ok(())
}

fn validated_path(directory: &str, name: &str, size: u64) -> Result<String, WorkspaceFileError> {
    if !safe_component(name) {
        return Err(invalid("Invalid upload filename"));
    }
    if size > MAX_WORKSPACE_UPLOAD_BYTES {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::Unsupported,
            "Upload exceeds 64 MiB",
        ));
    }
    let path = if directory.is_empty() {
        name.to_owned()
    } else {
        format!("{directory}/{name}")
    };
    if path.len() > 4096 {
        return Err(invalid("Upload path exceeds limit"));
    }
    Ok(path)
}

pub fn review_workspace_upload(
    root: &WorkspaceFileRoot,
    directory: &str,
    name: &str,
    size: u64,
) -> Result<WorkspaceUploadReview, WorkspaceFileError> {
    let relative_path = validated_path(directory, name, size)?;
    let chain = chain(root, directory)?;
    check_free(chain.last().unwrap(), name)?;
    Ok(WorkspaceUploadReview {
        parent_identity: parent_identity(&chain, &relative_path)?,
        relative_path,
        size_bytes: size,
    })
}

fn file_identity(file: &fs::File, path: &str) -> Result<Handle, WorkspaceFileError> {
    Handle::from_file(
        file.try_clone()
            .map_err(|e| WorkspaceFileError::from_io(e, path))?,
    )
    .map_err(|e| WorkspaceFileError::from_io(e, path))
}

fn named_identity(parent: &Dir, name: &str) -> Option<Handle> {
    let mut options = OpenOptions::new();
    options.read(true).follow(FollowSymlinks::No);
    parent
        .open_with(name, &options)
        .ok()
        .and_then(|file| Handle::from_file(file.into_std()).ok())
}

/// Copy the incoming stream into an adjacent, protected, exclusive staging
/// file, verify length and digest, and atomically publish using a no-clobber
/// hard link. Both the original and freshly traversed parents remain pinned.
/// Cancellation is checked before every read and before publication. Once a
/// link is made the result must be treated as possibly committed, not retried.
pub fn publish_workspace_upload(
    root: &WorkspaceFileRoot,
    review: &WorkspaceUploadReview,
    source: &mut fs::File,
    expected_sha256: &str,
    is_current: impl Fn() -> bool,
) -> Result<(), WorkspaceFileError> {
    let path = &review.relative_path;
    let (directory, name) = path.rsplit_once('/').unwrap_or(("", path));
    if validated_path(directory, name, review.size_bytes)? != *path
        || expected_sha256.len() != 64
        || !expected_sha256.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(invalid("Invalid upload receipt"));
    }
    let ensure_current = || {
        if is_current() {
            Ok(())
        } else {
            Err(conflict("Upload retired before publication"))
        }
    };
    ensure_current()?;
    let parents = chain(root, directory)?;
    let parent = parents.last().unwrap();
    if parent_identity(&parents, path)? != review.parent_identity {
        return Err(conflict("Upload destination changed; review again"));
    }
    check_free(parent, name)?;
    if source
        .metadata()
        .map_err(|e| WorkspaceFileError::from_io(e, path))?
        .len()
        != review.size_bytes
    {
        return Err(conflict("Upload length changed"));
    }
    source
        .seek(SeekFrom::Start(0))
        .map_err(|e| WorkspaceFileError::from_io(e, path))?;
    let temp_name = format!(".alera-mobile-upload-{}.tmp", Uuid::new_v4());
    let mut options = OpenOptions::new();
    options
        .read(true)
        .write(true)
        .create_new(true)
        .follow(FollowSymlinks::No);
    let mut staged = parent
        .open_with(&temp_name, &options)
        .map_err(|e| WorkspaceFileError::from_io(e, path))?
        .into_std();
    let identity = file_identity(&staged, path)?;
    let result = (|| {
        let mut digest = Sha256::new();
        let mut total = 0u64;
        let mut buffer = [0u8; 64 * 1024];
        loop {
            ensure_current()?;
            let count = source
                .read(&mut buffer)
                .map_err(|e| WorkspaceFileError::from_io(e, path))?;
            if count == 0 {
                break;
            }
            total += count as u64;
            if total > review.size_bytes {
                return Err(conflict("Upload length changed"));
            }
            staged
                .write_all(&buffer[..count])
                .map_err(|e| WorkspaceFileError::from_io(e, path))?;
            digest.update(&buffer[..count]);
        }
        if total != review.size_bytes || hex::encode(digest.finalize()) != expected_sha256 {
            return Err(conflict("Upload SHA-256 or length does not match"));
        }
        staged
            .sync_all()
            .map_err(|e| WorkspaceFileError::from_io(e, path))?;
        // Verify bytes actually persisted to staging, not only bytes received.
        staged
            .seek(SeekFrom::Start(0))
            .map_err(|e| WorkspaceFileError::from_io(e, path))?;
        let mut stored_hash = Sha256::new();
        let mut stored = 0u64;
        loop {
            ensure_current()?;
            let count = staged
                .read(&mut buffer)
                .map_err(|e| WorkspaceFileError::from_io(e, path))?;
            if count == 0 {
                break;
            }
            stored += count as u64;
            if stored > review.size_bytes {
                return Err(conflict("Staged upload length changed"));
            }
            stored_hash.update(&buffer[..count]);
        }
        if stored != review.size_bytes || hex::encode(stored_hash.finalize()) != expected_sha256 {
            return Err(conflict("Staged upload bytes changed"));
        }
        let fresh_parents = chain(root, directory)?;
        let fresh = fresh_parents.last().unwrap();
        if parent_identity(&fresh_parents, path)? != review.parent_identity
            || named_identity(fresh, &temp_name).as_ref() != Some(&identity)
        {
            return Err(conflict("Upload destination or staging file changed"));
        }
        check_free(fresh, name)?;
        ensure_current()?;
        fresh.hard_link(&temp_name, fresh, name).map_err(|e| {
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                conflict("Upload destination exists; no file was replaced")
            } else {
                WorkspaceFileError::from_io(e, path)
            }
        })?;
        if named_identity(fresh, name).as_ref() != Some(&identity) {
            return Err(conflict(
                "Upload result is unconfirmed; refresh the destination",
            ));
        }
        Ok(())
    })();
    drop(staged);
    if named_identity(parent, &temp_name).as_ref() == Some(&identity) {
        let _ = parent.remove_file(&temp_name);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root(dir: &tempfile::TempDir) -> WorkspaceFileRoot {
        open_workspace_file_root(&dir.path().to_string_lossy()).unwrap()
    }

    fn incoming(bytes: &[u8]) -> fs::File {
        let mut file = tempfile::tempfile().unwrap();
        file.write_all(bytes).unwrap();
        file
    }

    fn digest(bytes: &[u8]) -> String {
        hex::encode(Sha256::digest(bytes))
    }

    #[test]
    fn binary_and_empty_imports_are_create_only_and_hide_staging() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("assets")).unwrap();
        let root = root(&dir);
        for (name, bytes) in [
            ("測試.bin", &[0u8, 255, 128, 10][..]),
            ("empty.txt", &[][..]),
        ] {
            let reviewed =
                review_workspace_upload(&root, "assets", name, bytes.len() as u64).unwrap();
            let mut source = incoming(bytes);
            publish_workspace_upload(&root, &reviewed, &mut source, &digest(bytes), || true)
                .unwrap();
            assert_eq!(
                fs::read(dir.path().join("assets").join(name)).unwrap(),
                bytes
            );
            assert!(review_workspace_upload(&root, "assets", name, bytes.len() as u64).is_err());
        }
        assert_eq!(fs::read_dir(dir.path().join("assets")).unwrap().count(), 2);
    }

    #[test]
    fn bad_digest_length_cancel_and_collision_preserve_destination() {
        let dir = tempfile::tempdir().unwrap();
        let root = root(&dir);
        let review = review_workspace_upload(&root, "", "data.bin", 3).unwrap();
        let mut source = incoming(b"abc");
        assert!(
            publish_workspace_upload(&root, &review, &mut source, &digest(b"bad"), || true)
                .is_err()
        );
        assert!(
            publish_workspace_upload(
                &root,
                &review,
                &mut incoming(b"long"),
                &digest(b"abc"),
                || true
            )
            .is_err()
        );
        let count = std::cell::Cell::new(0);
        assert!(
            publish_workspace_upload(&root, &review, &mut source, &digest(b"abc"), || {
                count.set(count.get() + 1);
                count.get() < 3
            })
            .is_err()
        );
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
        fs::write(dir.path().join("data.bin"), b"keep").unwrap();
        assert!(
            publish_workspace_upload(&root, &review, &mut source, &digest(b"abc"), || true)
                .is_err()
        );
        assert_eq!(fs::read(dir.path().join("data.bin")).unwrap(), b"keep");
        assert!(review_workspace_upload(&root, "", "DATA.BIN", 1).is_err());
    }

    #[test]
    fn unsafe_names_nested_repo_and_changed_parent_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("nested")).unwrap();
        fs::create_dir(dir.path().join("nested/.git")).unwrap();
        fs::create_dir(dir.path().join("target")).unwrap();
        let root = root(&dir);
        for (parent, name, size) in [
            ("../", "x", 1),
            ("nested", "x", 1),
            ("", "CON.txt", 1),
            ("", ".git", 1),
            ("", "a/b", 1),
            ("", "x", MAX_WORKSPACE_UPLOAD_BYTES + 1),
        ] {
            assert!(review_workspace_upload(&root, parent, name, size).is_err());
        }
        let review = review_workspace_upload(&root, "target", "x", 1).unwrap();
        fs::rename(dir.path().join("target"), dir.path().join("old-target")).unwrap();
        fs::create_dir(dir.path().join("target")).unwrap();
        assert!(
            publish_workspace_upload(&root, &review, &mut incoming(b"x"), &digest(b"x"), || true)
                .is_err()
        );
        assert!(!dir.path().join("target/x").exists());
        assert!(!dir.path().join("old-target/x").exists());
    }

    #[cfg(unix)]
    #[test]
    fn symlink_parents_and_targets_are_never_followed() {
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(outside.path(), dir.path().join("link")).unwrap();
        std::os::unix::fs::symlink(
            outside.path().join("untouched"),
            dir.path().join("destination"),
        )
        .unwrap();
        let root = root(&dir);
        assert!(review_workspace_upload(&root, "link", "data", 1).is_err());
        assert!(review_workspace_upload(&root, "", "destination", 1).is_err());
        assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
    }
}
