//! Independently copy a reviewed directory tree and publish it without clobbering.
use super::*;

pub const MAX_REMOTE_DIRECTORY_COPY_BYTES: u64 = 256 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectoryCopyReview {
    pub destination: String,
    pub entries: usize,
    pub total_bytes: u64,
    pub content_sha256: String,
    pub source_sha256: String,
    pub identity_hash: u64,
}

struct Inventory {
    entries: usize,
    bytes: u64,
    content: Sha256,
    source: Sha256,
}

impl Inventory {
    fn new() -> Self {
        Self { entries: 0, bytes: 0, content: Sha256::new(), source: Sha256::new() }
    }
}

fn read_file(dir: &Dir, name: &str, context: &str) -> Result<fs::File, WorkspaceFileError> {
    let mut opts = OpenOptions::new();
    opts.read(true).follow(FollowSymlinks::No);
    let file = dir.open_with(name, &opts).map_err(|e| WorkspaceFileError::from_io(e, context))?.into_std();
    if !file.metadata().map_err(|e| WorkspaceFileError::from_io(e, context))?.is_file() {
        return Err(invalid("Directory contains a non-regular file"));
    }
    Ok(file)
}

fn file_identity(file: &fs::File, context: &str) -> Result<Handle, WorkspaceFileError> {
    Handle::from_file(file.try_clone().map_err(|e| WorkspaceFileError::from_io(e, context))?)
        .map_err(|e| WorkspaceFileError::from_io(e, context))
}

