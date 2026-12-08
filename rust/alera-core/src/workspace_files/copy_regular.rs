//! Copy a reviewed byte snapshot without modifying or linking the source.
use super::*;

pub fn review_regular_copy_source(root: &WorkspaceFileRoot, path: &str)
    -> Result<RegularRenameReview, WorkspaceFileError>
{
    regular_source(root, path)?;
    let (mut source, _) = open_workspace_file_without_symlinks(root, path)?;
    fingerprint_with_access(&mut source, path, "", false)
}

pub fn review_regular_file_copy(root: &WorkspaceFileRoot, path: &str, directory: &str, name: &str)
    -> Result<RegularRenameReview, WorkspaceFileError>
{
    let (_, target, _, destination) = file_paths(root, path, directory, name)?;
    check_free(&target, name)?;
    let (mut source, _) = open_workspace_file_without_symlinks(root, path)?;
    fingerprint_with_access(&mut source, path, &destination, false)
}

/// Publish a complete independent snapshot using a no-clobber link of
/// the staging file, never a hard link of the original.
pub fn copy_regular_file_from_root(root: &WorkspaceFileRoot, path: &str, directory: &str, name: &str, expected: &RegularRenameReview)
    -> Result<String, WorkspaceFileError>
{
    let (_, target, _, destination) = file_paths(root, path, directory, name)?;
    check_free(&target, name)?;
    let (mut source, _) = open_workspace_file_without_symlinks(root, path)?;
    let original = identity(&source, path)?;
    if fingerprint_with_access(&mut source, path, &destination, false)? != *expected {
        return Err(conflict("Copy source changed; review again"));
    }
    source.seek(SeekFrom::Start(0)).map_err(|e| WorkspaceFileError::from_io(e, path))?;
    // Existing index-excluded staging name convention.
    let temp_name = format!(".alera-mobile-edit-{}.tmp", Uuid::new_v4());
    let mut options = OpenOptions::new();
    options.read(true).write(true).create_new(true).follow(FollowSymlinks::No);
    let mut staging = target.open_with(&temp_name, &options)
        .map_err(|e| WorkspaceFileError::from_io(e, &destination))?.into_std();
    let staged_identity = identity(&staging, &destination)?;
    let result = (|| {
        let mut digest = Sha256::new();
        let mut total = 0u64;
        let mut buffer = [0u8; 64 * 1024];
        loop {
            let n = source.read(&mut buffer).map_err(|e| WorkspaceFileError::from_io(e, path))?;
            if n == 0 { break; }
            total += n as u64;
            if total > expected.size_bytes || total > MAX_REMOTE_REGULAR_RENAME_BYTES {
                return Err(conflict("Copy source size changed"));
            }
            staging.write_all(&buffer[..n]).map_err(|e| WorkspaceFileError::from_io(e, &destination))?;
            digest.update(&buffer[..n]);
        }
        if total != expected.size_bytes || hex::encode(digest.finalize()) != expected.sha256 {
            return Err(conflict("Copy source bytes changed"));
        }
        staging.sync_all().map_err(|e| WorkspaceFileError::from_io(e, &destination))?;
        let (mut latest, _) = open_workspace_file_without_symlinks(root, path)?;
        if identity(&latest, path)? != original ||
            fingerprint_with_access(&mut latest, path, &destination, false)? != *expected {
            return Err(conflict("Copy source changed during preparation"));
        }
        let staged = fingerprint_with_access(&mut staging, &destination, &destination, false)?;
        if staged.size_bytes != expected.size_bytes || staged.sha256 != expected.sha256 {
            return Err(conflict("Staged copy bytes changed"));
        }
        let fresh_target = regular_parent(root, directory)?;
        let mut read_options = OpenOptions::new();
        read_options.read(true).follow(FollowSymlinks::No);
        let current_staging = fresh_target.open_with(&temp_name, &read_options)
            .map_err(|e| WorkspaceFileError::from_io(e, &destination))?.into_std();
        if identity(&current_staging, &destination)? != staged_identity {
            return Err(conflict("Copy destination or staging file changed"));
        }
        drop(current_staging);
        fresh_target.hard_link(&temp_name, &fresh_target, name).map_err(|e| {
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                conflict("Copy destination already exists; no file was replaced")
            } else { WorkspaceFileError::from_io(e, &destination) }
        })?;
        let (mut published, _) = open_workspace_file_without_symlinks(root, &destination)?;
        let verified = fingerprint_with_access(&mut published, &destination, &destination, false)?;
        if identity(&published, &destination)? != staged_identity ||
            verified.sha256 != expected.sha256 || verified.size_bytes != expected.size_bytes {
            return Err(conflict("Copy result is unconfirmed; refresh the destination"));
        }
        Ok(destination.clone())
    })();
    drop(staging);
    let mut read_options = OpenOptions::new();
    read_options.read(true).follow(FollowSymlinks::No);
    // Never remove a staging name replaced by another process.
    let current = target.open_with(&temp_name, &read_options).ok()
        .and_then(|file| Handle::from_file(file.into_std()).ok());
    if current.as_ref() == Some(&staged_identity) {
        let _ = target.remove_file(&temp_name);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binary_copy_is_independent_and_never_clobbers_or_moves_source() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("target")).unwrap();
        let src = dir.path().join("source.bin");
        let dst = dir.path().join("target/source.bin");
        let bytes = [0, 255, 128, 13, 10];
        fs::write(&src, bytes).unwrap();
        let root = open_workspace_file_root(&dir.path().to_string_lossy()).unwrap();
        let selected = review_regular_copy_source(&root, "source.bin").unwrap();
        let reviewed = review_regular_file_copy(&root, "source.bin", "target", "source.bin").unwrap();
        assert_eq!(selected.identity_hash, reviewed.identity_hash);
        assert_eq!(selected.sha256, reviewed.sha256);
        fs::write(&dst, b"keep").unwrap();
        assert!(copy_regular_file_from_root(&root, "source.bin", "target", "source.bin", &reviewed).is_err());
        assert_eq!(fs::read(&dst).unwrap(), b"keep");
        fs::remove_file(&dst).unwrap();
        fs::write(&src, [0, 1, 2, 3, 4]).unwrap();
        assert!(copy_regular_file_from_root(&root, "source.bin", "target", "source.bin", &reviewed).is_err());
        assert!(!dst.exists());
        fs::write(&src, bytes).unwrap();
        let fresh = review_regular_file_copy(&root, "source.bin", "target", "source.bin").unwrap();
        assert_eq!(copy_regular_file_from_root(&root, "source.bin", "target", "source.bin", &fresh).unwrap(), "target/source.bin");
        assert_eq!(fs::read(&src).unwrap(), bytes);
        assert_eq!(fs::read(&dst).unwrap(), bytes);
        assert_ne!(Handle::from_path(&src).unwrap(), Handle::from_path(&dst).unwrap());
        assert_eq!(fs::read_dir(dir.path().join("target")).unwrap().count(), 1);
        fs::write(&dst, b"edited copy").unwrap();
        assert_eq!(fs::read(&src).unwrap(), bytes);
        let duplicate = review_regular_file_copy(&root, "source.bin", "", "source copy.bin").unwrap();
        assert_eq!(copy_regular_file_from_root(&root, "source.bin", "", "source copy.bin", &duplicate).unwrap(), "source copy.bin");
        assert_eq!(fs::read(dir.path().join("source copy.bin")).unwrap(), bytes);
        for (directory, name) in [("", "source.bin"), ("../outside", "copy.bin"), (".git", "copy.bin"), ("target", "a/b")] {
            assert!(review_regular_file_copy(&root, "source.bin", directory, name).is_err());
        }
    }

    #[test]
    fn copy_supports_readonly_source_and_preserves_its_permissions() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("readonly.bin");
        fs::write(&src, [0, 255]).unwrap();
        let mut permissions = fs::metadata(&src).unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&src, permissions).unwrap();
        let root = open_workspace_file_root(&dir.path().to_string_lossy()).unwrap();
        let reviewed = review_regular_file_copy(&root, "readonly.bin", "", "copy.bin").unwrap();
        copy_regular_file_from_root(&root, "readonly.bin", "", "copy.bin", &reviewed).unwrap();
        assert!(fs::metadata(&src).unwrap().permissions().readonly());
        assert_eq!(fs::read(dir.path().join("copy.bin")).unwrap(), [0, 255]);
        let mut permissions = fs::metadata(&src).unwrap().permissions();
        permissions.set_readonly(false);
        fs::set_permissions(&src, permissions).unwrap();
    }
}
