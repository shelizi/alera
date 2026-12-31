//! Cross-volume recovery is opt-in and currently uses Windows exact-handle
//! deletion. A fully verified, durable payload is published before the source
//! can leave its original name. Only reviewed entries are retired.
use super::*;
use super::super::copy_directory::inspect_copy_tree;
use cap_fs_ext::{OpenOptionsExt, OpenOptionsMaybeDirExt};
use std::os::windows::{fs::MetadataExt, io::AsRawHandle};

const STAGE: &str = "transfer-stage";

#[link(name = "kernel32")]
extern "system" {
    fn GetFileInformationByHandleEx(handle: *mut std::ffi::c_void, class: i32,
        information: *mut std::ffi::c_void, size: u32) -> i32;
    fn SetFileInformationByHandle(handle: *mut std::ffi::c_void, class: i32,
        information: *const std::ffi::c_void, size: u32) -> i32;
}

fn unsupported(message: &str) -> WorkspaceFileError {
    WorkspaceFileError::new(WorkspaceFileErrorKind::Unsupported, message)
}

fn open_entry(parent: &Dir, name: &str, deleting: bool) -> Result<fs::File, WorkspaceFileError> {
    let mut options = OpenOptions::new();
    options.read(true).maybe_dir(true).follow(FollowSymlinks::No);
    if deleting {
        options.access_mode(0x80000000 | 0x00010000); // GENERIC_READ | DELETE
        options.share_mode(0x1); // deny new writers and other DELETE handles
    }
    parent.open_with(name, &options).map(|file| file.into_std()).map_err(io_error)
}

fn handle_identity(file: &fs::File) -> Result<u64, WorkspaceFileError> {
    let handle = Handle::from_file(file.try_clone().map_err(io_error)?).map_err(io_error)?;
    Ok(hash_identity(&handle))
}

// Copying the unnamed data stream must not silently discard additional data.
// Fail closed on named streams, EFS encryption, reparse points, read-only
// objects, or a filesystem whose stream information cannot be verified.
fn verify_plain(file: &fs::File, is_directory: bool) -> Result<(), WorkspaceFileError> {
    let metadata = file.metadata().map_err(io_error)?;
    let attributes = metadata.file_attributes();
    if (if is_directory { !metadata.is_dir() } else { !metadata.is_file() }) ||
        attributes & (0x1 | 0x400 | 0x4000) != 0 {
        return Err(unsupported("Cross-volume recovery requires ordinary writable, unencrypted files and folders without reparse points"));
    }
    // FILE_STREAM_INFO contains a linked list of counted UTF-16 stream names.
    // The fixed aligned buffer bounds parsing even on a corrupt provider.
    let mut buffer = vec![0u64; 8192];
    let size = buffer.len() * std::mem::size_of::<u64>();
    let ok = unsafe { GetFileInformationByHandleEx(file.as_raw_handle(), 7,
        buffer.as_mut_ptr().cast(), size as u32) };
    if ok == 0 {
        let error = std::io::Error::last_os_error();
        if error.raw_os_error() == Some(38) && is_directory { return Ok(()); }
        return Err(unsupported("Cannot verify alternate data streams; cross-volume source retained"));
    }
    // SAFETY: the initialized allocation lives for the entire byte slice.
    let bytes = unsafe { std::slice::from_raw_parts(buffer.as_ptr().cast::<u8>(), size) };
    let mut offset = 0usize;
    loop {
        let header = bytes.get(offset..offset + 24).ok_or_else(|| invalid("Invalid stream information"))?;
        let next = u32::from_le_bytes(header[..4].try_into().unwrap()) as usize;
        let length = u32::from_le_bytes(header[4..8].try_into().unwrap()) as usize;
        if length == 0 && is_directory && next == 0 { break; }
        if length == 0 || length % 2 != 0 { return Err(invalid("Invalid stream name")); }
        let end = offset.checked_add(24 + length).ok_or_else(|| invalid("Invalid stream length"))?;
        let stream = bytes.get(offset + 24..end).ok_or_else(|| invalid("Invalid stream information"))?;
        let name = String::from_utf16(&stream.as_chunks::<2>().0.iter().map(|pair| u16::from_le_bytes([pair[0], pair[1]])).collect::<Vec<_>>())
            .map_err(|_| invalid("Invalid stream name"))?;
        if name != "::$DATA" && !(is_directory && name == "::$INDEX_ALLOCATION") {
            return Err(unsupported("Named alternate data streams are not supported by cross-volume recovery; source retained"));
        }
        if next == 0 { break; }
        if next < 24 + length || next % 8 != 0 || offset + next >= size {
            return Err(invalid("Invalid stream information offset"));
        }
        offset += next;
    }
    Ok(())
}