fn scan_tree(dir: &Dir, stage: Option<&Dir>, relative: &str, depth: usize, inventory: &mut Inventory)
    -> Result<(), WorkspaceFileError>
{
    if depth > MAX_DEPTH {
        return Err(invalid("Directory tree exceeds supported depth"));
    }
    let mut names = Vec::new();
    for entry in dir.entries().map_err(|e| WorkspaceFileError::from_io(e, relative))? {
        let name = entry.map_err(|e| WorkspaceFileError::from_io(e, relative))?.file_name()
            .into_string().map_err(|_| invalid("Directory contains a non-UTF-8 name"))?;
        if !safe_component(&name) {
            return Err(invalid("Directory contains a protected or unsupported name"));
        }
        inventory.entries += 1;
        if inventory.entries > MAX_REMOTE_DIRECTORY_RELOCATE_ENTRIES {
            return Err(invalid("Directory contains more than 4096 entries"));
        }
        names.push(name);
    }
    names.sort_unstable();
    for name in names {
        let path = if relative.is_empty() { name.clone() } else { format!("{relative}/{name}") };
        if path.len() > 4096 {
            return Err(invalid("Directory entry path is too long"));
        }
        let metadata = dir.symlink_metadata(&name).map_err(|e| WorkspaceFileError::from_io(e, &path))?;
        if metadata.file_type().is_symlink() {
            return Err(invalid("Directory contains a symbolic link"));
        }
        hash_field(&mut inventory.content, path.as_bytes());
        hash_field(&mut inventory.source, path.as_bytes());
        if metadata.is_dir() {
            hash_field(&mut inventory.content, b"directory");
            hash_field(&mut inventory.source, b"directory");
            let child = dir.open_dir_nofollow(&name).map_err(|e| WorkspaceFileError::from_io(e, &path))?;
            hash_field(&mut inventory.source, &hash_identity(&directory_identity(&child, &path)?).to_le_bytes());
            let destination_child = if let Some(stage) = stage {
                stage.create_dir(&name).map_err(|e| WorkspaceFileError::from_io(e, &path))?;
                Some(stage.open_dir_nofollow(&name).map_err(|e| WorkspaceFileError::from_io(e, &path))?)
            } else { None };
            scan_tree(&child, destination_child.as_ref(), &path, depth + 1, inventory)?;
        } else if metadata.is_file() {
            hash_field(&mut inventory.content, b"file");
            hash_field(&mut inventory.source, b"file");
            let mut input = read_file(dir, &name, &path)?;
            let identity = file_identity(&input, &path)?;
            let before = input.metadata().map_err(|e| WorkspaceFileError::from_io(e, &path))?;
            if before.len() != metadata.len() ||
                before.len() > MAX_REMOTE_DIRECTORY_COPY_BYTES.saturating_sub(inventory.bytes) {
                return Err(invalid("Directory copy exceeds 256 MiB or file size changed"));
            }
            let mut output = if let Some(stage) = stage {
                let mut opts = OpenOptions::new();
                opts.write(true).create_new(true).follow(FollowSymlinks::No);
                Some(stage.open_with(&name, &opts).map_err(|e| WorkspaceFileError::from_io(e, &path))?.into_std())
            } else { None };
            let mut digest = Sha256::new();
            let mut bytes = 0u64;
            let mut buffer = vec![0u8; 64 * 1024];
            loop {
                let n = input.read(&mut buffer).map_err(|e| WorkspaceFileError::from_io(e, &path))?;
                if n == 0 { break; }
                bytes += n as u64;
                if bytes > before.len() {
                    return Err(conflict("Source file grew during copy"));
                }
                digest.update(&buffer[..n]);
                if let Some(output) = &mut output {
                    output.write_all(&buffer[..n]).map_err(|e| WorkspaceFileError::from_io(e, &path))?;
                }
            }
            let after = input.metadata().map_err(|e| WorkspaceFileError::from_io(e, &path))?;
            if bytes != before.len() || after.len() != before.len() ||
                after.modified().ok() != before.modified().ok() ||
                after.created().ok() != before.created().ok() ||
                file_identity(&read_file(dir, &name, &path)?, &path)? != identity {
                return Err(conflict("Source file changed during copy"));
            }
            if let Some(output) = output {
                output.sync_all().map_err(|e| WorkspaceFileError::from_io(e, &path))?;
            }
            inventory.bytes += bytes;
            hash_field(&mut inventory.content, &bytes.to_le_bytes());
            hash_field(&mut inventory.content, &digest.finalize());
            hash_field(&mut inventory.source, &hash_identity(&identity).to_le_bytes());
            hash_field(&mut inventory.source, format!("{:?}", before.modified().ok()).as_bytes());
            hash_field(&mut inventory.source, format!("{:?}", before.created().ok()).as_bytes());
        } else {
            return Err(invalid("Directory contains a special file"));
        }
    }
    Ok(())
}

pub(super) fn inspect_copy_tree(source: &Dir, stage: Option<&Dir>, destination: &str)
    -> Result<DirectoryCopyReview, WorkspaceFileError>
{
    let identity_hash = hash_identity(&directory_identity(source, destination)?);
    let mut inventory = Inventory::new();
    scan_tree(source, stage, "", 0, &mut inventory)?;
    let content_sha256 = hex::encode(inventory.content.finalize());
    hash_field(&mut inventory.source, content_sha256.as_bytes());
    Ok(DirectoryCopyReview {
        destination: destination.to_owned(), entries: inventory.entries, total_bytes: inventory.bytes,
        content_sha256, source_sha256: hex::encode(inventory.source.finalize()), identity_hash,
    })
}

fn open_source(parent: &Dir, name: &str) -> Result<Dir, WorkspaceFileError> {
    reject_workspace_symlink(parent, std::ffi::OsStr::new(name), name)?;
    parent.open_dir_nofollow(name).map_err(|e| WorkspaceFileError::from_io(e, name))
}

pub fn review_directory_copy_source(root: &WorkspaceFileRoot, path: &str) -> Result<DirectoryCopyReview, WorkspaceFileError> {
    let (parent, name) = source_parts(path)?;
    let chain = parent_chain(root, parent)?;
    inspect_copy_tree(&open_source(chain.last().unwrap(), name)?, None, "")
}

