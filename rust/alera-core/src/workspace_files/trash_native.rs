//! Recover reviewed files and directories using no-clobber moves or an
//! explicitly approved cross-volume verified transfer.

use super::*;
use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

const STORAGE_DIR: &str = "mobile-workspace-native-trash";
const RECORD_FILE: &str = "record.json";
const PAYLOAD: &str = "payload";
const CROSS_COPY_FILE: &str = "copy-review.json";
const CROSS_SOURCE_DONE: &str = "source-retired.json";
#[cfg(windows)]
#[path = "trash_cross_volume.rs"]
mod cross_volume;

#[derive(Serialize, Deserialize)]
struct CrossCopyMarker {
    version: u32,
    review: NativeTrashReview,
}

fn quarantine_name(id: &str) -> String {
    format!(".alera-mobile-recovery-{id}.tmp")
}
pub const MAX_NATIVE_TRASH_RECORDS: usize = 64;
pub const MAX_NATIVE_TRASH_BYTES: u64 = 1024 * 1024 * 1024;
static GATE: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeTrashReview {
    pub is_directory: bool,
    pub entry_count: usize,
    pub size_bytes: u64,
    pub sha256: String,
    pub source_sha256: String,
    pub identity_hash: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeTrashEntry {
    pub id: String,
    pub relative_path: String,
    pub sha256: String,
    pub size_bytes: u64,
    pub deleted_at_ms: u64,
    pub is_directory: bool,
    pub entry_count: usize,
    pub storage: String,
    #[serde(default)]
    pub copy_based: bool,
    #[serde(default)]
    pub source_cleanup_pending: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quarantine_relative_path: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct Record {
    version: u32,
    workspace_key: String,
    entry: NativeTrashEntry,
    review: NativeTrashReview,
}

pub struct NativeTrashRoot {
    root: WorkspaceFileRoot,
    workspace_key: String,
    workspace_path: PathBuf,
}

fn io_error(e: std::io::Error) -> WorkspaceFileError {
    WorkspaceFileError::from_io(e, "Mobile native trash")
}

fn lock() -> Result<std::sync::MutexGuard<'static, ()>, WorkspaceFileError> {
    GATE.lock().map_err(|_| WorkspaceFileError::new(WorkspaceFileErrorKind::Io, "Recovery lock unavailable"))
}

fn private_dir(parent: &Dir, name: &str) -> Result<Dir, WorkspaceFileError> {
    match parent.create_dir(name) {
        Ok(()) => {},
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {},
        Err(e) => return Err(io_error(e)),
    }
    let dir = parent.open_dir_nofollow(name).map_err(io_error)?;
    #[cfg(unix)]
    {
        use cap_std::fs::PermissionsExt as _;
        dir.set_permissions(".", cap_std::fs::Permissions::from_mode(0o700)).map_err(io_error)?;
    }
    Ok(dir)
}

fn sync_directory(dir: &Dir) -> Result<(), WorkspaceFileError> {
    #[cfg(unix)]
    dir.open(".").map_err(io_error)?.sync_all().map_err(io_error)?;
    #[cfg(not(unix))]
    let _ = dir;
    Ok(())
}

pub fn open_workspace_native_trash(runtime_dir: &Path, workspace_id: &str, instance: &str, workspace: &WorkspaceFileRoot)
    -> Result<NativeTrashRoot, WorkspaceFileError>
{
    if workspace_id.is_empty() || instance.is_empty() {
        return Err(invalid("Missing workspace identity"));
    }
    let runtime = open_workspace_file_root(&runtime_dir.to_string_lossy())?;
    if runtime.canonical_path().starts_with(workspace.canonical_path()) {
        return Err(invalid("Runtime recovery location must be outside the workspace"));
    }
    let key = hex::encode(Sha256::digest(serde_json::to_vec(&(
        workspace_id, instance, workspace.canonical_path().to_string_lossy(),
    )).map_err(|_| invalid("Invalid workspace identity"))?));
    let store = private_dir(&runtime.directory, STORAGE_DIR)?;
    let scoped = private_dir(&store, &key)?;
    sync_directory(&runtime.directory)?;
    sync_directory(&store)?;
    let canonical_path = runtime.canonical_path().join(STORAGE_DIR).join(&key);
    if Handle::from_path(&canonical_path).map_err(io_error)? != directory_identity(&scoped, "Recovery store")? {
        return Err(conflict("Recovery directory changed"));
    }
    Ok(NativeTrashRoot {
        root: WorkspaceFileRoot { directory: scoped, canonical_path },
        workspace_key: key,
        workspace_path: workspace.canonical_path().to_owned(),
    })
}

fn ensure_scope(workspace: &WorkspaceFileRoot, trash: &NativeTrashRoot) -> Result<(), WorkspaceFileError> {
    if workspace.canonical_path() != trash.workspace_path {
        return Err(invalid("Recovery store belongs to another workspace"));
    }
    Ok(())
}

pub fn review_native_trash_source(root: &WorkspaceFileRoot, path: &str, is_directory: bool)
    -> Result<NativeTrashReview, WorkspaceFileError>
{
    // The directory path grammar and parent chain also reject nested repositories
    // and non-portable path components for regular files.
    let (parent, name) = source_parts(path)?;
    let chain = parent_chain(root, parent)?;
    reject_workspace_symlink(chain.last().unwrap(), std::ffi::OsStr::new(name), path)?;
    if is_directory {
        let observed = review_directory_copy_source(root, path)?;
        Ok(NativeTrashReview {
            is_directory: true, entry_count: observed.entries, size_bytes: observed.total_bytes,
            sha256: observed.content_sha256, source_sha256: observed.source_sha256, identity_hash: observed.identity_hash,
        })
    } else {
        let observed = review_regular_file_source(root, path)?;
        let signature = format!("{:?}:{:?}:{}:{}", observed.modified, observed.created,
            observed.identity_hash, observed.sha256);
        Ok(NativeTrashReview {
            is_directory: false, entry_count: 1, size_bytes: observed.size_bytes,
            sha256: observed.sha256, source_sha256: hex::encode(Sha256::digest(signature.as_bytes())),
            identity_hash: observed.identity_hash,
        })
    }
}

fn checked_id(id: &str) -> Result<(), WorkspaceFileError> {
    if Uuid::parse_str(id).ok().is_none_or(|value| value.to_string() != id) {
        return Err(invalid("Invalid recovery record id"));
    }
    Ok(())
}

fn record_root(trash: &NativeTrashRoot, id: &str) -> Result<WorkspaceFileRoot, WorkspaceFileError> {
    checked_id(id)?;
    let directory = trash.root.directory.open_dir_nofollow(id).map_err(io_error)?;
    let canonical_path = trash.root.canonical_path().join(id);
    if Handle::from_path(&canonical_path).map_err(io_error)? != directory_identity(&directory, id)? {
        return Err(conflict("Recovery record directory changed"));
    }
    Ok(WorkspaceFileRoot { directory, canonical_path })
}

fn read_record(trash: &NativeTrashRoot, id: &str) -> Result<(WorkspaceFileRoot, Record), WorkspaceFileError> {
    let root = record_root(trash, id)?;
    let mut options = OpenOptions::new();
    options.read(true).follow(FollowSymlinks::No);
    let file = root.directory.open_with(RECORD_FILE, &options).map_err(io_error)?.into_std();
    let metadata = file.metadata().map_err(io_error)?;
    if !metadata.is_file() || metadata.len() > 32 * 1024 {
        return Err(invalid("Invalid recovery metadata"));
    }
    let mut bytes = Vec::new();
    file.take(32 * 1024 + 1).read_to_end(&mut bytes).map_err(io_error)?;
    if bytes.len() > 32 * 1024 {
        return Err(invalid("Recovery metadata too large"));
    }
    let record: Record = serde_json::from_slice(&bytes).map_err(|_| invalid("Damaged recovery metadata"))?;
    source_parts(&record.entry.relative_path)?;
    if record.version != 1 || record.workspace_key != trash.workspace_key || record.entry.id != id ||
        record.entry.storage != "native" || record.entry.sha256 != record.review.sha256 ||
        record.entry.size_bytes != record.review.size_bytes || record.entry.entry_count != record.review.entry_count ||
        record.entry.is_directory != record.review.is_directory ||
        record.review.sha256.len() != 64 || !record.review.sha256.bytes().all(|b| b.is_ascii_hexdigit()) ||
        record.review.source_sha256.len() != 64 || !record.review.source_sha256.bytes().all(|b| b.is_ascii_hexdigit()) ||
        record.review.size_bytes > MAX_REMOTE_DIRECTORY_COPY_BYTES ||
        record.review.entry_count > MAX_REMOTE_DIRECTORY_RELOCATE_ENTRIES ||
        (!record.review.is_directory && (record.review.entry_count != 1 ||
            record.review.size_bytes > MAX_REMOTE_REGULAR_RENAME_BYTES)) {
        return Err(invalid("Recovery metadata failed verification"));
    }
    Ok((root, record))
}

fn read_copy_marker(root: &WorkspaceFileRoot, original: &NativeTrashReview) -> Result<Option<CrossCopyMarker>, WorkspaceFileError> {
    let mut options = OpenOptions::new();
    options.read(true).follow(FollowSymlinks::No);
    let file = match root.directory.open_with(CROSS_COPY_FILE, &options) {
        Ok(file) => file.into_std(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(io_error(e)),
    };
    if !file.metadata().map_err(io_error)?.is_file() { return Err(invalid("Invalid recovery copy marker")); }
    let mut bytes = Vec::new();
    file.take(32 * 1024 + 1).read_to_end(&mut bytes).map_err(io_error)?;
    if bytes.len() > 32 * 1024 { return Err(invalid("Recovery copy marker too large")); }
    let marker: CrossCopyMarker = serde_json::from_slice(&bytes).map_err(|_| invalid("Damaged recovery copy marker"))?;
    let review = &marker.review;
    if marker.version != 1 || review.is_directory != original.is_directory ||
        review.entry_count != original.entry_count || review.size_bytes != original.size_bytes ||
        review.sha256 != original.sha256 || review.source_sha256.len() != 64 ||
        !review.source_sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(invalid("Recovery copy marker failed verification"));
    }
    Ok(Some(marker))
}

fn source_cleanup_done(root: &WorkspaceFileRoot) -> Result<bool, WorkspaceFileError> {
    let mut options = OpenOptions::new();
    options.read(true).follow(FollowSymlinks::No);
    let file = match root.directory.open_with(CROSS_SOURCE_DONE, &options) {
        Ok(file) => file.into_std(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(io_error(e)),
    };
    if !file.metadata().map_err(io_error)?.is_file() { return Err(invalid("Invalid source retirement marker")); }
    let mut bytes = Vec::new();
    file.take(16).read_to_end(&mut bytes).map_err(io_error)?;
    Ok(bytes == b"true")
}

fn has_payload(root: &WorkspaceFileRoot) -> Result<bool, WorkspaceFileError> {
    match root.directory.symlink_metadata(PAYLOAD) {
        Ok(_) => Ok(true), // even a damaged payload is never silently discarded
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(io_error(e)),
    }
}

struct Inventory {
    items: Vec<NativeTrashEntry>,
    occupied: usize,
    reserved_bytes: u64,
}

fn inventory(trash: &NativeTrashRoot) -> Result<Inventory, WorkspaceFileError> {
    let mut items = Vec::new();
    let mut occupied = 0usize;
    let mut reserved_bytes = 0u64;
    let mut scanned = 0usize;
    for item in trash.root.directory.entries().map_err(io_error)? {
        let item = item.map_err(io_error)?;
        let name = item.file_name().into_string().map_err(|_| invalid("Invalid recovery record name"))?;
        checked_id(&name)?;
        scanned += 1;
        if scanned > MAX_NATIVE_TRASH_RECORDS * 4 {
            return Err(invalid("Recovery record scan limit exceeded; inspect recovery store"));
        }
        let root = record_root(trash, &name)?;
        let complete = has_payload(&root)?;
        if !complete {
            match root.directory.symlink_metadata("transfer-stage") {
                Ok(_) => {},
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => return Err(io_error(e)),
            }
        }
        let (_, record) = read_record(trash, &name)?;
        // An interrupted copy is not advertised as recoverable, but still
        // reserves its full reviewed size. Repeated failures cannot bypass
        // the existing storage quota.
        occupied += 1;
        reserved_bytes = reserved_bytes.saturating_add(record.entry.size_bytes);
        if occupied > MAX_NATIVE_TRASH_RECORDS || reserved_bytes > MAX_NATIVE_TRASH_BYTES {
            return Err(invalid("Recovery capacity exceeded; inspect incomplete transfers"));
        }
        if !complete { continue; }
        let mut entry = record.entry;
        if read_copy_marker(&root, &record.review)?.is_some() {
            entry.copy_based = true;
            entry.source_cleanup_pending = !source_cleanup_done(&root)?;
            if entry.source_cleanup_pending {
                let (parent, _) = source_parts(&entry.relative_path)?;
                let quarantine = quarantine_name(&entry.id);
                entry.quarantine_relative_path = Some(if parent.is_empty() {
                    quarantine
                } else { format!("{parent}/{quarantine}") });
            }
        }
        items.push(entry);
        if items.len() > MAX_NATIVE_TRASH_RECORDS {
            return Err(invalid("Recovery capacity exceeded"));
        }
    }
    items.sort_by(|a, b| b.deleted_at_ms.cmp(&a.deleted_at_ms).then_with(|| b.id.cmp(&a.id)));
    Ok(Inventory { items, occupied, reserved_bytes })
}

pub fn list_workspace_native_trash(trash: &NativeTrashRoot) -> Result<Vec<NativeTrashEntry>, WorkspaceFileError> {
    let _guard = lock()?;
    Ok(inventory(trash)?.items)
}

// Never recursively delete a record. An occupied payload stays recoverable,
// including an unexpected result of a concurrent local modification.
fn cleanup_empty_record(trash: &NativeTrashRoot, id: &str) {
    if let Ok(root) = record_root(trash, id) {
        if matches!(has_payload(&root), Ok(false)) &&
            matches!(root.directory.symlink_metadata("transfer-stage"), Err(ref e) if e.kind() == std::io::ErrorKind::NotFound) {
            let _ = root.directory.remove_file(CROSS_COPY_FILE);
            let _ = root.directory.remove_file(CROSS_SOURCE_DONE);
            let _ = root.directory.remove_file(RECORD_FILE);
            drop(root);
            let _ = trash.root.directory.remove_dir(id);
        }
    }
}

pub fn move_workspace_native_to_trash(workspace: &WorkspaceFileRoot, trash: &NativeTrashRoot, path: &str, expected: &NativeTrashReview)
    -> Result<NativeTrashEntry, WorkspaceFileError>
{
    move_workspace_native_to_trash_with_cross_volume(workspace, trash, path, expected, false)
}

pub fn move_workspace_native_to_trash_with_cross_volume(workspace: &WorkspaceFileRoot, trash: &NativeTrashRoot,
    path: &str, expected: &NativeTrashReview, allow_cross_volume: bool) -> Result<NativeTrashEntry, WorkspaceFileError>
{
    #[cfg(not(windows))]
    let _ = allow_cross_volume;
    let _guard = lock()?;
    ensure_scope(workspace, trash)?;
    let (parent, name) = source_parts(path)?;
    let src = parent_chain(workspace, parent)?;
    if review_native_trash_source(workspace, path, expected.is_directory)? != *expected {
        return Err(conflict("Source changed; review recovery again"));
    }
    let existing = inventory(trash)?;
    if existing.occupied >= MAX_NATIVE_TRASH_RECORDS ||
        existing.reserved_bytes.saturating_add(expected.size_bytes) > MAX_NATIVE_TRASH_BYTES {
        return Err(invalid("Recovery store is full (including incomplete transfer reservations); source was not removed"));
    }
    let id = Uuid::new_v4().to_string();
    let entry = NativeTrashEntry {
        id: id.clone(), relative_path: path.to_owned(), sha256: expected.sha256.clone(), size_bytes: expected.size_bytes,
        deleted_at_ms: SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64,
        is_directory: expected.is_directory, entry_count: expected.entry_count, storage: "native".into(),
        copy_based: false, source_cleanup_pending: false, quarantine_relative_path: None,
    };
    trash.root.directory.create_dir(&id).map_err(io_error)?;
    let result = (|| {
        let record_dir = private_dir(&trash.root.directory, &id)?;
        let root = record_root(trash, &id)?;
        if directory_identity(&record_dir, &id)? != directory_identity(&root.directory, &id)? {
            return Err(conflict("Recovery directory changed"));
        }
        let record = Record { version: 1, workspace_key: trash.workspace_key.clone(), entry: entry.clone(), review: expected.clone() };
        let bytes = serde_json::to_vec(&record).map_err(|_| invalid("Cannot serialize recovery record"))?;
        let mut options = OpenOptions::new();
        options.write(true).create_new(true).follow(FollowSymlinks::No);
        let mut metadata = root.directory.open_with(RECORD_FILE, &options).map_err(io_error)?.into_std();
        metadata.write_all(&bytes).and_then(|_| metadata.sync_all()).map_err(io_error)?;
        drop(metadata);
        sync_directory(&root.directory)?;
        sync_directory(&trash.root.directory)?;
        ensure_free(&root.directory, PAYLOAD)?;
        if review_native_trash_source(workspace, path, expected.is_directory)? != *expected {
            return Err(conflict("Source changed; review recovery again"));
        }
        let moved = rename_entry_no_replace(src.last().unwrap(), name, &root.directory, root.canonical_path(),
            PAYLOAD, expected.identity_hash, expected.is_directory);
        #[cfg(windows)]
        if allow_cross_volume && moved.as_ref().err().is_some_and(is_cross_filesystem_error) {
            cross_volume::trash(workspace, src.last().unwrap(), name, parent, &root, &id, expected)?;
            let mut entry = entry;
            entry.copy_based = true;
            return Ok(entry);
        }
        moved?;
        sync_directory(&root.directory)?;
        sync_directory(src.last().unwrap())?;
        if review_native_trash_source(&root, PAYLOAD, expected.is_directory)? != *expected {
            return Err(conflict("Recovery result is unconfirmed; payload retained"));
        }
        Ok(entry)
    })();
    if result.is_err() {
        cleanup_empty_record(trash, &id);
    }
    result
}

pub fn restore_workspace_native_from_trash(workspace: &WorkspaceFileRoot, trash: &NativeTrashRoot, id: &str, expected_path: &str, expected_sha256: &str)
    -> Result<String, WorkspaceFileError>
{
    restore_workspace_native_from_trash_with_cross_volume(workspace, trash, id, expected_path, expected_sha256, false)
}

pub fn restore_workspace_native_from_trash_with_cross_volume(workspace: &WorkspaceFileRoot, trash: &NativeTrashRoot,
    id: &str, expected_path: &str, expected_sha256: &str, allow_cross_volume: bool) -> Result<String, WorkspaceFileError>
{
    #[cfg(not(windows))]
    let _ = allow_cross_volume;
    let _guard = lock()?;
    ensure_scope(workspace, trash)?;
    let (root, record) = read_record(trash, id)?;
    if record.entry.relative_path != expected_path || record.entry.sha256 != expected_sha256 {
        return Err(conflict("Recovery record changed; refresh the list"));
    }
    let (parent, name) = source_parts(expected_path)?;
    let dst = parent_chain(workspace, parent)?;
    let target = dst.last().unwrap();
    ensure_free(target, name)?;
    let marker = read_copy_marker(&root, &record.review)?;
    if marker.is_some() && !allow_cross_volume {
        return Err(invalid("This recovery copy requires cross-volume restoration support"));
    }
    let expected = marker.as_ref().map_or(&record.review, |marker| &marker.review);
    if review_native_trash_source(&root, PAYLOAD, expected.is_directory)? != *expected {
        return Err(conflict("Recovery payload changed; retained for manual recovery"));
    }
    #[cfg(windows)]
    if marker.is_some() {
        cross_volume::restore(workspace, target, parent, name, &root, &record, expected)?;
        drop(root);
        cleanup_empty_record(trash, id);
        return Ok(expected_path.to_owned());
    }
    #[cfg(not(windows))]
    if marker.is_some() {
        return Err(invalid("Cross-volume restoration is not supported on this Host"));
    }
    let target_path = workspace.canonical_path().join(parent);
    let moved = rename_entry_no_replace(&root.directory, PAYLOAD, target, &target_path,
        name, expected.identity_hash, expected.is_directory);
    #[cfg(windows)]
    if allow_cross_volume && moved.as_ref().err().is_some_and(is_cross_filesystem_error) {
        cross_volume::restore(workspace, target, parent, name, &root, &record, expected)?;
        drop(root);
        cleanup_empty_record(trash, id);
        return Ok(expected_path.to_owned());
    }
    moved?;
    sync_directory(target)?;
    sync_directory(&root.directory)?;
    if review_native_trash_source(workspace, expected_path, expected.is_directory)? != *expected {
        return Err(conflict("Restore result is unconfirmed; refresh before retrying"));
    }
    drop(root);
    cleanup_empty_record(trash, id);
    Ok(expected_path.to_owned())
}

#[cfg(all(test, any(windows, target_os = "linux")))]
mod tests {
    use super::*;

    #[test]
    fn binary_trash_and_folder_trash_restore_exact_objects_without_overwrite() {
        let workspace = tempfile::tempdir().unwrap();
        let runtime = tempfile::tempdir().unwrap();
        fs::create_dir_all(workspace.path().join("src/nested/empty")).unwrap();
        fs::write(workspace.path().join("src/photo.bin"), [0, 255, 128]).unwrap();
        fs::write(workspace.path().join("src/nested/data.bin"), [7, 0, 128]).unwrap();
        let root = open_workspace_file_root(&workspace.path().to_string_lossy()).unwrap();
        let trash = open_workspace_native_trash(runtime.path(), "workspace", "instance", &root).unwrap();
        let original_identity = Handle::from_path(workspace.path().join("src/photo.bin")).unwrap();
        let review = review_native_trash_source(&root, "src/photo.bin", false).unwrap();
        let item = move_workspace_native_to_trash(&root, &trash, "src/photo.bin", &review).unwrap();
        assert!(!workspace.path().join("src/photo.bin").exists());
        assert_eq!(list_workspace_native_trash(&trash).unwrap(), vec![item.clone()]);
        fs::write(workspace.path().join("src/photo.bin"), b"keep").unwrap();
        assert!(restore_workspace_native_from_trash(&root, &trash, &item.id, &item.relative_path, &item.sha256).is_err());
        assert_eq!(fs::read(workspace.path().join("src/photo.bin")).unwrap(), b"keep");
        fs::remove_file(workspace.path().join("src/photo.bin")).unwrap();
        let reopened = open_workspace_native_trash(runtime.path(), "workspace", "instance", &root).unwrap();
        let other = open_workspace_native_trash(runtime.path(), "workspace", "other-instance", &root).unwrap();
        assert!(list_workspace_native_trash(&other).unwrap().is_empty());
        assert!(restore_workspace_native_from_trash(&root, &other, &item.id, &item.relative_path, &item.sha256).is_err());
        let result = restore_workspace_native_from_trash(&root, &reopened, &item.id, &item.relative_path, &item.sha256);
        assert_eq!(result.as_ref().ok().map(String::as_str), Some("src/photo.bin"),
            "restore: {result:?}; source exists: {}; payload exists: {}; src entries: {:?}",
            workspace.path().join("src/photo.bin").exists(),
            reopened.root.canonical_path().join(&item.id).join(PAYLOAD).exists(),
            fs::read_dir(workspace.path().join("src")).unwrap().map(|e| e.unwrap().file_name()).collect::<Vec<_>>());
        assert_eq!(fs::read(workspace.path().join("src/photo.bin")).unwrap(), [0, 255, 128]);
        assert_eq!(Handle::from_path(workspace.path().join("src/photo.bin")).unwrap(), original_identity);
        drop(original_identity);
        let reviewed = review_native_trash_source(&root, "src", true).unwrap();
        let folder = move_workspace_native_to_trash(&root, &trash, "src", &reviewed).unwrap();
        assert!(folder.is_directory);
        assert!(!workspace.path().join("src").exists());
        assert_eq!(restore_workspace_native_from_trash(&root, &trash, &folder.id, &folder.relative_path, &folder.sha256).unwrap(), "src");
        assert!(workspace.path().join("src/nested/empty").is_dir());
        assert_eq!(fs::read(workspace.path().join("src/nested/data.bin")).unwrap(), [7, 0, 128]);
        assert!(list_workspace_native_trash(&trash).unwrap().is_empty());
    }

    #[test]
    fn native_trash_rejects_stale_content_and_nested_git() {
        let workspace = tempfile::tempdir().unwrap();
        let runtime = tempfile::tempdir().unwrap();
        fs::create_dir(workspace.path().join("src")).unwrap();
        fs::write(workspace.path().join("src/photo.bin"), [0, 1]).unwrap();
        let root = open_workspace_file_root(&workspace.path().to_string_lossy()).unwrap();
        let trash = open_workspace_native_trash(runtime.path(), "workspace", "instance", &root).unwrap();
        let review = review_native_trash_source(&root, "src/photo.bin", false).unwrap();
        fs::write(workspace.path().join("src/photo.bin"), [0, 2]).unwrap();
        assert!(move_workspace_native_to_trash(&root, &trash, "src/photo.bin", &review).is_err());
        assert!(workspace.path().join("src/photo.bin").exists());
        assert!(list_workspace_native_trash(&trash).unwrap().is_empty());
        assert!(review_native_trash_source(&root, "", true).is_err());
        fs::write(workspace.path().join("src/.git"), b"gitdir: elsewhere").unwrap();
        assert!(review_native_trash_source(&root, "src", true).is_err());
    }
}
