//! Bounded directory relocation, using native no-replace rename operations.
use super::*;
use std::hash::{Hash, Hasher};

#[path = "entry_details.rs"]
mod entry_details;
pub use entry_details::{WorkspaceEntryDetails, WorkspaceFolderContents, MAX_FOLDER_DETAILS_ENTRIES, MAX_FOLDER_DETAILS_DEPTH, inspect_workspace_entry_details};

#[path = "zip_extract.rs"]
mod zip_extract;
#[path = "zip_create.rs"]
mod zip_create;
pub use zip_create::{WorkspaceZipCreateRoot, WorkspaceZipCreateReview, WorkspaceZipCreateReceipt, MAX_ZIP_CREATE_ROOTS, review_workspace_zip_create, create_workspace_zip};
pub use zip_extract::{WorkspaceZipEntry, WorkspaceZipInventory, WorkspaceZipReview, MAX_ZIP_SOURCE_BYTES, MAX_ZIP_EXPANDED_BYTES, MAX_ZIP_ENTRIES, inspect_workspace_zip, review_workspace_zip, extract_workspace_zip};

#[path = "copy_directory.rs"]
mod copy_directory;
pub use copy_directory::{
    DirectoryCopyReview, MAX_REMOTE_DIRECTORY_COPY_BYTES,
    review_directory_copy_source, review_directory_copy, copy_directory_from_root,
};
#[path = "trash_native.rs"]
mod trash_native;
pub use trash_native::{
    NativeTrashEntry, NativeTrashReview, NativeTrashRoot, MAX_NATIVE_TRASH_RECORDS, MAX_NATIVE_TRASH_BYTES,
    open_workspace_native_trash, review_native_trash_source, move_workspace_native_to_trash,
    list_workspace_native_trash, restore_workspace_native_from_trash,
    move_workspace_native_to_trash_with_cross_volume, restore_workspace_native_from_trash_with_cross_volume,
};

pub const MAX_REMOTE_DIRECTORY_RELOCATE_ENTRIES: usize = 4096;
const MAX_DEPTH: usize = 32;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectoryRelocationReview {
    pub destination: String,
    pub entries: usize,
    pub tree_sha256: String,
    pub identity_hash: u64,
}

fn invalid(message: &str) -> WorkspaceFileError {
    WorkspaceFileError::new(WorkspaceFileErrorKind::InvalidPath, message)
}

fn conflict(message: &str) -> WorkspaceFileError {
    WorkspaceFileError::new(WorkspaceFileErrorKind::Conflict, message)
}

const CROSS_FILESYSTEM_MESSAGE: &str = "Source and destination must be on the same filesystem; source retained";

fn cross_filesystem_error() -> WorkspaceFileError {
    WorkspaceFileError::new(WorkspaceFileErrorKind::Unsupported, CROSS_FILESYSTEM_MESSAGE)
}

#[cfg(windows)]
fn is_cross_filesystem_error(error: &WorkspaceFileError) -> bool {
    error.kind == WorkspaceFileErrorKind::Unsupported && error.context == CROSS_FILESYSTEM_MESSAGE
}

fn safe_component(part: &str) -> bool {
    !part.is_empty() && part.len() <= 255 && !matches!(part, "." | "..")
        && mobile_workspace_leaf_name_is_safe(std::ffi::OsStr::new(part))
        && !is_protected_workspace_path(Path::new(part))
}

fn safe_directory(path: &str) -> bool {
    path.len() <= 4096 && (path.is_empty() || path.split('/').all(safe_component))
}

// Keep all parent directory capabilities alive through the rename, including
// ancestors on Windows where a directory handle pins the path against rename.
fn parent_chain(root: &WorkspaceFileRoot, path: &str) -> Result<Vec<Dir>, WorkspaceFileError> {
    if !safe_directory(path) {
        return Err(invalid("Invalid directory path"));
    }
    let mut chain = vec![root.directory.try_clone().map_err(|e| WorkspaceFileError::from_io(e, path))?];
    for component in path.split('/').filter(|part| !part.is_empty()) {
        let parent = chain.last().unwrap();
        reject_workspace_symlink(parent, std::ffi::OsStr::new(component), path)?;
        let child = parent.open_dir_nofollow(component).map_err(|e| WorkspaceFileError::from_io(e, path))?;
        match child.symlink_metadata(".git") {
            Ok(_) => return Err(invalid("Nested Git repository or worktree is not a directory operation target")),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {},
            Err(e) => return Err(WorkspaceFileError::from_io(e, path)),
        }
        chain.push(child);
    }
    Ok(chain)
}