fn file_digest(file: &mut fs::File, limit: u64) -> Result<(u64, String), WorkspaceFileError> {
    let before = file.metadata().map_err(io_error)?;
    if before.len() > limit { return Err(invalid("Recovery file exceeds size limit")); }
    file.seek(SeekFrom::Start(0)).map_err(io_error)?;
    let mut digest = Sha256::new();
    let mut total = 0u64;
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        let count = file.read(&mut buffer).map_err(io_error)?;
        if count == 0 { break; }
        total += count as u64;
        if total > before.len() { return Err(conflict("File grew during recovery review")); }
        digest.update(&buffer[..count]);
    }
    let after = file.metadata().map_err(io_error)?;
    if total != before.len() || after.len() != before.len() ||
        after.modified().ok() != before.modified().ok() ||
        after.created().ok() != before.created().ok() {
        return Err(conflict("File changed during recovery review"));
    }
    Ok((total, hex::encode(digest.finalize())))
}

fn review_at(parent: &Dir, name: &str, is_directory: bool) -> Result<NativeTrashReview, WorkspaceFileError> {
    if is_directory {
        let dir = parent.open_dir_nofollow(name).map_err(io_error)?;
        let observed = inspect_copy_tree(&dir, None, "")?;
        Ok(NativeTrashReview {
            is_directory: true, entry_count: observed.entries, size_bytes: observed.total_bytes,
            sha256: observed.content_sha256, source_sha256: observed.source_sha256, identity_hash: observed.identity_hash,
        })
    } else {
        let mut file = open_entry(parent, name, false)?;
        verify_plain(&file, false)?;
        let (size_bytes, sha256) = file_digest(&mut file, MAX_REMOTE_REGULAR_RENAME_BYTES)?;
        let metadata = file.metadata().map_err(io_error)?;
        let identity_hash = handle_identity(&file)?;
        let signature = format!("{:?}:{:?}:{}:{}", metadata.modified().ok(), metadata.created().ok(), identity_hash, sha256);
        Ok(NativeTrashReview {
            is_directory: false, entry_count: 1, size_bytes, sha256,
            source_sha256: hex::encode(Sha256::digest(signature.as_bytes())), identity_hash,
        })
    }
}

fn matches_contents(actual: &NativeTrashReview, expected: &NativeTrashReview) -> bool {
    actual.is_directory == expected.is_directory && actual.entry_count == expected.entry_count &&
        actual.size_bytes == expected.size_bytes && actual.sha256 == expected.sha256
}

#[derive(Debug)]
struct Manifest {
    identity: u64,
    is_directory: bool,
    size: u64,
    sha: String,
    children: Vec<(String, Manifest)>,
}

impl Manifest {
    fn same_contents(&self, other: &Self) -> bool {
        self.is_directory == other.is_directory && self.size == other.size && self.sha == other.sha &&
            self.children.len() == other.children.len() &&
            self.children.iter().zip(&other.children).all(|((a, x), (b, y))| a == b && x.same_contents(y))
    }
}