pub fn review_directory_copy(root: &WorkspaceFileRoot, path: &str, directory: &str, name: &str)
    -> Result<DirectoryCopyReview, WorkspaceFileError>
{
    let (parent, old_name) = source_parts(path)?;
    let destination = target_path(path, directory, name)?;
    let src = parent_chain(root, parent)?;
    let dst = parent_chain(root, directory)?;
    ensure_free(dst.last().unwrap(), name)?;
    inspect_copy_tree(&open_source(src.last().unwrap(), old_name)?, None, &destination)
}

fn same_contents(actual: &DirectoryCopyReview, expected: &DirectoryCopyReview) -> bool {
    actual.entries == expected.entries && actual.total_bytes == expected.total_bytes &&
        actual.content_sha256 == expected.content_sha256
}

pub fn copy_directory_from_root(root: &WorkspaceFileRoot, path: &str, directory: &str, name: &str, expected: &DirectoryCopyReview)
    -> Result<String, WorkspaceFileError>
{
    if !cfg!(any(windows, target_os = "linux")) {
        return Err(invalid("Directory copy is not supported on this Host"));
    }
    let (parent, old_name) = source_parts(path)?;
    let destination = target_path(path, directory, name)?;
    let src = parent_chain(root, parent)?;
    let dst = parent_chain(root, directory)?;
    let src_parent = src.last().unwrap();
    let dst_parent = dst.last().unwrap();
    ensure_free(dst_parent, name)?;
    let source = open_source(src_parent, old_name)?;
    if inspect_copy_tree(&source, None, &destination)? != *expected {
        return Err(conflict("Source directory changed; select again"));
    }
    let temp_name = format!(".alera-mobile-dir-copy-{}.tmp", Uuid::new_v4());
    dst_parent.create_dir(&temp_name).map_err(|e| WorkspaceFileError::from_io(e, &destination))?;
    let stage = dst_parent.open_dir_nofollow(&temp_name).map_err(|e| WorkspaceFileError::from_io(e, &destination))?;
    let staged_hash = hash_identity(&directory_identity(&stage, &destination)?);
    let result = (|| {
        if inspect_copy_tree(&source, Some(&stage), &destination)? != *expected {
            return Err(conflict("Source directory changed during preparation"));
        }
        if inspect_copy_tree(&open_source(src_parent, old_name)?, None, &destination)? != *expected {
            return Err(conflict("Source directory changed during preparation"));
        }
        if !same_contents(&inspect_copy_tree(&stage, None, &destination)?, expected) {
            return Err(conflict("Staged directory contents did not match"));
        }
        drop(stage);
        let fresh_dst = parent_chain(root, directory)?;
        let fresh_parent = fresh_dst.last().unwrap();
        if directory_identity(fresh_parent, directory)? != directory_identity(dst_parent, directory)? {
            return Err(conflict("Destination directory changed"));
        }
        ensure_free(fresh_parent, name)?;
        // The existing native no-clobber operation publishes the entire tree.
        rename_no_replace(root, fresh_parent, &temp_name, fresh_parent, directory, name, staged_hash)?;
        let published = fresh_parent.open_dir_nofollow(name)
            .map_err(|_| conflict("Directory copy is unconfirmed; refresh before retrying"))?;
        if hash_identity(&directory_identity(&published, &destination)?) != staged_hash ||
            !same_contents(&inspect_copy_tree(&published, None, &destination)?, expected) {
            return Err(conflict("Directory copy is unconfirmed; refresh before retrying"));
        }
        Ok(destination.clone())
    })();
    // Clean only the UUID-named staging directory we created, never the
    // original or published target. Keep an uncertain published result intact.
    if result.is_err() {
        let owns_stage = dst_parent.open_dir_nofollow(&temp_name).ok()
            .and_then(|dir| directory_identity(&dir, &destination).ok())
            .is_some_and(|identity| hash_identity(&identity) == staged_hash);
        if owns_stage {
            let _ = dst_parent.remove_dir_all(&temp_name);
        }
    }
    result
}