fn directory_identity(dir: &Dir, context: &str) -> Result<Handle, WorkspaceFileError> {
    Handle::from_file(dir.try_clone().map_err(|e| WorkspaceFileError::from_io(e, context))?.into_std_file())
        .map_err(|e| WorkspaceFileError::from_io(e, context))
}

fn hash_identity(identity: &Handle) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    identity.hash(&mut hasher);
    hasher.finish()
}

fn hash_field(digest: &mut Sha256, bytes: &[u8]) {
    digest.update((bytes.len() as u64).to_le_bytes());
    digest.update(bytes);
}

fn inspect_tree(dir: &Dir, relative: &str, depth: usize, entries: &mut usize, digest: &mut Sha256)
    -> Result<(), WorkspaceFileError>
{
    if depth > MAX_DEPTH {
        return Err(invalid("Directory tree exceeds supported depth"));
    }
    let mut names = Vec::new();
    for entry in dir.entries().map_err(|e| WorkspaceFileError::from_io(e, relative))? {
        let name = entry.map_err(|e| WorkspaceFileError::from_io(e, relative))?.file_name();
        let name = name.into_string().map_err(|_| invalid("Directory contains a non-UTF-8 filename"))?;
        if !safe_component(&name) {
            return Err(invalid("Directory contains protected or unsupported names"));
        }
        *entries += 1;
        if *entries > MAX_REMOTE_DIRECTORY_RELOCATE_ENTRIES {
            return Err(invalid("Directory contains more than 4096 entries"));
        }
        names.push(name);
    }
    names.sort_unstable();
    for name in names {
        let path = if relative.is_empty() { name.clone() } else { format!("{relative}/{name}") };
        let meta = dir.symlink_metadata(&name).map_err(|e| WorkspaceFileError::from_io(e, &path))?;
        if meta.file_type().is_symlink() {
            return Err(invalid("Directory contains a symbolic link"));
        }
        hash_field(digest, path.as_bytes());
        if meta.is_dir() {
            hash_field(digest, b"directory");
            let child = dir.open_dir_nofollow(&name).map_err(|e| WorkspaceFileError::from_io(e, &path))?;
            hash_field(digest, &hash_identity(&directory_identity(&child, &path)?).to_le_bytes());
            inspect_tree(&child, &path, depth + 1, entries, digest)?;
        } else if meta.is_file() {
            hash_field(digest, b"file");
            hash_field(digest, &meta.len().to_le_bytes());
            hash_field(digest, format!("{:?}", meta.modified().ok()).as_bytes());
        } else {
            return Err(invalid("Directory contains a special file"));
        }
    }
    Ok(())
}

fn inspect_source(source_parent: &Dir, name: &str, destination: &str) -> Result<DirectoryRelocationReview, WorkspaceFileError> {
    reject_workspace_symlink(source_parent, std::ffi::OsStr::new(name), name)?;
    let source = source_parent.open_dir_nofollow(name).map_err(|e| WorkspaceFileError::from_io(e, name))?;
    let identity_hash = hash_identity(&directory_identity(&source, name)?);
    let mut entries = 0;
    let mut digest = Sha256::new();
    inspect_tree(&source, "", 0, &mut entries, &mut digest)?;
    Ok(DirectoryRelocationReview { destination: destination.to_owned(), entries, tree_sha256: hex::encode(digest.finalize()), identity_hash })
}

fn source_parts(path: &str) -> Result<(&str, &str), WorkspaceFileError> {
    if path.is_empty() || !safe_directory(path) {
        return Err(invalid("Choose a non-root directory"));
    }
    Ok(path.rsplit_once('/').unwrap_or(("", path)))
}

fn target_path(path: &str, directory: &str, name: &str) -> Result<String, WorkspaceFileError> {
    if !safe_directory(directory) || !safe_component(name) {
        return Err(invalid("Invalid destination directory or name"));
    }
    let destination = if directory.is_empty() { name.to_owned() } else { format!("{directory}/{name}") };
    let source_folded = path.to_lowercase();
    let target_folded = destination.to_lowercase();
    if destination.len() > 4096 || source_folded == target_folded ||
        target_folded.starts_with(&format!("{source_folded}/")) {
        return Err(invalid("Choose a different destination outside the source directory"));
    }
    Ok(destination)
}