fn manifest(parent: &Dir, name: &str, is_directory: bool, depth: usize, budget: &mut (usize, u64))
    -> Result<Manifest, WorkspaceFileError>
{
    if depth > MAX_DEPTH || budget.0 > MAX_REMOTE_DIRECTORY_RELOCATE_ENTRIES {
        return Err(invalid("Cross-volume inventory exceeds limits"));
    }
    let mut file = open_entry(parent, name, false)?;
    verify_plain(&file, is_directory)?;
    let identity = handle_identity(&file)?;
    if !is_directory {
        let (size, sha) = file_digest(&mut file, MAX_REMOTE_DIRECTORY_COPY_BYTES.saturating_sub(budget.1))?;
        budget.1 += size;
        return Ok(Manifest { identity, is_directory, size, sha, children: Vec::new() });
    }
    drop(file);
    let dir = parent.open_dir_nofollow(name).map_err(io_error)?;
    if hash_identity(&directory_identity(&dir, name)?) != identity {
        return Err(conflict("Directory changed during recovery inventory"));
    }
    let mut names = Vec::new();
    for entry in dir.entries().map_err(io_error)? {
        let name = entry.map_err(io_error)?.file_name().into_string()
            .map_err(|_| invalid("Unsupported recovery entry name"))?;
        if !safe_component(&name) { return Err(invalid("Protected recovery entry")); }
        budget.0 += 1;
        if budget.0 > MAX_REMOTE_DIRECTORY_RELOCATE_ENTRIES {
            return Err(invalid("Cross-volume inventory exceeds limits"));
        }
        names.push(name);
    }
    names.sort_unstable();
    let mut children = Vec::with_capacity(names.len());
    for name in names {
        let metadata = dir.symlink_metadata(&name).map_err(io_error)?;
        if metadata.file_type().is_symlink() || (!metadata.is_dir() && !metadata.is_file()) {
            return Err(invalid("Unsupported recovery entry type"));
        }
        let child = manifest(&dir, &name, metadata.is_dir(), depth + 1, budget)?;
        children.push((name, child));
    }
    Ok(Manifest { identity, is_directory, size: 0, sha: String::new(), children })
}

fn snapshot(parent: &Dir, name: &str, expected: &NativeTrashReview) -> Result<Manifest, WorkspaceFileError> {
    let result = manifest(parent, name, expected.is_directory, 0, &mut (0, 0))?;
    if review_at(parent, name, expected.is_directory)? != *expected {
        return Err(conflict("Recovery source changed during inventory"));
    }
    Ok(result)
}

// Delete only the exact handle of a reviewed object. Opening with read+delete
// access and no write/delete sharing refuses live writers. Directory deletion
// is non-recursive and fails if any unexpected child has appeared.
fn remove_exact(parent: &Dir, name: &str, expected: &Manifest) -> Result<(), WorkspaceFileError> {
    if expected.is_directory {
        let dir = parent.open_dir_nofollow(name).map_err(io_error)?;
        if hash_identity(&directory_identity(&dir, name)?) != expected.identity {
            return Err(conflict("Recovery cleanup directory identity changed"));
        }
        for (child, reviewed) in &expected.children {
            remove_exact(&dir, child, reviewed)?;
        }
        if dir.entries().map_err(io_error)?.next().is_some() {
            return Err(conflict("Unexpected files remain in recovery staging"));
        }
        drop(dir);
    }
    let mut file = open_entry(parent, name, true)?;
    verify_plain(&file, expected.is_directory)?;
    if handle_identity(&file)? != expected.identity {
        return Err(conflict("Recovery cleanup object identity changed"));
    }
    if !expected.is_directory && file_digest(&mut file, expected.size)? != (expected.size, expected.sha.clone()) {
        return Err(conflict("Recovery cleanup file content changed"));
    }
    let delete = 1u8; // FILE_DISPOSITION_INFO.DeleteFile
    let ok = unsafe { SetFileInformationByHandle(file.as_raw_handle(), 4,
        (&delete as *const u8).cast(), 1) };
    if ok == 0 { return Err(io_error(std::io::Error::last_os_error())); }
    drop(file);
    ensure_free(parent, name)
}