#[cfg(all(test, any(windows, target_os = "linux")))]
mod tests {
    use super::*;

    #[test]
    fn independent_copy_preserves_binary_contents_empty_directories_and_source() {
        let temp = tempfile::tempdir().unwrap();
        fs::create_dir_all(temp.path().join("src/empty")).unwrap();
        fs::create_dir_all(temp.path().join("src/nested")).unwrap();
        fs::create_dir(temp.path().join("target")).unwrap();
        fs::write(temp.path().join("src/nested/photo.bin"), [0, 255, 128, 10]).unwrap();
        let root = open_workspace_file_root(&temp.path().to_string_lossy()).unwrap();
        let source = review_directory_copy_source(&root, "src").unwrap();
        assert_eq!((source.entries, source.total_bytes), (3, 4));
        let review = review_directory_copy(&root, "src", "target", "src").unwrap();
        assert_eq!(source.content_sha256, review.content_sha256);
        let copied = copy_directory_from_root(&root, "src", "target", "src", &review).unwrap();
        assert_eq!(copied, "target/src");
        let src = temp.path().join("src/nested/photo.bin");
        let dst = temp.path().join("target/src/nested/photo.bin");
        assert_eq!(fs::read(&dst).unwrap(), [0, 255, 128, 10]);
        assert_ne!(Handle::from_path(&src).unwrap(), Handle::from_path(&dst).unwrap());
        assert!(temp.path().join("target/src/empty").is_dir());
        assert_eq!(fs::read_dir(temp.path().join("target")).unwrap().count(), 1);
        fs::write(&dst, b"modified copy").unwrap();
        assert_eq!(fs::read(&src).unwrap(), [0, 255, 128, 10]);
        let duplicate = review_directory_copy(&root, "src", "", "src copy").unwrap();
        assert_eq!(copy_directory_from_root(&root, "src", "", "src copy", &duplicate).unwrap(), "src copy");
        assert!(temp.path().join("src copy/empty").is_dir());
    }

    #[test]
    fn copy_rejects_collisions_changed_bytes_and_unsafe_targets() {
        let temp = tempfile::tempdir().unwrap();
        fs::create_dir_all(temp.path().join("src/sub")).unwrap();
        fs::create_dir(temp.path().join("target")).unwrap();
        let source = temp.path().join("src/photo.bin");
        fs::write(&source, [0, 1, 2]).unwrap();
        let root = open_workspace_file_root(&temp.path().to_string_lossy()).unwrap();
        let review = review_directory_copy(&root, "src", "target", "src").unwrap();
        fs::create_dir(temp.path().join("target/src")).unwrap();
        fs::write(temp.path().join("target/src/keep"), b"existing").unwrap();
        assert!(copy_directory_from_root(&root, "src", "target", "src", &review).is_err());
        assert_eq!(fs::read(temp.path().join("target/src/keep")).unwrap(), b"existing");
        fs::remove_dir_all(temp.path().join("target/src")).unwrap();
        fs::write(&source, [0, 2, 3]).unwrap();
        assert!(copy_directory_from_root(&root, "src", "target", "src", &review).is_err());
        assert_eq!(fs::read_dir(temp.path().join("target")).unwrap().count(), 0);
        for (path, directory, name) in [("", "", "new"), ("src", "src/sub", "copy"), ("src", "", "src"), ("src", "../outside", "copy")] {
            assert!(review_directory_copy(&root, path, directory, name).is_err());
        }
        fs::File::create(temp.path().join("src/large.bin")).unwrap()
            .set_len(MAX_REMOTE_DIRECTORY_COPY_BYTES + 1).unwrap();
        assert!(review_directory_copy_source(&root, "src").is_err());
        fs::remove_file(temp.path().join("src/large.bin")).unwrap();
        fs::write(temp.path().join("src/sub/.git"), "gitdir: elsewhere").unwrap();
        assert!(review_directory_copy_source(&root, "src").is_err());
    }
}