fn ensure_free(parent: &Dir, name: &str) -> Result<(), WorkspaceFileError> {
    match parent.symlink_metadata(name) {
        Ok(_) => Err(conflict("Destination exists; nothing was overwritten")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(WorkspaceFileError::from_io(e, name)),
    }
}

pub fn review_directory_relocation_source(root: &WorkspaceFileRoot, path: &str)
    -> Result<DirectoryRelocationReview, WorkspaceFileError>
{
    let (parent, name) = source_parts(path)?;
    let chain = parent_chain(root, parent)?;
    inspect_source(chain.last().unwrap(), name, "")
}

pub fn review_directory_relocation(root: &WorkspaceFileRoot, path: &str, directory: &str, name: &str)
    -> Result<DirectoryRelocationReview, WorkspaceFileError>
{
    let (parent, old_name) = source_parts(path)?;
    let destination = target_path(path, directory, name)?;
    let src = parent_chain(root, parent)?;
    let dst = parent_chain(root, directory)?;
    ensure_free(dst.last().unwrap(), name)?;
    inspect_source(src.last().unwrap(), old_name, &destination)
}

pub fn relocate_directory_from_root(root: &WorkspaceFileRoot, path: &str, directory: &str, name: &str, expected: &DirectoryRelocationReview)
    -> Result<String, WorkspaceFileError>
{
    let (parent, old_name) = source_parts(path)?;
    let destination = target_path(path, directory, name)?;
    let src = parent_chain(root, parent)?;
    let dst = parent_chain(root, directory)?;
    let src_parent = src.last().unwrap();
    let dst_parent = dst.last().unwrap();
    ensure_free(dst_parent, name)?;
    if inspect_source(src_parent, old_name, &destination)? != *expected {
        return Err(conflict("Directory changed; review again"));
    }
    rename_no_replace(root, src_parent, old_name, dst_parent, directory, name, expected.identity_hash)?;
    let moved = dst_parent.open_dir_nofollow(name)
        .map_err(|_| conflict("Directory relocation is unconfirmed; refresh before retrying"))?;
    if hash_identity(&directory_identity(&moved, &destination)?) != expected.identity_hash {
        return Err(conflict("Directory relocation is unconfirmed; refresh before retrying"));
    }
    Ok(destination)
}

fn rename_no_replace(root: &WorkspaceFileRoot, src: &Dir, old_name: &str, dst: &Dir, directory: &str, name: &str, expected_identity: u64)
    -> Result<(), WorkspaceFileError>
{
    rename_entry_no_replace(src, old_name, dst, &root.canonical_path().join(directory), name, expected_identity, true)
}

#[cfg(windows)]
fn rename_entry_no_replace(src: &Dir, old_name: &str, dst: &Dir, target_parent: &Path, name: &str, expected_identity: u64, is_directory: bool)
    -> Result<(), WorkspaceFileError>
{
    use cap_fs_ext::{OpenOptionsExt, OpenOptionsMaybeDirExt};
    use std::os::windows::{ffi::OsStrExt, io::AsRawHandle};

    // FILE_RENAME_INFO: a zero flags/ReplaceIfExists union, no RootDirectory,
    // and a counted absolute UTF-16 target name. The source is addressed by
    // its opened handle, not by a mutable path.
    #[repr(C)]
    struct RenameInfo {
        flags: u32,
        root_directory: *mut std::ffi::c_void,
        file_name_length: u32,
        file_name: [u16; 1],
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn SetFileInformationByHandle(handle: *mut std::ffi::c_void, class: i32, info: *const std::ffi::c_void, size: u32) -> i32;
    }
    let context = target_parent.to_string_lossy();
    if Handle::from_path(target_parent).map_err(|e| WorkspaceFileError::from_io(e, context.as_ref()))?
        != directory_identity(dst, &context)? {
        return Err(conflict("Destination parent changed"));
    }
    let mut options = OpenOptions::new();
    options.read(true).maybe_dir(true).follow(FollowSymlinks::No);
    options.access_mode(0x00010000 | 0x80 | 0x00100000); // DELETE, FILE_READ_ATTRIBUTES, SYNCHRONIZE
    options.share_mode(0x1 | 0x2); // deny other DELETE opens during rename
    let source = src.open_with(old_name, &options).map_err(|e| WorkspaceFileError::from_io(e, old_name))?.into_std();
    let metadata = source.metadata().map_err(|e| WorkspaceFileError::from_io(e, old_name))?;
    if metadata.file_type().is_symlink() || (if is_directory { !metadata.is_dir() } else { !metadata.is_file() }) ||
        hash_identity(&Handle::from_file(source.try_clone().map_err(|e| WorkspaceFileError::from_io(e, old_name))?)
            .map_err(|e| WorkspaceFileError::from_io(e, old_name))?) != expected_identity {
        return Err(conflict("Directory identity changed"));
    }
    let target = target_parent.join(name);
    let wide: Vec<u16> = target.as_os_str().encode_wide().collect();
    let offset = std::mem::offset_of!(RenameInfo, file_name);
    // FileNameLength excludes the terminator, but the Win32 rename path
    // conversion also requires a terminating UTF-16 NUL. Do not rely on
    // incidental alignment padding when the name ends on a word boundary.
    let size = (offset + (wide.len() + 1) * 2).max(std::mem::size_of::<RenameInfo>());
    let mut buffer = vec![0usize; size.div_ceil(std::mem::size_of::<usize>())];
    let info = buffer.as_mut_ptr().cast::<RenameInfo>();
    // SAFETY: aligned zero-initialized storage has room for the entire counted
    // name; the live source handle and buffer outlive the synchronous call.
    let ok = unsafe {
        (*info).file_name_length = (wide.len() * 2) as u32;
        std::ptr::copy_nonoverlapping(wide.as_ptr(), buffer.as_mut_ptr().cast::<u8>().add(offset).cast::<u16>(), wide.len());
        SetFileInformationByHandle(source.as_raw_handle(), 3, info.cast(), size as u32)
    };
    if ok == 0 {
        let error = std::io::Error::last_os_error();
        if error.kind() == std::io::ErrorKind::AlreadyExists {
            return Err(conflict("Destination exists; nothing was overwritten"));
        }
        if error.raw_os_error() == Some(17) {
            return Err(cross_filesystem_error());
        }
        return Err(WorkspaceFileError::from_io(error, "Native relocation"));
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn rename_entry_no_replace(src: &Dir, old_name: &str, dst: &Dir, _target_parent: &Path, name: &str, expected_identity: u64, is_directory: bool)
    -> Result<(), WorkspaceFileError>
{
    use std::os::fd::AsRawFd;
    let current = if is_directory {
        let current = src.open_dir_nofollow(old_name).map_err(|e| WorkspaceFileError::from_io(e, old_name))?;
        directory_identity(&current, old_name)?
    } else {
        let mut options = OpenOptions::new();
        options.read(true).follow(FollowSymlinks::No);
        let current = src.open_with(old_name, &options).map_err(|e| WorkspaceFileError::from_io(e, old_name))?.into_std();
        if !current.metadata().map_err(|e| WorkspaceFileError::from_io(e, old_name))?.is_file() {
            return Err(conflict("File type changed"));
        }
        Handle::from_file(current).map_err(|e| WorkspaceFileError::from_io(e, old_name))?
    };
    if hash_identity(&current) != expected_identity {
        return Err(conflict("Directory identity changed"));
    }
    let old = std::ffi::CString::new(old_name).map_err(|_| invalid("Invalid source name"))?;
    let new = std::ffi::CString::new(name).map_err(|_| invalid("Invalid destination name"))?;
    // SAFETY: both directory descriptors and NUL-terminated names stay live.
    // RENAME_NOREPLACE prevents clobber even if another writer races review.
    if unsafe { libc::renameat2(src.as_raw_fd(), old.as_ptr(), dst.as_raw_fd(), new.as_ptr(), libc::RENAME_NOREPLACE) } != 0 {
        let error = std::io::Error::last_os_error();
        if error.raw_os_error() == Some(libc::EXDEV) {
            return Err(cross_filesystem_error());
        }
        return Err(WorkspaceFileError::from_io(error, "Native relocation"));
    }
    Ok(())
}

#[cfg(not(any(windows, target_os = "linux")))]
fn rename_entry_no_replace(_src: &Dir, _old_name: &str, _dst: &Dir, _target_parent: &Path, _name: &str, _identity: u64, _is_directory: bool)
    -> Result<(), WorkspaceFileError>
{
    Err(WorkspaceFileError::new(WorkspaceFileErrorKind::Unsupported, "Directory relocation is not supported on this Host"))
}

#[cfg(all(test, any(windows, target_os = "linux")))]
mod tests {
    use super::*;

    #[test]
    fn native_rename_uses_exact_target_names_at_every_utf16_alignment() {
        let temp = tempfile::tempdir().unwrap();
        let root = open_workspace_file_root(&temp.path().to_string_lossy()).unwrap();
        for name in ["a", "ab", "abc", "abcd", "abcde", "abcdef", "\u{8cc7}\u{6599}", "\u{8cc7}\u{6599}x", "\u{1f4c1}"] {
            fs::create_dir(temp.path().join("src")).unwrap();
            fs::write(temp.path().join("src/file.bin"), [0, 255]).unwrap();
            let review = review_directory_relocation(&root, "src", "", name).unwrap();
            assert_eq!(relocate_directory_from_root(&root, "src", "", name, &review).unwrap(), name);
            assert_eq!(fs::read(temp.path().join(name).join("file.bin")).unwrap(), [0, 255]);
            assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 1);
            fs::remove_dir_all(temp.path().join(name)).unwrap();
        }
    }

    #[test]
    fn directory_relocation_preserves_tree_and_refuses_overwrite_and_stale_review() {
        let temp = tempfile::tempdir().unwrap();
        fs::create_dir_all(temp.path().join("src/nested")).unwrap();
        fs::create_dir(temp.path().join("target")).unwrap();
        fs::write(temp.path().join("src/nested/photo.bin"), [0, 255, 9]).unwrap();
        let root = open_workspace_file_root(&temp.path().to_string_lossy()).unwrap();
        let selection = review_directory_relocation_source(&root, "src").unwrap();
        assert_eq!(selection.entries, 2);
        let reviewed = review_directory_relocation(&root, "src", "target", "src").unwrap();
        assert_eq!(reviewed.tree_sha256, selection.tree_sha256);
        fs::create_dir(temp.path().join("target/src")).unwrap();
        assert!(relocate_directory_from_root(&root, "src", "target", "src", &reviewed).is_err());
        assert!(temp.path().join("target/src").is_dir());
        fs::remove_dir(temp.path().join("target/src")).unwrap();
        fs::write(temp.path().join("src/new.txt"), "new").unwrap();
        assert!(relocate_directory_from_root(&root, "src", "target", "src", &reviewed).is_err());
        assert!(!temp.path().join("target/src").exists());
        let fresh = review_directory_relocation(&root, "src", "target", "src").unwrap();
        assert_eq!(relocate_directory_from_root(&root, "src", "target", "src", &fresh).unwrap(), "target/src");
        assert!(!temp.path().join("src").exists());
        assert_eq!(fs::read(temp.path().join("target/src/nested/photo.bin")).unwrap(), [0, 255, 9]);
        let rename = review_directory_relocation(&root, "target/src", "target", "renamed").unwrap();
        assert_eq!(relocate_directory_from_root(&root, "target/src", "target", "renamed", &rename).unwrap(), "target/renamed");
        assert_eq!(fs::read(temp.path().join("target/renamed/new.txt")).unwrap(), b"new");
    }

    #[test]
    fn directory_relocation_refuses_root_descendant_protected_and_nested_git() {
        let temp = tempfile::tempdir().unwrap();
        fs::create_dir_all(temp.path().join("src/sub")).unwrap();
        let root = open_workspace_file_root(&temp.path().to_string_lossy()).unwrap();
        for (path, directory, name) in [("", "", "new"), ("src", "src/sub", "new"), ("src", "", "SRC"), ("src", "../outside", "new"), ("src", "", ".git")] {
            assert!(review_directory_relocation(&root, path, directory, name).is_err());
        }
        fs::write(temp.path().join("src/sub/.git"), "gitdir: elsewhere").unwrap();
        assert!(review_directory_relocation_source(&root, "src").is_err());
    }
}