fn make_stage(source: &Dir, source_name: &str, target: &Dir, stage_name: &str, expected: &NativeTrashReview)
    -> Result<(NativeTrashReview, Manifest, Manifest), WorkspaceFileError>
{
    ensure_free(target, stage_name)?;
    let original = snapshot(source, source_name, expected)?;
    let result = (|| {
        if expected.is_directory {
            target.create_dir(stage_name).map_err(io_error)?;
            let stage = target.open_dir_nofollow(stage_name).map_err(io_error)?;
            let source_dir = source.open_dir_nofollow(source_name).map_err(io_error)?;
            let copied = inspect_copy_tree(&source_dir, Some(&stage), "")?;
            if copied.identity_hash != expected.identity_hash || copied.source_sha256 != expected.source_sha256 ||
                copied.content_sha256 != expected.sha256 || copied.entries != expected.entry_count ||
                copied.total_bytes != expected.size_bytes {
                return Err(conflict("Recovery source changed during copy"));
            }
            drop(stage);
        } else {
            let mut input = open_entry(source, source_name, false)?;
            verify_plain(&input, false)?;
            let mut options = OpenOptions::new();
            options.write(true).create_new(true).follow(FollowSymlinks::No);
            let mut output = target.open_with(stage_name, &options).map_err(io_error)?.into_std();
            let count = std::io::copy(&mut (&mut input).take(expected.size_bytes + 1), &mut output).map_err(io_error)?;
            if count != expected.size_bytes { return Err(conflict("Recovery source size changed")); }
            output.sync_all().map_err(io_error)?;
        }
        if review_at(source, source_name, expected.is_directory)? != *expected {
            return Err(conflict("Recovery source changed during staging"));
        }
        let reviewed = review_at(target, stage_name, expected.is_directory)?;
        if !matches_contents(&reviewed, expected) {
            return Err(conflict("Recovery copy did not match the original"));
        }
        let copied = snapshot(target, stage_name, &reviewed)?;
        if !original.same_contents(&copied) {
            return Err(conflict("Recovery copy inventory changed"));
        }
        sync_directory(target)?;
        Ok((reviewed, original, copied))
    })();
    // A failed stage is deliberately retained rather than risking removal of
    // a name that a concurrent local process could have replaced.
    result
}

fn publish_stage(parent: &Dir, parent_path: &Path, stage: &str, name: &str, reviewed: &NativeTrashReview)
    -> Result<(), WorkspaceFileError>
{
    ensure_free(parent, name)?;
    rename_entry_no_replace(parent, stage, parent, parent_path, name, reviewed.identity_hash, reviewed.is_directory)?;
    sync_directory(parent)?;
    if review_at(parent, name, reviewed.is_directory)? != *reviewed {
        return Err(conflict("Recovery publication is unconfirmed; retained copies must be inspected"));
    }
    Ok(())
}

fn write_json_marker<T: Serialize>(root: &WorkspaceFileRoot, name: &str, value: &T) -> Result<(), WorkspaceFileError> {
    let bytes = serde_json::to_vec(value).map_err(|_| invalid("Cannot serialize recovery transfer marker"))?;
    let mut options = OpenOptions::new();
    options.write(true).create_new(true).follow(FollowSymlinks::No);
    let mut file = root.directory.open_with(name, &options).map_err(io_error)?.into_std();
    file.write_all(&bytes).and_then(|_| file.sync_all()).map_err(io_error)?;
    drop(file);
    sync_directory(&root.directory)
}

pub(super) fn trash(
    workspace: &WorkspaceFileRoot, source_parent: &Dir, source_name: &str, parent_path: &str,
    root: &WorkspaceFileRoot, id: &str, expected: &NativeTrashReview,
) -> Result<(), WorkspaceFileError> {
    let (copied, original, _) = make_stage(source_parent, source_name, &root.directory, STAGE, expected)?;
    let marker = CrossCopyMarker { version: 1, review: copied.clone() };
    write_json_marker(root, CROSS_COPY_FILE, &marker)?;
    publish_stage(&root.directory, root.canonical_path(), STAGE, PAYLOAD, &copied)?;
    // From this point a complete verified independent copy is recoverable.
    // Never recursively delete the original tree by name. First quarantine
    // the original atomically on its own volume, then retire reviewed handles.
    if review_at(source_parent, source_name, expected.is_directory)? != *expected {
        return Err(conflict("Source changed after backup; recovery copy retained and original not removed"));
    }
    let quarantine = quarantine_name(id);
    let absolute_parent = workspace.canonical_path().join(parent_path);
    let result = (|| {
        ensure_free(source_parent, &quarantine)?;
        rename_entry_no_replace(source_parent, source_name, source_parent, &absolute_parent,
            &quarantine, expected.identity_hash, expected.is_directory)?;
        if review_at(source_parent, &quarantine, expected.is_directory)? != *expected ||
            review_at(&root.directory, PAYLOAD, expected.is_directory)? != copied {
            return Err(conflict("Source or recovery copy changed after quarantine"));
        }
        remove_exact(source_parent, &quarantine, &original)?;
        sync_directory(source_parent)?;
        write_json_marker(root, CROSS_SOURCE_DONE, &true)?;
        Ok(())
    })();
    result.map_err(|error| WorkspaceFileError::new(WorkspaceFileErrorKind::Conflict,
        format!("Recovery backup {id} retained; source cleanup unconfirmed at {}: {error}",
            absolute_parent.join(&quarantine).display())))
}

pub(super) fn restore(
    workspace: &WorkspaceFileRoot, target: &Dir, parent_path: &str, name: &str,
    root: &WorkspaceFileRoot, record: &Record, copied: &NativeTrashReview,
) -> Result<(), WorkspaceFileError> {
    let absolute_parent = workspace.canonical_path().join(parent_path);
    let quarantine = quarantine_name(&record.entry.id);
    let original = &record.review;
    let pending = target.symlink_metadata(&quarantine);
    if let Ok(_) = pending {
        // A previous interrupted transfer might still have the original. It
        // may have acquired new files; never discard them or overwrite them.
        if review_at(target, &quarantine, original.is_directory).ok().as_ref() != Some(original) {
            return Err(conflict(&format!("Source recovery staging needs manual inspection: {}", absolute_parent.join(&quarantine).display())));
        }
        let backup = snapshot(&root.directory, PAYLOAD, copied)?;
        rename_entry_no_replace(target, &quarantine, target, &absolute_parent, name,
            original.identity_hash, original.is_directory)?;
        if review_at(target, name, original.is_directory)? != *original {
            return Err(conflict("Original restoration is unconfirmed; recovery copy retained"));
        }
        remove_exact(&root.directory, PAYLOAD, &backup)?;
        return Ok(());
    }
    if let Err(error) = pending {
        if error.kind() != std::io::ErrorKind::NotFound { return Err(io_error(error)); }
    }
    // The central payload is the only recovery copy. Publish an independently
    // verified destination before retiring it.
    let stage = format!(".alera-mobile-dir-copy-{}.tmp", Uuid::new_v4());
    let (staged, backup, _) = make_stage(&root.directory, PAYLOAD, target, &stage, copied)?;
    publish_stage(target, &absolute_parent, &stage, name, &staged)?;
    if review_at(target, name, copied.is_directory)? != staged ||
        review_at(&root.directory, PAYLOAD, copied.is_directory)? != *copied {
        return Err(conflict("Restored copy or backup changed; backup retained"));
    }
    remove_exact(&root.directory, PAYLOAD, &backup)?;
    sync_directory(&root.directory)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires Windows checkout and TEMP on distinct volumes"]
    fn actual_cross_volume_file_and_directory_recovery() {
        let workspace = tempfile::tempdir_in(std::env::current_dir().unwrap()).unwrap();
        let runtime = tempfile::tempdir().unwrap();
        let root = open_workspace_file_root(&workspace.path().to_string_lossy()).unwrap();
        let trash_root = open_workspace_native_trash(runtime.path(), "workspace", "instance", &root).unwrap();
        fs::create_dir_all(workspace.path().join("src/folder/empty")).unwrap();
        fs::write(workspace.path().join("src/photo.bin"), [0, 255, 128, 10]).unwrap();
        fs::write(workspace.path().join("src/folder/data.bin"), [3, 7, 0, 128]).unwrap();
        println!("Cross-volume fixture: workspace={} recovery={}",
            workspace.path().display(), runtime.path().display());
        for (path, directory) in [("src/photo.bin", false), ("src/folder", true)] {
            let review = review_native_trash_source(&root, path, directory).unwrap();
            let denied = move_workspace_native_to_trash(&root, &trash_root, path, &review).unwrap_err();
            assert!(is_cross_filesystem_error(&denied), "expected actual cross-volume refusal: {denied:?}");
            assert!(workspace.path().join(path).exists());
            assert!(list_workspace_native_trash(&trash_root).unwrap().is_empty());
            let item = move_workspace_native_to_trash_with_cross_volume(&root, &trash_root, path, &review, true)
                .unwrap_or_else(|error| panic!("cross-volume trash {path}: {error:?}"));
            assert!(item.copy_based);
            assert!(!item.source_cleanup_pending);
            assert!(!workspace.path().join(path).exists());
            assert!(!workspace.path().join("src").join(quarantine_name(&item.id)).exists());
            let reopened = open_workspace_native_trash(runtime.path(), "workspace", "instance", &root).unwrap();
            assert_eq!(list_workspace_native_trash(&reopened).unwrap(), vec![item.clone()]);
            assert!(restore_workspace_native_from_trash(&root, &reopened, &item.id, path, &item.sha256).is_err());
            fs::write(workspace.path().join(path), b"do not overwrite").unwrap();
            assert!(restore_workspace_native_from_trash_with_cross_volume(
                &root, &reopened, &item.id, path, &item.sha256, true).is_err());
            assert_eq!(fs::read(workspace.path().join(path)).unwrap(), b"do not overwrite");
            fs::remove_file(workspace.path().join(path)).unwrap();
            assert_eq!(restore_workspace_native_from_trash_with_cross_volume(
                &root, &reopened, &item.id, path, &item.sha256, true)
                .unwrap_or_else(|error| panic!("cross-volume restore {path}: {error:?}")), path);
            let restored = review_native_trash_source(&root, path, directory).unwrap();
            assert!(matches_contents(&restored, &review));
            assert_ne!(restored.identity_hash, review.identity_hash);
            assert!(list_workspace_native_trash(&reopened).unwrap().is_empty());
        }
        assert_eq!(fs::read(workspace.path().join("src/photo.bin")).unwrap(), [0, 255, 128, 10]);
        assert_eq!(fs::read(workspace.path().join("src/folder/data.bin")).unwrap(), [3, 7, 0, 128]);
        assert!(workspace.path().join("src/folder/empty").is_dir());
        assert_eq!(fs::read_dir(workspace.path().join("src")).unwrap().count(), 2);

        let named = workspace.path().join("src/photo.bin:alera-review");
        fs::write(&named, b"extra stream").unwrap();
        let review = review_native_trash_source(&root, "src/photo.bin", false).unwrap();
        assert!(move_workspace_native_to_trash_with_cross_volume(
            &root, &trash_root, "src/photo.bin", &review, true).is_err());
        assert_eq!(fs::read(&named).unwrap(), b"extra stream");
        assert_eq!(fs::read(workspace.path().join("src/photo.bin")).unwrap(), [0, 255, 128, 10]);
        assert!(list_workspace_native_trash(&trash_root).unwrap().is_empty());
    }

    #[test]
    fn incomplete_stage_reserves_capacity_without_becoming_recoverable() {
        let temporary = tempfile::tempdir().unwrap();
        let workspace = tempfile::tempdir().unwrap();
        fs::write(workspace.path().join("data.bin"), [0, 1, 255]).unwrap();
        let root = open_workspace_file_root(&workspace.path().to_string_lossy()).unwrap();
        let trash_root = open_workspace_native_trash(temporary.path(), "w", "i", &root).unwrap();
        let review = review_native_trash_source(&root, "data.bin", false).unwrap();
        for _ in 0..MAX_NATIVE_TRASH_RECORDS {
            let id = Uuid::new_v4().to_string();
            trash_root.root.directory.create_dir(&id).unwrap();
            let record_dir = record_root(&trash_root, &id).unwrap();
            let entry = NativeTrashEntry {
                id, relative_path: "data.bin".into(), sha256: review.sha256.clone(),
                size_bytes: review.size_bytes, deleted_at_ms: 0, is_directory: false,
                entry_count: review.entry_count, storage: "native".into(),
                copy_based: false, source_cleanup_pending: false, quarantine_relative_path: None,
            };
            write_json_marker(&record_dir, RECORD_FILE, &Record {
                version: 1, workspace_key: trash_root.workspace_key.clone(), entry, review: review.clone(),
            }).unwrap();
            record_dir.directory.create_dir(STAGE).unwrap();
        }
        let usage = inventory(&trash_root).unwrap();
        assert_eq!(usage.occupied, MAX_NATIVE_TRASH_RECORDS);
        assert_eq!(usage.reserved_bytes, 3 * MAX_NATIVE_TRASH_RECORDS as u64);
        assert!(list_workspace_native_trash(&trash_root).unwrap().is_empty());
        assert!(move_workspace_native_to_trash_with_cross_volume(
            &root, &trash_root, "data.bin", &review, true).is_err());
        assert_eq!(fs::read(workspace.path().join("data.bin")).unwrap(), [0, 1, 255]);
    }

    #[test]
    fn interrupted_transfer_keeps_verified_backup_and_refuses_changed_quarantine() {
        let temporary = tempfile::tempdir().unwrap();
        let workspace = tempfile::tempdir().unwrap();
        fs::create_dir_all(workspace.path().join("tree/empty")).unwrap();
        fs::write(workspace.path().join("tree/data.bin"), [0, 255, 1]).unwrap();
        let root = open_workspace_file_root(&workspace.path().to_string_lossy()).unwrap();
        let trash_root = open_workspace_native_trash(temporary.path(), "w", "i", &root).unwrap();
        let review = review_native_trash_source(&root, "tree", true).unwrap();
        let id = Uuid::new_v4().to_string();
        trash_root.root.directory.create_dir(&id).unwrap();
        let record_dir = record_root(&trash_root, &id).unwrap();
        let entry = NativeTrashEntry {
            id: id.clone(), relative_path: "tree".into(), sha256: review.sha256.clone(),
            size_bytes: review.size_bytes, deleted_at_ms: 0, is_directory: true,
            entry_count: review.entry_count, storage: "native".into(),
            copy_based: false, source_cleanup_pending: false, quarantine_relative_path: None,
        };
        let record = Record { version: 1, workspace_key: trash_root.workspace_key.clone(), entry, review: review.clone() };
        write_json_marker(&record_dir, RECORD_FILE, &record).unwrap();
        let (copied, _, _) = make_stage(&root.directory, "tree", &record_dir.directory, STAGE, &review).unwrap();
        write_json_marker(&record_dir, CROSS_COPY_FILE, &CrossCopyMarker { version: 1, review: copied.clone() }).unwrap();
        publish_stage(&record_dir.directory, record_dir.canonical_path(), STAGE, PAYLOAD, &copied).unwrap();
        let quarantine = quarantine_name(&id);
        rename_entry_no_replace(&root.directory, "tree", &root.directory, root.canonical_path(),
            &quarantine, review.identity_hash, true).unwrap();
        drop(record_dir);
        // Simulate interruption before retirement, and a later local writer.
        let reopened = open_workspace_native_trash(temporary.path(), "w", "i", &root).unwrap();
        let item = list_workspace_native_trash(&reopened).unwrap().pop().unwrap();
        assert!(item.copy_based && item.source_cleanup_pending);
        assert_eq!(item.quarantine_relative_path.as_deref(), Some(quarantine.as_str()));
        assert!(is_protected_workspace_path(Path::new(&quarantine)));
        let added = workspace.path().join(&quarantine).join("new.bin");
        fs::write(&added, b"unreviewed work").unwrap();
        assert!(restore_workspace_native_from_trash_with_cross_volume(
            &root, &reopened, &id, "tree", &review.sha256, true).is_err());
        assert_eq!(fs::read(&added).unwrap(), b"unreviewed work");
        assert!(!workspace.path().join("tree").exists());
        assert_eq!(list_workspace_native_trash(&reopened).unwrap().len(), 1);
        fs::remove_file(added).unwrap(); // remove only the test fixture's added file
        assert_eq!(restore_workspace_native_from_trash_with_cross_volume(
            &root, &reopened, &id, "tree", &review.sha256, true).unwrap(), "tree");
        assert_eq!(review_native_trash_source(&root, "tree", true).unwrap(), review);
        assert!(!workspace.path().join(&quarantine).exists());
        assert!(list_workspace_native_trash(&reopened).unwrap().is_empty());
    }

    #[test]
    fn exact_cleanup_refuses_changed_files_and_never_removes_unreviewed_children() {
        let temporary = tempfile::tempdir().unwrap();
        fs::create_dir(temporary.path().join("tree")).unwrap();
        fs::write(temporary.path().join("tree/file.bin"), [0, 1]).unwrap();
        let root = open_workspace_file_root(&temporary.path().to_string_lossy()).unwrap();
        let observed = review_at(&root.directory, "tree", true).unwrap();
        let reviewed = snapshot(&root.directory, "tree", &observed).unwrap();
        fs::write(temporary.path().join("tree/file.bin"), [0, 2]).unwrap();
        assert!(remove_exact(&root.directory, "tree", &reviewed).is_err());
        assert_eq!(fs::read(temporary.path().join("tree/file.bin")).unwrap(), [0, 2]);
        fs::write(temporary.path().join("tree/file.bin"), [0, 1]).unwrap();
        fs::write(temporary.path().join("tree/new.bin"), b"new work").unwrap();
        assert!(remove_exact(&root.directory, "tree", &reviewed).is_err());
        assert_eq!(fs::read(temporary.path().join("tree/new.bin")).unwrap(), b"new work");
        assert!(temporary.path().join("tree").is_dir());
    }
}
